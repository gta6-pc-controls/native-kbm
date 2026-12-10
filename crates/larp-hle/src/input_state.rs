//! The state the native input modules share: each module writes its own here
//! and reads the others' here, so no module reads another's internals.
//!
//! The modules then depend on each other one way only (`crate::keymap` <
//! `crate::contextprobe` < `crate::menucursor` < `crate::menumappings`), and
//! the actions that would close a loop are called by the mapper's tick
//! (`crate::nativekbm`), in the order the title's update needs them.
//!
//! - The device (`crate::nativekbm`): attached to the mapper, its update
//!   ours, the tick placed, the mapper's lock.
//! - The window's mouse (written on the window's thread by [`note_message`]):
//!   the cursor over the client area, the buttons, the wheel, the focus.
//! - The menus: the cursor mappings are live (`crate::menumappings`).
//! - The mouse axes' gain (`LARP_MINIGAME_MOUSE_GAIN`).
//! - The player's state (`crate::playerstate`): its bits and their names.
//!
//! Nothing here reads the title's memory or calls the title.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::LazyLock;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

// ---------------------------------------------------------------------------
// The device (`crate::nativekbm`).
// ---------------------------------------------------------------------------

/// The keyboard+mouse device is in one of the mapper's slots.
static ATTACHED: AtomicBool = AtomicBool::new(false);
/// The device's update is ours (`LARP_NATIVE_KBM_MOUSE`).
static UPDATE_OURS: AtomicBool = AtomicBool::new(false);
/// The tick is in the mapper's update.
static TICK_IN: AtomicBool = AtomicBool::new(false);
/// The mapper's updates so far (the tick's count).
static MAPPER_UPDATES: AtomicU64 = AtomicU64::new(0);
/// The title's lock and unlock functions and the mapper's lock (0: unknown).
static LOCK_FN: AtomicUsize = AtomicUsize::new(0);
static UNLOCK_FN: AtomicUsize = AtomicUsize::new(0);
static MAPPER_LOCK: AtomicUsize = AtomicUsize::new(0);

/// The keyboard+mouse device is in one of the mapper's slots (its keys
/// reach the mapper: `crate::keymap`).
pub(crate) fn keyboard_attached() -> bool {
    ATTACHED.load(Ordering::Relaxed)
}

pub(crate) fn set_keyboard_attached(on: bool) {
    ATTACHED.store(on, Ordering::Release);
}

/// The device delivers the mouse to the mapper itself
/// (`LARP_NATIVE_KBM_MOUSE`, attached): `crate::menumappings` sends none.
pub(crate) fn delivers_mouse() -> bool {
    UPDATE_OURS.load(Ordering::Relaxed) && ATTACHED.load(Ordering::Relaxed)
}

/// The device's update is ours from now on.
pub(crate) fn set_update_ours() {
    UPDATE_OURS.store(true, Ordering::Relaxed);
}

pub(crate) fn update_ours() -> bool {
    UPDATE_OURS.load(Ordering::Relaxed)
}

/// The tick is in the mapper's update (`crate::keymap::apply` runs there).
pub(crate) fn tick_placed() -> bool {
    TICK_IN.load(Ordering::Acquire)
}

pub(crate) fn set_tick_placed() {
    TICK_IN.store(true, Ordering::Release);
}

/// One more mapper update (the tick).
pub(crate) fn note_mapper_update() {
    MAPPER_UPDATES.fetch_add(1, Ordering::Relaxed);
}

/// How many times the mapper's update ran (`crate::mouselook` takes one
/// update's mouse once per camera node).
pub(crate) fn mapper_updates() -> u64 {
    MAPPER_UPDATES.load(Ordering::Relaxed)
}

type LockFn = unsafe extern "C" fn(usize);

/// The title's lock functions and the mapper's lock, once their bytes were
/// compared (`crate::nativekbm::install_tick`).
pub(crate) fn set_mapper_lock(lock: usize, unlock: usize, mapper_lock: usize) {
    LOCK_FN.store(lock, Ordering::Relaxed);
    UNLOCK_FN.store(unlock, Ordering::Relaxed);
    MAPPER_LOCK.store(mapper_lock, Ordering::Release);
}

