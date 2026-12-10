//! The displays as DXGI lists them (adapters, their outputs and each
//! output's modes) and the presentation choices the title's own Graphics
//! page sets on the host (`larp-hle` `videooptions`): the present interval
//! (vertical sync), the monitor the window is on, the anisotropy samplers
//! are made with, and whether the picture is stretched to the window.
//!
//! The title (an Xbox build) has none of these on the host: its settings
//! block keeps `video.adapterIndex`, `outputIndex`, `refreshRate`,
//! `resolutionFullscreen`, `tripleBuffered` and `vSync` (names read from its
//! parser structure `0xb8861789`, build 1.0.2.1), but the window, the swap
//! chain and the samplers are the layer's.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ENUM_MODES, DXGI_PRESENT, IDXGIAdapter1, IDXGIFactory1,
};
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, HMONITOR};

/// A display mode of an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub numerator: u32,
    pub denominator: u32,
}

impl Mode {
    /// Its refresh rate in Hz.
    pub fn hz(&self) -> f64 {
        if self.denominator == 0 { 0.0 } else { f64::from(self.numerator) / f64::from(self.denominator) }
    }
}

/// A video adapter.
#[derive(Debug, Clone)]
pub struct Adapter {
    /// Its index in DXGI's list (RDR2's `video.adapterIndex`).
    pub index: u32,
    pub name: String,
    /// Its own memory, in MiB.
    pub memory_mb: u64,
    /// The software rasterizer (WARP).
    pub software: bool,
}

/// An output (a monitor) of an adapter.
#[derive(Debug, Clone)]
pub struct Output {
    /// Its place in the list of every adapter's outputs, in DXGI's order.
    pub index: u32,
    /// The adapter it is on, and its index there (RDR2's `video.outputIndex`).
    pub adapter: u32,
    pub on_adapter: u32,
    /// The system's name of it (`\\.\DISPLAY1`).
    pub name: String,
    /// Where it lies on the desktop: left, top, right, bottom.
    pub desktop: [i32; 4],
    /// Its monitor handle.
    pub monitor: isize,
    /// Its modes in a 32-bit format, smallest first.
    pub modes: Vec<Mode>,
    /// The refresh rate the desktop runs it at, if known.
    pub refresh_hz: Option<u32>,
}

impl Output {
    /// The desktop's size of it.
    pub fn size(&self) -> (u32, u32) {
        (
            (self.desktop[2] - self.desktop[0]).max(0) as u32,
            (self.desktop[3] - self.desktop[1]).max(0) as u32,
        )
    }

    /// Its distinct sizes, largest first.
    pub fn sizes(&self) -> Vec<(u32, u32)> {
        let mut sizes: Vec<(u32, u32)> = self.modes.iter().map(|m| (m.width, m.height)).collect();
        sizes.sort_unstable_by(|a, b| (b.0 * b.1, b.0).cmp(&(a.0 * a.1, a.0)));
        sizes.dedup();
        sizes
    }

    /// The refresh rates it has at `size`, rounded to whole Hz, highest first.
    pub fn rates_at(&self, size: (u32, u32)) -> Vec<u32> {
        let mut rates: Vec<u32> =
            self.modes.iter().filter(|m| (m.width, m.height) == size).map(|m| m.hz().round() as u32).collect();
        rates.sort_unstable_by(|a, b| b.cmp(a));
        rates.dedup();
        rates
    }
}

fn wide_to_string(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn factory() -> Option<IDXGIFactory1> {
    // SAFETY: plain object creation.
    unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok()
}

fn adapter_list(factory: &IDXGIFactory1) -> Vec<(u32, IDXGIAdapter1)> {
    (0..16)
        // SAFETY: a plain enumeration; DXGI says not found past the last.
        .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok().map(|a| (i, a)))
        .collect()
}

// ------------------------------------------------------------------ adapter

/// The adapter asked for by the title's Graphics page (its DXGI index),
/// for the device made at the next start; `u32::MAX` none.
static ADAPTER: AtomicU32 = AtomicU32::new(u32::MAX);
/// The DXGI index of the adapter the device was made on; `u32::MAX` not
/// made yet.
static IN_USE: AtomicU32 = AtomicU32::new(u32::MAX);

/// The adapter (DXGI index) the device is to be made on at the start
/// (`None`: the system's first, as `D3D12CreateDevice` takes with none).
pub fn choose_adapter(index: Option<u32>) {
    ADAPTER.store(index.unwrap_or(u32::MAX), Relaxed);
}