/// Runs `f` with the mapper's lock held (the title's lock functions; the
/// lock is recursive, and the tick runs where the title takes it next);
/// `None`: the lock is not known (no tick).
pub(crate) fn with_mapper_lock<R>(f: impl FnOnce() -> R) -> Option<R> {
    let at = MAPPER_LOCK.load(Ordering::Acquire);
    if at == 0 {
        return None;
    }
    // SAFETY: the title's lock functions, whose bytes were compared before
    // `set_mapper_lock`.
    let (lock, unlock) = unsafe {
        (
            std::mem::transmute::<usize, LockFn>(LOCK_FN.load(Ordering::Relaxed)),
            std::mem::transmute::<usize, LockFn>(UNLOCK_FN.load(Ordering::Relaxed)),
        )
    };
    // SAFETY: the title's mapper lock, taken and given back on this thread.
    unsafe { lock(at) };
    let r = f();
    // SAFETY: as above.
    unsafe { unlock(at) };
    Some(r)
}

// ---------------------------------------------------------------------------
// The window's mouse (its thread writes it, [`note_message`]).
// ---------------------------------------------------------------------------

pub(crate) const BUTTON_LEFT: u8 = 1 << 0;
pub(crate) const BUTTON_RIGHT: u8 = 1 << 1;
pub(crate) const BUTTON_MIDDLE: u8 = 1 << 2;
pub(crate) const BUTTON_X1: u8 = 1 << 3;
pub(crate) const BUTTON_X2: u8 = 1 << 4;
/// One wheel notch (`WHEEL_DELTA`).
const WHEEL_NOTCH: i32 = 120;

/// The window's mouse is kept here (a module asked [`track_mouse`]).
static TRACKING: AtomicBool = AtomicBool::new(false);
/// The title's window (its messages come through [`note_message`]), 0 before.
static TITLE_WINDOW: AtomicUsize = AtomicUsize::new(0);
/// The Windows cursor over the client area, as a share of it.
static CURSOR_NX: AtomicU32 = AtomicU32::new(0x3f00_0000);
static CURSOR_NY: AtomicU32 = AtomicU32::new(0x3f00_0000);
static HAVE_POSITION: AtomicBool = AtomicBool::new(false);
static FOCUSED: AtomicBool = AtomicBool::new(true);
/// Buttons down now, and buttons that went down since the last frame's look.
static BUTTONS_DOWN: AtomicU8 = AtomicU8::new(0);
static BUTTONS_PRESSED: AtomicU8 = AtomicU8::new(0);
/// The same, for the mapper (its own look per mapper update, [`mouse_now`]).
static BUTTONS_PRESSED_MAPPINGS: AtomicU8 = AtomicU8::new(0);
/// Wheel notches not handed out yet, and the rest of a partial notch.
static WHEEL_UP: AtomicU32 = AtomicU32::new(0);
static WHEEL_DOWN: AtomicU32 = AtomicU32::new(0);
static WHEEL_REST: AtomicI32 = AtomicI32::new(0);
/// Button presses and releases the window got (the delivery check of
/// `crate::nativekbm`).
static BUTTON_CHANGES: AtomicU64 = AtomicU64::new(0);

/// Keeps the window's mouse (position, buttons, wheel) from now on.
pub(crate) fn track_mouse() {
    TRACKING.store(true, Ordering::Release);
}

/// The window's mouse is kept here: one of the native input switches is on.
/// Off, `gameinput::mouse` does exactly what it did before these modules.
pub(crate) fn tracking() -> bool {
    TRACKING.load(Ordering::Relaxed)
}

/// The title's window, once a message came (0 before).
pub(crate) fn title_window() -> usize {
    TITLE_WINDOW.load(Ordering::Relaxed)
}

/// The window has the focus (as its messages said last).
pub(crate) fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

/// The buttons down now.
pub(crate) fn buttons_down() -> u8 {
    BUTTONS_DOWN.load(Ordering::Relaxed)
}

/// Takes the buttons that went down since the last call (a frame's look).
pub(crate) fn take_pressed() -> u8 {
    BUTTONS_PRESSED.swap(0, Ordering::Relaxed)
}

/// Takes the count of button presses and releases since the last call.
pub(crate) fn take_button_changes() -> u64 {
    BUTTON_CHANGES.swap(0, Ordering::Relaxed)
}

/// Why the title's own values were kept for a read of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kept {
    NotKept = 0,
    Captured = 1,
    MapOpen = 2,
    F10Menu = 3,
    NoFocus = 4,
    NoPosition = 5,
}

impl Kept {
    pub(crate) fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Captured,
            2 => Self::MapOpen,
            3 => Self::F10Menu,
            4 => Self::NoFocus,
            5 => Self::NoPosition,
            _ => Self::NotKept,
        }
    }
}

/// Whether the mouse's own values go to the title now, or why not.
pub(crate) fn ours_now() -> Result<(), Kept> {
    if crate::modules::gameinput::mouse::mouse_captured() {
        return Err(Kept::Captured);
    }
    if crate::mapmouse::is_map_active() {
        return Err(Kept::MapOpen);
    }
    if crate::settings::is_open() {
        return Err(Kept::F10Menu);
    }
    if !FOCUSED.load(Ordering::Relaxed) {
        return Err(Kept::NoFocus);
    }
    if !HAVE_POSITION.load(Ordering::Relaxed) {
        return Err(Kept::NoPosition);
    }
    Ok(())
}

/// The Windows cursor over the client area, as a share of it.
pub(crate) fn cursor_norm() -> [f32; 2] {
    [
        f32::from_bits(CURSOR_NX.load(Ordering::Relaxed)),
        f32::from_bits(CURSOR_NY.load(Ordering::Relaxed)),
    ]
}

/// The mouse as the mapper gets it (`crate::nativekbm`'s update,
/// `crate::menumappings`' events).
#[derive(Clone, Copy, Debug)]
pub(crate) struct MouseNow {
    /// The Windows cursor over the client area, as a share of it.
    pub position: [f32; 2],
    /// Buttons down now, and buttons that went down since the last look.
    pub down: u8,
    pub pressed: u8,
    /// `None`: the mouse is the title's now (let go, focus, no map, no `F10` menu).
    pub why_not: Option<Kept>,
}

/// The mouse now (takes the presses since the last look).
pub(crate) fn mouse_now() -> MouseNow {
    MouseNow {
        position: cursor_norm(),
        down: buttons_for_title(BUTTONS_DOWN.load(Ordering::Relaxed)),
        pressed: buttons_for_title(BUTTONS_PRESSED_MAPPINGS.swap(0, Ordering::Relaxed)),
        why_not: ours_now().err(),
    }
}

/// The buttons the title's mapper may get: none while the open weapon
/// wheel's pointer owns them (`crate::menupointer::wheel_owns_buttons`, no
/// attack or aim under the wheel); the wheel's notches are not buttons.
pub(crate) fn buttons_for_title(bits: u8) -> u8 {
    if crate::menupointer::wheel_owns_buttons() { 0 } else { bits }
}

/// Takes one wheel notch up (or down), if any is waiting.
pub(crate) fn take_notch(up: bool) -> bool {
    let counter = if up { &WHEEL_UP } else { &WHEEL_DOWN };
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
        .is_ok()
}

/// Drops the waiting wheel notches (the mouse is not the title's now).
/// Notches dropped are counted and, the first few times, logged with the
/// caller (the weapon wheel's "the wheel does not change the item", 10/12).
#[track_caller]
pub(crate) fn clear_notches() {
    let pending = WHEEL_UP.swap(0, Ordering::Relaxed) + WHEEL_DOWN.swap(0, Ordering::Relaxed);
    WHEEL_REST.store(0, Ordering::Relaxed);
    if pending != 0 {
        WHEEL_DROPPED.fetch_add(u64::from(pending), Ordering::Relaxed);
        if WHEEL_LINES.fetch_add(1, Ordering::Relaxed) < WHEEL_LINES_MAX {
            let at = std::panic::Location::caller();
            tracing::info!(
                pending,
                caller = %format_args!("{}:{}", at.file(), at.line()),
                "input: mouse wheel notches dropped before the mapper got them"
            );
        }
    }
}