/// The adapter asked for: `LARP_ADAPTER` (a DXGI index), else the page's.
pub fn chosen_adapter() -> Option<u32> {
    std::env::var("LARP_ADAPTER")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .or_else(|| Some(ADAPTER.load(Relaxed)).filter(|&i| i != u32::MAX))
}

/// The adapter the device is to be made on: the chosen one if it is there
/// and is not the software rasterizer; none (the system's first) else.
pub(crate) fn device_adapter() -> Option<IDXGIAdapter1> {
    let index = chosen_adapter()?;
    let factory = factory()?;
    // SAFETY: a plain enumeration and a query of the adapter got.
    let found = unsafe { factory.EnumAdapters1(index) }.ok().filter(|a| {
        // SAFETY: a live adapter.
        unsafe { a.GetDesc1() }.is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
    });
    if found.is_none() {
        tracing::warn!(index, "display: the video card asked for is not there (or is the software one); the system's first is used");
    }
    found
}

/// The device was made on the adapter of `luid`: its DXGI index noted.
pub(crate) fn device_made_on(luid: windows::Win32::Foundation::LUID) {
    let Some(factory) = factory() else { return };
    for (i, a) in adapter_list(&factory) {
        // SAFETY: a live adapter.
        if let Ok(d) = unsafe { a.GetDesc1() }
            && d.AdapterLuid.LowPart == luid.LowPart
            && d.AdapterLuid.HighPart == luid.HighPart
        {
            IN_USE.store(i, Relaxed);
            tracing::info!(index = i, name = %wide_to_string(&d.Description), "display: the device is on this video card");
            return;
        }
    }
}

/// The DXGI index of the adapter the device was made on, once made.
pub fn adapter_in_use() -> Option<u32> {
    Some(IN_USE.load(Relaxed)).filter(|&i| i != u32::MAX)
}

/// The adapter the device is on (or will be): for the queries that ask
/// DXGI about "the" adapter (HDR output, Streamline's support check).
pub(crate) fn device_adapter_or_first() -> Option<IDXGIAdapter1> {
    let factory = factory()?;
    let index = adapter_in_use().or_else(chosen_adapter).unwrap_or(0);
    // SAFETY: plain enumerations.
    unsafe { factory.EnumAdapters1(index).or_else(|_| factory.EnumAdapters1(0)) }.ok()
}

// ------------------------------------------------------------ triple buffer

/// Triple buffering asked for (the page's `tripleBuffered` row).
static TRIPLE_WANTED: AtomicBool = AtomicBool::new(false);

/// Asks for three back buffers (`on`) or two, from the next start.
pub fn set_triple_buffered(on: bool) {
    TRIPLE_WANTED.store(on, Relaxed);
}

/// Whether the swap chain has three back buffers in this run: what was
/// asked for when it was first made (`LARP_TRIPLE_BUFFER` wins). Kept for
/// the run, so a resize makes the same count again; Streamline's own
/// count (`LARP_SL_BUFFERS`) goes first where it owns the swap chain.
pub(crate) fn triple_buffered() -> bool {
    static AT_START: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AT_START.get_or_init(|| {
        let on = match std::env::var("LARP_TRIPLE_BUFFER").ok().as_deref().map(str::trim) {
            Some("1" | "on") => true,
            Some("0" | "off") => false,
            _ => TRIPLE_WANTED.load(Relaxed),
        };
        tracing::info!("display: {} back buffers (triple buffering {})", if on { 3 } else { 2 }, if on { "on" } else { "off" });
        on
    })
}

/// Whether triple buffering is asked for (for the next start).
pub fn triple_buffered_wanted() -> bool {
    TRIPLE_WANTED.load(Relaxed)
}

/// The video adapters, in DXGI's order (with no adapter chosen, the first
/// is the one the layer's device is made on).
pub fn adapters() -> Vec<Adapter> {
    let Some(factory) = factory() else { return Vec::new() };
    adapter_list(&factory)
        .into_iter()
        .filter_map(|(index, a)| {
            // SAFETY: a live adapter.
            let d = unsafe { a.GetDesc1() }.ok()?;
            Some(Adapter {
                index,
                name: wide_to_string(&d.Description),
                memory_mb: (d.DedicatedVideoMemory as u64) >> 20,
                software: d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
            })
        })
        .collect()
}