/// Mouse wheel counters for the logs (`crate::nativekbm`'s summary): legacy
/// `WM_MOUSEWHEEL` messages, raw input wheel packets, notches counted from
/// each, notches dropped by [`clear_notches`].
static WHEEL_LEGACY_MSGS: AtomicU64 = AtomicU64::new(0);
static WHEEL_LEGACY_SKIPPED: AtomicU64 = AtomicU64::new(0);
static WHEEL_RAW_MSGS: AtomicU64 = AtomicU64::new(0);
static WHEEL_COUNTED: AtomicU64 = AtomicU64::new(0);
static WHEEL_DROPPED: AtomicU64 = AtomicU64::new(0);
static WHEEL_LINES: AtomicU32 = AtomicU32::new(0);
const WHEEL_LINES_MAX: u32 = 40;
/// When raw input last carried the wheel (us of [`CLICK_CLOCK`], 0: never).
static RAW_WHEEL_US: AtomicU64 = AtomicU64::new(0);
/// A legacy `WM_MOUSEWHEEL` while the mouse is captured is left to raw
/// input when raw input carried the wheel this recently.
const RAW_WHEEL_FRESH_US: u64 = 2_000_000;

/// Takes the wheel counters since the last call: (legacy messages, legacy
/// skipped as raw's, raw packets, notches counted, notches dropped).
pub(crate) fn take_wheel_counts() -> (u64, u64, u64, u64, u64) {
    (
        WHEEL_LEGACY_MSGS.swap(0, Ordering::Relaxed),
        WHEEL_LEGACY_SKIPPED.swap(0, Ordering::Relaxed),
        WHEEL_RAW_MSGS.swap(0, Ordering::Relaxed),
        WHEEL_COUNTED.swap(0, Ordering::Relaxed),
        WHEEL_DROPPED.swap(0, Ordering::Relaxed),
    )
}

/// A wheel turn (`delta`: 120 a notch, + = forward/up) into notches.
fn add_wheel(delta: i32) {
    let total = WHEEL_REST.fetch_add(delta, Ordering::Relaxed) + delta;
    let notches = total / WHEEL_NOTCH;
    if notches != 0 {
        WHEEL_REST.fetch_sub(notches * WHEEL_NOTCH, Ordering::Relaxed);
        let counter = if notches > 0 { &WHEEL_UP } else { &WHEEL_DOWN };
        let n = notches.unsigned_abs().min(8);
        counter.fetch_add(n, Ordering::Relaxed);
        WHEEL_COUNTED.fetch_add(u64::from(n), Ordering::Relaxed);
    }
}

/// The wheel of a raw input packet of the captured mouse
/// (`gameinput::mouse`, `WM_INPUT`, `RI_MOUSE_WHEEL`): while the mouse is
/// captured the wheel is counted from raw input, which comes to the window
/// that holds the capture whatever window has the keyboard focus (the legacy
/// `WM_MOUSEWHEEL` goes to the focus window only).
pub(crate) fn note_raw_wheel(delta: i32) {
    if !TRACKING.load(Ordering::Relaxed) || delta == 0 {
        return;
    }
    WHEEL_RAW_MSGS.fetch_add(1, Ordering::Relaxed);
    RAW_WHEEL_US.store(CLICK_CLOCK.elapsed().as_micros() as u64 + 1, Ordering::Relaxed);
    add_wheel(delta);
}

/// A legacy `WM_MOUSEWHEEL` is counted: always with the mouse let go (no
/// raw input then); with it captured only while raw input does not carry
/// the wheel (one notch is not counted twice).
fn legacy_wheel_counts(captured: bool, raw_wheel_at: u64, now: u64) -> bool {
    !captured || raw_wheel_at == 0 || now.saturating_sub(raw_wheel_at) > RAW_WHEEL_FRESH_US
}

fn client_norm(hwnd: HWND, x: i32, y: i32) -> Option<[f32; 2]> {
    let mut rect = RECT::default();
    // SAFETY: a plain query on a live window.
    if unsafe { wm::GetClientRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    (w > 0 && h > 0).then(|| {
        [
            (x as f32 / w as f32).clamp(0.0, 1.0),
            (y as f32 / h as f32).clamp(0.0, 1.0),
        ]
    })
}

/// A mouse message marks the window focused only when it is the foreground
/// window (the focus messages say the rest).
fn mouse_message_focuses(window_is_foreground: bool) -> bool {
    window_is_foreground
}

/// The window's messages (its thread), before `gameinput::mouse` sees them:
/// the position, the buttons, the wheel and the focus, once a module keeps
/// the mouse ([`track_mouse`]).
pub(crate) fn note_message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) {
    if !TRACKING.load(Ordering::Relaxed) {
        return;
    }
    TITLE_WINDOW.store(hwnd as usize, Ordering::Relaxed);
    let (x, y) = (
        (lparam & 0xffff) as i16 as i32,
        ((lparam >> 16) & 0xffff) as i16 as i32,
    );
    let press = |button: u8| {
        BUTTON_CHANGES.fetch_add(1, Ordering::Relaxed);
        BUTTONS_DOWN.fetch_or(button, Ordering::Relaxed);
        BUTTONS_PRESSED.fetch_or(button, Ordering::Relaxed);
        BUTTONS_PRESSED_MAPPINGS.fetch_or(button, Ordering::Relaxed);
    };
    let release = |button: u8| {
        BUTTON_CHANGES.fetch_add(1, Ordering::Relaxed);
        BUTTONS_DOWN.fetch_and(!button, Ordering::Relaxed);
    };
    match message {
        wm::WM_MOUSEMOVE
        | wm::WM_LBUTTONDOWN
        | wm::WM_LBUTTONUP
        | wm::WM_RBUTTONDOWN
        | wm::WM_RBUTTONUP
        | wm::WM_MBUTTONDOWN
        | wm::WM_MBUTTONUP
        | wm::WM_XBUTTONDOWN
        | wm::WM_XBUTTONUP => {
            if let Some([nx, ny]) = client_norm(hwnd, x, y) {
                CURSOR_NX.store(nx.to_bits(), Ordering::Relaxed);
                CURSOR_NY.store(ny.to_bits(), Ordering::Relaxed);
                HAVE_POSITION.store(true, Ordering::Relaxed);
            }
            // Windows sends the mouse's messages to the window under the
            // cursor without the focus too (measured 07/12 16:19:17: a
            // CURSOR_X with the terminal in front): only the foreground
            // window's count as the focus.
            // SAFETY: plain query.
            if mouse_message_focuses(unsafe { wm::GetForegroundWindow() } == hwnd) {
                FOCUSED.store(true, Ordering::Relaxed);
            }
            match message {
                wm::WM_LBUTTONDOWN => press(BUTTON_LEFT),
                wm::WM_LBUTTONUP => release(BUTTON_LEFT),
                wm::WM_RBUTTONDOWN => press(BUTTON_RIGHT),
                wm::WM_RBUTTONUP => release(BUTTON_RIGHT),
                wm::WM_MBUTTONDOWN => press(BUTTON_MIDDLE),
                wm::WM_MBUTTONUP => release(BUTTON_MIDDLE),
                wm::WM_XBUTTONDOWN | wm::WM_XBUTTONUP => {
                    let button = match (wparam >> 16) & 0xffff {
                        1 => BUTTON_X1,
                        2 => BUTTON_X2,
                        _ => 0,
                    };
                    if button != 0 {
                        if message == wm::WM_XBUTTONDOWN {
                            press(button);
                        } else {
                            release(button);
                        }
                    }
                }
                _ => {}
            }
        }
        wm::WM_MOUSEWHEEL => {
            // `lparam` is in screen coordinates here: the position is not taken.
            let delta = i32::from(((wparam >> 16) & 0xffff) as u16 as i16);
            WHEEL_LEGACY_MSGS.fetch_add(1, Ordering::Relaxed);
            let captured = crate::modules::gameinput::mouse::mouse_captured();
            let now = CLICK_CLOCK.elapsed().as_micros() as u64 + 1;
            if legacy_wheel_counts(captured, RAW_WHEEL_US.load(Ordering::Relaxed), now) {
                add_wheel(delta);
            } else {
                WHEEL_LEGACY_SKIPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
        wm::WM_SETFOCUS => FOCUSED.store(true, Ordering::Relaxed),
        wm::WM_KILLFOCUS => lost_focus(),
        wm::WM_ACTIVATE => {
            if wparam & 0xffff == 0 {
                lost_focus();
            } else {
                FOCUSED.store(true, Ordering::Relaxed);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// The click that brings the window back.
// ---------------------------------------------------------------------------

/// A click on the inactive window activates it (`WM_MOUSEACTIVATE`, then
/// `WM_ACTIVATE` with `WA_CLICKACTIVE`) and Windows hands the same click on
/// as a button-down: a click to come back, not a press for the title
/// (reported 07/12: clicking back into the window fired the weapon in hand).
/// Those two messages arm [`activation_click`] for this long; the next
/// button-down then, and its button-up, go nowhere.
const ACTIVATION_CLICK_US: u64 = 1_000_000;
/// `WA_CLICKACTIVE` in `WM_ACTIVATE`'s low word.
const WA_CLICKACTIVE: usize = 2;
/// When the activation by a click was seen, + 1 (0: not armed).
static ACTIVATION_ARMED_US: AtomicU64 = AtomicU64::new(0);
/// The buttons whose down was eaten: their up is eaten too.
static EATEN_BUTTONS: AtomicU8 = AtomicU8::new(0);
static EATEN_LINES: AtomicU64 = AtomicU64::new(0);
static CLICK_CLOCK: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);

/// What one mouse button message does: `eat` it, and the state after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClickStep {
    eat: bool,
    armed_at: u64,
    eaten: u8,
}

/// A button message (`down`, `button` bit) at `now` (µs), with the
/// activation seen at `armed_at` (time + 1, 0 = not armed) and the `eaten`
/// buttons: the first down within [`ACTIVATION_CLICK_US`] of the activation
/// is eaten (and the activation used up), so is the up of an eaten button;
/// anything else goes on.
fn activation_click_step(armed_at: u64, now: u64, down: bool, button: u8, eaten: u8) -> ClickStep {
    if down {
        let armed = armed_at != 0 && now.saturating_sub(armed_at - 1) <= ACTIVATION_CLICK_US;
        if armed {
            return ClickStep { eat: true, armed_at: 0, eaten: eaten | button };
        }
        // A down without the activation (or too late): the button is the
        // user's again, the activation is over.
        return ClickStep { eat: false, armed_at: 0, eaten: eaten & !button };
    }
    if eaten & button != 0 {
        return ClickStep { eat: true, armed_at, eaten: eaten & !button };
    }
    ClickStep { eat: false, armed_at, eaten }
}

/// The button of a mouse button message: `(down, button bit)`.
fn button_of(message: u32, wparam: usize) -> Option<(bool, u8)> {
    let x = || match (wparam >> 16) & 0xffff {
        1 => BUTTON_X1,
        2 => BUTTON_X2,
        _ => 0,
    };
    let (down, button) = match message {
        wm::WM_LBUTTONDOWN => (true, BUTTON_LEFT),
        wm::WM_LBUTTONUP => (false, BUTTON_LEFT),
        wm::WM_RBUTTONDOWN => (true, BUTTON_RIGHT),
        wm::WM_RBUTTONUP => (false, BUTTON_RIGHT),
        wm::WM_MBUTTONDOWN => (true, BUTTON_MIDDLE),
        wm::WM_MBUTTONUP => (false, BUTTON_MIDDLE),
        wm::WM_XBUTTONDOWN => (true, x()),
        wm::WM_XBUTTONUP => (false, x()),
        _ => return None,
    };
    (button != 0).then_some((down, button))
}

/// The window's messages, first of all (its thread): arms on an activation
/// by a click; true when this button message is that click (or its
/// release), which then goes nowhere: not to [`note_message`], the mapper,
/// the virtual pad or the menus.
pub(crate) fn activation_click(message: u32, wparam: usize) -> bool {
    let now = CLICK_CLOCK.elapsed().as_micros() as u64;
    if message == wm::WM_MOUSEACTIVATE || (message == wm::WM_ACTIVATE && wparam & 0xffff == WA_CLICKACTIVE) {
        ACTIVATION_ARMED_US.store(now + 1, Ordering::Relaxed);
        return false;
    }
    let Some((down, button)) = button_of(message, wparam) else {
        return false;
    };
    let step = activation_click_step(
        ACTIVATION_ARMED_US.load(Ordering::Relaxed),
        now,
        down,
        button,
        EATEN_BUTTONS.load(Ordering::Relaxed),
    );
    ACTIVATION_ARMED_US.store(step.armed_at, Ordering::Relaxed);
    EATEN_BUTTONS.store(step.eaten, Ordering::Relaxed);
    if step.eat && down && EATEN_LINES.fetch_add(1, Ordering::Relaxed) < 16 {
        tracing::info!(
            button,
            frame = larp_gpu::frame::current(),
            "input: the click that brought the window back was eaten (down and up go to nothing: not a press for the title)"
        );
    }
    step.eat
}

/// No button-up messages are coming.
fn lost_focus() {
    EATEN_BUTTONS.store(0, Ordering::Relaxed);
    FOCUSED.store(false, Ordering::Relaxed);
    BUTTONS_DOWN.store(0, Ordering::Relaxed);
    BUTTONS_PRESSED.store(0, Ordering::Relaxed);
    BUTTONS_PRESSED_MAPPINGS.store(0, Ordering::Relaxed);
    clear_notches();
}

// ---------------------------------------------------------------------------
// The menus (`crate::menumappings`).
// ---------------------------------------------------------------------------

/// The cursor mappings are in a resolver and the mouse events go to the
/// mapper (`LARP_MENU_MAPPINGS`).
static MENU_MAPPINGS_LIVE: AtomicBool = AtomicBool::new(false);

/// The mouse goes to the title's mapper now (`crate::menumappings`).
pub(crate) fn menu_mappings_live() -> bool {
    MENU_MAPPINGS_LIVE.load(Ordering::Relaxed)
}

pub(crate) fn set_menu_mappings_live() {
    MENU_MAPPINGS_LIVE.store(true, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------
// The mouse axes (`keymap_mouse_axes.tsv`).
// ---------------------------------------------------------------------------

/// `LARP_MINIGAME_MOUSE_GAIN` (default 1, kept in 0.1..=50): the factor on
/// `MOUSE_X/Y` while a stick minigame whose right-stick axes take the mouse
/// is in the title's list of active contexts (`crate::contextprobe`). Those
/// contexts switch the camera off (`INPUT_LOOK_LR/UD` disallowed), so the
/// camera never sees the factor. One count is `crate::mouselook::UNIT`
/// (1/127, set for the camera): a slow mouse gives 0.01-0.15 a frame,
/// far from a stick pushed all the way; the probe of `0x8CA2E22A`/`0xBBA2A415`
/// measures what the minigame needs.
pub(crate) fn minigame_mouse_gain() -> f32 {
    static GAIN: LazyLock<f32> = LazyLock::new(|| {
        std::env::var("LARP_MINIGAME_MOUSE_GAIN")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|g| g.is_finite())
            .map_or(1.0, |g| g.clamp(0.1, 50.0))
    });
    *GAIN
}

// ---------------------------------------------------------------------------
// The player's state (`crate::playerstate`).
// ---------------------------------------------------------------------------

/// The last state's bits (0: off or not read yet).
static PLAYER_BITS: AtomicU32 = AtomicU32::new(0);

/// In play: no front end, pause or map, and a local player.
pub const PLAY: u32 = 1 << 0;
/// A weapon chosen for the main hand (A), and it is one (not unarmed).
pub const ARMED: u32 = 1 << 1;
/// The second item of the main hand (B) is a weapon.
pub const HELD: u32 = 1 << 2;
/// A hand holds a weapon now (component 0x4b).
pub const IN_HAND: u32 = 1 << 3;
pub const DRIVEBY: u32 = 1 << 4;
pub const AIMING: u32 = 1 << 5;
pub const SWIMMING: u32 = 1 << 6;
pub const UNDERWATER: u32 = 1 << 7;
pub const FALLING: u32 = 1 << 8;
pub const CLIMBING: u32 = 1 << 9;
pub const DIVING: u32 = 1 << 10;
pub const SHOOTING: u32 = 1 << 11;
pub const RAGDOLL: u32 = 1 << 12;

const STATE_NAMES: [(u32, &str); 13] = [
    (PLAY, "play"),
    (ARMED, "armed"),
    (HELD, "held"),
    (IN_HAND, "in_hand"),
    (DRIVEBY, "driveby"),
    (AIMING, "aiming"),
    (SWIMMING, "swimming"),
    (UNDERWATER, "underwater"),
    (FALLING, "falling"),
    (CLIMBING, "climbing"),
    (DIVING, "diving"),
    (SHOOTING, "shooting"),
    (RAGDOLL, "ragdoll"),
];

/// The player's state bits as `crate::playerstate` read them last (0: off
/// or not read yet).
pub fn player_bits() -> u32 {
    PLAYER_BITS.load(Ordering::Relaxed)
}

pub(crate) fn set_player_bits(bits: u32) {
    PLAYER_BITS.store(bits, Ordering::Relaxed);
}

/// The bits' names, `|`-joined (`-` for none).
pub fn bits_text(bits: u32) -> String {
    let names: Vec<&str> = STATE_NAMES
        .iter()
        .filter(|(b, _)| bits & b != 0)
        .map(|(_, n)| *n)
        .collect();
    if names.is_empty() {
        "-".to_owned()
    } else {
        names.join("|")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wheel's two paths (10/12, the weapon wheel's notches): the legacy
    /// message counts with the mouse let go; captured, only while raw input
    /// does not carry the wheel (no notch twice).
    #[test]
    fn the_wheel_counts_once_from_one_path() {
        assert!(legacy_wheel_counts(false, 5, 6), "let go: the message");
        assert!(legacy_wheel_counts(true, 0, 1_000_000), "captured, raw never had the wheel");
        assert!(!legacy_wheel_counts(true, 1_000_000, 1_500_000), "captured, raw carries it");
        assert!(legacy_wheel_counts(true, 1_000_000, 1_000_000 + RAW_WHEEL_FRESH_US + 1), "raw stopped carrying it");
    }

    /// The mouse over the window without the focus does not give it the focus.
    /// The click that activates the window is eaten, down and up; the next
    /// click goes on; a late click (past the window) or one without an
    /// activation goes on; an up of a button not eaten goes on.
    #[test]
    fn the_activation_click_is_eaten_down_and_up() {
        let t = 10_000_000;
        let armed = t + 1;
        let down = activation_click_step(armed, t + 20_000, true, BUTTON_LEFT, 0);
        assert_eq!(down, ClickStep { eat: true, armed_at: 0, eaten: BUTTON_LEFT });
        let up = activation_click_step(down.armed_at, t + 90_000, false, BUTTON_LEFT, down.eaten);
        assert_eq!(up, ClickStep { eat: true, armed_at: 0, eaten: 0 });
        let next = activation_click_step(up.armed_at, t + 400_000, true, BUTTON_LEFT, up.eaten);
        assert!(!next.eat);
        // Too late after the activation: the user's press.
        assert!(!activation_click_step(armed, t + ACTIVATION_CLICK_US + 1, true, BUTTON_LEFT, 0).eat);
        // No activation at all.
        assert!(!activation_click_step(0, t, true, BUTTON_RIGHT, 0).eat);
        // The up of another button than the one eaten goes on.
        assert!(!activation_click_step(0, t, false, BUTTON_RIGHT, BUTTON_LEFT).eat);
    }

    #[test]
    fn button_messages_name_their_button() {
        assert_eq!(button_of(wm::WM_LBUTTONDOWN, 0), Some((true, BUTTON_LEFT)));
        assert_eq!(button_of(wm::WM_RBUTTONUP, 0), Some((false, BUTTON_RIGHT)));
        assert_eq!(button_of(wm::WM_XBUTTONDOWN, 2 << 16), Some((true, BUTTON_X2)));
        assert_eq!(button_of(wm::WM_XBUTTONDOWN, 0), None);
        assert_eq!(button_of(wm::WM_MOUSEMOVE, 0), None);
    }

    #[test]
    fn only_the_foreground_window_takes_the_focus_from_the_mouse() {
        assert!(mouse_message_focuses(true));
        assert!(!mouse_message_focuses(false));
    }

    /// With no native input switch on (none is set in the tests, nor on
    /// main) no module keeps the window's mouse: its messages leave nothing
    /// here and `gameinput::mouse` sees them as before.
    #[test]
    fn nothing_is_kept_without_a_native_switch() {
        assert!(!TRACKING.load(Ordering::Relaxed));
        note_message(std::ptr::null_mut(), wm::WM_LBUTTONDOWN, 0, 0);
        note_message(std::ptr::null_mut(), wm::WM_MOUSEWHEEL, 120 << 16, 0);
        assert_eq!(BUTTONS_DOWN.load(Ordering::Relaxed), 0);
        assert!(!take_notch(true));
        assert_eq!(take_button_changes(), 0);
    }
}