/// Every adapter's outputs, in DXGI's order, with their modes.
pub fn outputs() -> Vec<Output> {
    let Some(factory) = factory() else { return Vec::new() };
    let mut list = Vec::new();
    for (adapter, a) in adapter_list(&factory) {
        for on_adapter in 0..16 {
            // SAFETY: a plain enumeration; DXGI says not found past the last.
            let Ok(o) = (unsafe { a.EnumOutputs(on_adapter) }) else { break };
            // SAFETY: a live output.
            let Ok(d) = (unsafe { o.GetDesc() }) else { continue };
            if !d.AttachedToDesktop.as_bool() {
                continue;
            }
            let mut count = 0u32;
            // SAFETY: the count first, then a buffer of that many.
            let mut modes: Vec<DXGI_MODE_DESC> = unsafe {
                if o.GetDisplayModeList(DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_ENUM_MODES(0), &mut count, None).is_ok() {
                    let mut buf = vec![DXGI_MODE_DESC::default(); count as usize];
                    if o.GetDisplayModeList(DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_ENUM_MODES(0), &mut count, Some(buf.as_mut_ptr()))
                        .is_ok()
                    {
                        buf.truncate(count as usize);
                        buf
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            };
            modes.sort_by_key(|m| (m.Width * m.Height, m.Width, m.RefreshRate.Numerator));
            let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            let name_w = d.DeviceName;
            // SAFETY: a zero-ended name of the output and a mode of ours.
            let refresh = unsafe {
                EnumDisplaySettingsW(windows::core::PCWSTR(name_w.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            }
            .then_some(dm.dmDisplayFrequency)
            .filter(|&hz| hz > 1);
            let r = d.DesktopCoordinates;
            list.push(Output {
                index: list.len() as u32,
                adapter,
                on_adapter,
                name: wide_to_string(&d.DeviceName),
                desktop: [r.left, r.top, r.right, r.bottom],
                monitor: d.Monitor.0 as isize,
                modes: modes
                    .iter()
                    .map(|m| Mode {
                        width: m.Width,
                        height: m.Height,
                        numerator: m.RefreshRate.Numerator,
                        denominator: m.RefreshRate.Denominator,
                    })
                    .collect(),
                refresh_hz: refresh,
            });
        }
    }
    list
}

/// The monitor the picture's window is on, if there is a window yet.
pub fn shown_monitor() -> Option<isize> {
    crate::host::shown_monitor()
}

/// Whether the picture's window is borderless over its monitor; none
/// before there is a window.
pub fn borderless() -> Option<bool> {
    crate::host::shown_borderless()
}

/// Of `outputs`, the one the picture's window is on.
pub fn shown_output(outputs: &[Output]) -> Option<usize> {
    let monitor = shown_monitor()?;
    outputs.iter().position(|o| o.monitor == monitor)
}

// ------------------------------------------------------------ vertical sync

/// The present interval asked for: 0 the layer's own (no wait for the
/// refresh, tearing where the system has it), 1 every refresh, 2 every
/// other one (RDR2's `video.vSync`: off, on, half).
static SYNC_INTERVAL: AtomicU32 = AtomicU32::new(0);

/// Sets the present interval (0 to 4), from the next present on.
pub fn set_sync_interval(interval: u32) {
    let interval = interval.min(4);
    if SYNC_INTERVAL.swap(interval, Relaxed) != interval {
        tracing::info!(interval, "display: vertical sync {}", if interval == 0 { "off (no wait for the refresh)".to_owned() } else { format!("on, every {interval} refresh(es)") });
    }
}

pub fn sync_interval() -> u32 {
    SYNC_INTERVAL.load(Relaxed)
}

/// The interval and flags of a present: the tearing flag goes only with
/// interval 0 (DXGI refuses it with another).
pub(crate) fn present_args() -> (u32, DXGI_PRESENT) {
    match SYNC_INTERVAL.load(Relaxed) {
        0 => (0, crate::host::present_flags()),
        n => (n, DXGI_PRESENT(0)),
    }
}

// ------------------------------------------------------------------ monitor

/// The monitor the window is to go to, posted to the window's thread.
static MOVE_TO: AtomicIsize = AtomicIsize::new(0);
/// The monitor asked for before there was a window (by its name).
static WANTED: Mutex<Option<String>> = Mutex::new(None);

/// Puts the picture's window on `output`'s monitor (as it is: framed in
/// its middle, or borderless over all of it). False if there is no window
/// yet; the move is then made when it is shown.
pub fn move_to(output: &Output) -> bool {
    *WANTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(output.name.clone());
    MOVE_TO.store(output.monitor, Relaxed);
    crate::host::post_move_to_monitor()
}

/// The monitor the window should start on, by its name (`\\.\DISPLAY2`).
pub fn want_monitor(name: &str) {
    *WANTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(name.to_owned());
}

/// The window was just shown: to the monitor asked for, if another.
pub(crate) fn window_shown() {
    let Some(name) = WANTED.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let outputs = outputs();
    let Some(o) = outputs.iter().find(|o| o.name.eq_ignore_ascii_case(&name)) else {
        tracing::warn!(monitor = %name, "display: the monitor asked for is not connected; the window stays where it is");
        return;
    };
    if shown_output(&outputs) == Some(o.index as usize) {
        return;
    }
    MOVE_TO.store(o.monitor, Relaxed);
    if crate::host::post_move_to_monitor() {
        tracing::info!(monitor = %name, "display: the window goes to the monitor asked for");
    }
}

/// The monitor the window's thread is to move the window to (taken once).
pub(crate) fn take_move() -> Option<HMONITOR> {
    let m = MOVE_TO.swap(0, Relaxed);
    (m != 0).then_some(HMONITOR(m as *mut _))
}

// ------------------------------------------------------------------ stretch

/// 0 not set (the environment's `LARP_STRETCH`), 1 kept in proportion
/// (bars), 2 stretched to the window.
static STRETCH: AtomicU8 = AtomicU8::new(0);

/// Stretches the picture to the window (`on`) or keeps its proportion with
/// bars, from the next frame on.
pub fn set_stretch(on: bool) {
    let v = if on { 2 } else { 1 };
    if STRETCH.swap(v, Relaxed) != v {
        tracing::info!("display: picture {}", if on { "stretched to the window" } else { "kept in proportion (bars)" });
    }
}

/// Whether the picture is stretched to the window.
pub fn stretch() -> bool {
    match STRETCH.load(Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var("LARP_STRETCH").is_ok_and(|v| v.trim() == "1");
            STRETCH.store(if on { 2 } else { 1 }, Relaxed);
            on
        }
    }
}

// --------------------------------------------------------------- anisotropy

/// The anisotropy samplers are made with: 0 the title's own, 1 off, else
/// 2, 4, 8 or 16 (RDR2's `graphics.anisotropicFiltering` 0..4).
static ANISOTROPY: AtomicU32 = AtomicU32::new(0);

/// Sets the anisotropic filtering level for the samplers made from now
/// on: `None` the title's own, `Some(0)` off (1x), `Some(1..=4)` 2x..16x.
pub fn set_anisotropy(level: Option<u32>) {
    let ratio = level.map_or(0, |l| 1 << l.min(4));
    if ANISOTROPY.swap(ratio, Relaxed) != ratio {
        tracing::info!(
            "display: anisotropic filtering {} (samplers made from now on)",
            match ratio {
                0 => "the title's own".to_owned(),
                1 => "off".to_owned(),
                r => format!("{r}x"),
            }
        );
    }
}

/// The anisotropy samplers are made with, 0 for the title's own, 1 off.
pub(crate) fn anisotropy() -> u32 {
    ANISOTROPY.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_sizes_and_rates() {
        let m = |w, h, n| Mode { width: w, height: h, numerator: n, denominator: 1000 };
        let o = Output {
            index: 0,
            adapter: 0,
            on_adapter: 0,
            name: "\\\\.\\DISPLAY1".into(),
            desktop: [0, 0, 2560, 1440],
            monitor: 1,
            modes: vec![m(1920, 1080, 60000), m(2560, 1440, 59951), m(2560, 1440, 143998), m(1920, 1080, 120000)],
            refresh_hz: Some(144),
        };
        assert_eq!(o.size(), (2560, 1440));
        assert_eq!(o.sizes(), vec![(2560, 1440), (1920, 1080)]);
        assert_eq!(o.rates_at((2560, 1440)), vec![144, 60]);
    }

    #[test]
    fn present_args_drop_tearing_with_an_interval() {
        set_sync_interval(2);
        assert_eq!(present_args().0, 2);
        assert_eq!(present_args().1, DXGI_PRESENT(0));
        set_sync_interval(9);
        assert_eq!(sync_interval(), 4);
        set_sync_interval(0);
        assert_eq!(present_args().0, 0);
    }

    #[test]
    fn anisotropy_levels() {
        set_anisotropy(Some(4));
        assert_eq!(anisotropy(), 16);
        set_anisotropy(Some(1));
        assert_eq!(anisotropy(), 2);
        set_anisotropy(Some(0));
        assert_eq!(anisotropy(), 1);
        set_anisotropy(None);
        assert_eq!(anisotropy(), 0);
    }
}
