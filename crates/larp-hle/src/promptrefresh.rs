//! Probe of what rebuilds the button prompts on screen after the device in
//! use changes (build 1.0.2.1, RVAs from the preferred base `0x140000000`).
//! Log only, off by default: `LARP_PROMPT_REFRESH_PROBE=1`. Nothing of the
//! title's is written; every function runs as before.
//!
//! Read from the 1.0.2.1 binary for this module (07/12, report
//! `RE\ui\pad-tela-inicial-analise-2.md`, part 3):
//! - `0x140d8f300(id, a, b, c)` builds an event object of type `id` on its
//!   stack and dispatches it (`0xbb9650`). `0x85ea30` sends the "controller"
//!   event `0xcebcfd68` (the id of an event class: `IsA` `0x31c59f0`, parent
//!   `0xf3087a0b`); its listeners register by id at run time, so no code
//!   reference names them.
//! - The prompts' data source is the global `0x74dbb28` (vtable `0x6195cd0`),
//!   bound by `0x59f5ce0` to the UI's data bindings (`0x1cbfcd0`); its slot +8,
//!   `0x59d960(this, rdx, out)`, fills the list of up to 12 prompts (each
//!   through `0x2260630` -> `0x1b4e3d0`). It has no direct caller: the
//!   bindings call it through a pointer.
//! - The icon objects (`Main_Button_%d`) are made by `0x2a52d80`, whose only
//!   caller is `0x1be3da0`; `crate::keymapscreen` already detours `0x2a52d80`
//!   and hands its icon list here ([`note_icon_draw`]), so `0x1be3da0` needs
//!   no detour of its own.
//!
//! What it logs (decides, on the start screen and the Terms screen, whether
//! the title rebuilds the prompt list and the icon objects after the event):
//! - each `0xcebcfd68` sent (frame, the title's callers);
//! - each fill of the prompt list `0x59d960` and each icon list drawn in the
//!   120 frames after such an event (frames after it, `this`, the title's
//!   return addresses, the icons);
//! - a summary every ~5 s (events, fills, icon draws, and how many of them
//!   came after an event).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::LazyLock;

const PREFERRED: usize = 0x1_4000_0000;

/// The event sender (`ecx` = the event's type id), detoured.
const SEND_EVENT: usize = 0x00d8_f300;
/// `push r14; push rsi; push rdi; push rbp; push rbx`.
const SEND_EVENT_PROLOGUE: [u8; 6] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
const SEND_EVENT_CODE: [u8; 0x20] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xc0, 0x00, 0x00, 0x00, 0x4c, 0x8d, 0x74,
    0x24, 0x30, 0x89, 0xcd, 0x4c, 0x89, 0xce, 0x4c, 0x89, 0xc7, 0x48, 0x89, 0xd3, 0x48, 0xc7, 0x44,
];
/// The prompt source's fill (slot +8 of vtable `0x6195cd0`), detoured.
const FILL: usize = 0x0059_d960;
/// `push r15; push r14; push r13`.
const FILL_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const FILL_CODE: [u8; 0x20] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xb8,
    0x04, 0x00, 0x00, 0x4c, 0x89, 0xc6, 0x48, 0x8d, 0x44, 0x24, 0x30, 0x4c, 0x8d, 0x4c, 0x24, 0x28,
];
/// The prompt source's vtable and the pointer to the fill in it.
const SOURCE_VTABLE: usize = 0x0619_5cd0;
/// The "controller" event.
const CONTROLLER_EVENT: u32 = 0xcebc_fd68;
/// How long after an event a fill or an icon draw counts as following it.
const AFTER_FRAMES: u64 = 120;
const LINES_PER_KIND: u64 = 64;
const SUMMARY_EVERY_US: u64 = 5_000_000;

static ON: LazyLock<bool> = LazyLock::new(|| larp_core::switch::on("LARP_PROMPT_REFRESH_PROBE"));
static BASE: AtomicUsize = AtomicUsize::new(0);
static IMAGE_SIZE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SEND: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_FILL: AtomicUsize = AtomicUsize::new(0);

/// The frame of the last `0xcebcfd68` + 1 (0: none yet).
static EVENT_FRAME: AtomicU64 = AtomicU64::new(0);
static EVENTS: AtomicU64 = AtomicU64::new(0);
static FILLS: AtomicU64 = AtomicU64::new(0);
static FILLS_AFTER: AtomicU64 = AtomicU64::new(0);
static DRAWS: AtomicU64 = AtomicU64::new(0);
static DRAWS_AFTER: AtomicU64 = AtomicU64::new(0);
static EVENT_LINES: AtomicU64 = AtomicU64::new(0);
static FILL_LINES: AtomicU64 = AtomicU64::new(0);
static DRAW_LINES: AtomicU64 = AtomicU64::new(0);
static NEXT_SUMMARY_US: AtomicU64 = AtomicU64::new(0);
static CLOCK: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);

fn base() -> usize {
    BASE.load(Ordering::Acquire)
}

/// The probe is in.
pub(crate) fn active() -> bool {
    base() != 0
}

/// Frames since the last event, when it is at most [`AFTER_FRAMES`] old.
fn frames_after(event_frame_plus_one: u64, now: u64) -> Option<u64> {
    let event = event_frame_plus_one.checked_sub(1)?;
    let after = now.checked_sub(event)?;
    (after <= AFTER_FRAMES).then_some(after)
}

/// The title's return addresses above our hook, as RVAs (at most 3).
fn title_callers() -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let (base, size) = (base(), IMAGE_SIZE.load(Ordering::Relaxed));
    let mut frames = [std::ptr::null_mut(); 10];
    // SAFETY: fills at most `frames.len()` return addresses.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)]
        .iter()
        .map(|&f| f as usize)
        .filter(|&a| a > base && a < base + size)
        .take(3)
        .map(|a| format!("{:#x}", PREFERRED + (a - base)))
        .collect::<Vec<_>>()
        .join(",")
}

fn summary_if_due() {
    let now = CLOCK.elapsed().as_micros() as u64;
    let next = NEXT_SUMMARY_US.load(Ordering::Relaxed);
    if next == 0 {
        NEXT_SUMMARY_US.store(now + SUMMARY_EVERY_US, Ordering::Relaxed);
        return;
    }
    if now < next || NEXT_SUMMARY_US.compare_exchange(next, now + SUMMARY_EVERY_US, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    tracing::info!(
        controller_events = EVENTS.swap(0, Ordering::Relaxed),
        prompt_fills = FILLS.swap(0, Ordering::Relaxed),
        prompt_fills_after_event = FILLS_AFTER.swap(0, Ordering::Relaxed),
        icon_draws = DRAWS.swap(0, Ordering::Relaxed),
        icon_draws_after_event = DRAWS_AFTER.swap(0, Ordering::Relaxed),
        frame = larp_gpu::frame::current(),
        "prompt refresh probe: the last ~5 s (0xcebcfd68 sent, prompt list fills 0x59d960, icon lists drawn 0x2a52d80; 'after' = within 120 frames of the event)"
    );
}

type SendFn = unsafe extern "C" fn(u32, usize, usize, usize) -> u64;
type FillFn = unsafe extern "C" fn(usize, usize, usize, usize) -> u64;

/// In place of `0x140d8f300`: notes the "controller" event, then the title's.
unsafe extern "C" fn send_hook(id: u32, a: usize, b: usize, c: usize) -> u64 {
    if id == CONTROLLER_EVENT {
        let frame = larp_gpu::frame::current();
        EVENT_FRAME.store(frame + 1, Ordering::Relaxed);
        EVENTS.fetch_add(1, Ordering::Relaxed);
        if EVENT_LINES.fetch_add(1, Ordering::Relaxed) < LINES_PER_KIND {
            // SAFETY: `b` is the event's argument (`&kind`, `0x85ea30`), read only when set.
            let kind = if b != 0 { unsafe { (b as *const u32).read_unaligned() } } else { 0 };
            tracing::info!(
                kind = format_args!("{kind:#010x}"),
                callers = %title_callers(),
                frame,
                "prompt refresh probe: the \"controller\" event 0xcebcfd68 sent (0xd8f300)"
            );
        }
        summary_if_due();
    }
    // SAFETY: the detour stored the copy before the hook could be reached; the title's arguments.
    unsafe { std::mem::transmute::<usize, SendFn>(ORIGINAL_SEND.load(Ordering::Acquire))(id, a, b, c) }
}

/// The list `0x59d960` filled: item i at `out + 0x10 + i * 0x20`, its text
/// (a C string, `0x4fb5bf0` copies it) at `+0`, its action id at `+8`
/// (`-1` ends the list); read through `crate::memcheck`'s guarded copies.
/// (Its return value is not the count: the last call it makes leaves `rax`.)
fn item_texts(out: usize) -> String {
    let mut items = Vec::new();
    for i in 0..12usize {
        let item = out + 0x10 + i * 0x20;
        let mut head = [0u8; 12];
        // SAFETY: the list the title just filled, on its thread, guarded copy.
        if !unsafe { crate::memcheck::read_bytes(item, &mut head) } {
            break;
        }
        let text_at = usize::from_le_bytes(head[0..8].try_into().unwrap_or_default());
        let action = i32::from_le_bytes(head[8..12].try_into().unwrap_or_default());
        if action == -1 {
            break;
        }
        let mut raw = [0u8; 96];
        // SAFETY: as above (the item's own string).
        let text = if text_at != 0 && unsafe { crate::memcheck::read_bytes(text_at, &mut raw) } {
            text_of(&raw)
        } else {
            String::from("-")
        };
        items.push(format!("{action}:{text}"));
    }
    items.join(" | ")
}

/// The C string at the start of `raw`, control bytes as `\xNN`.
fn text_of(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    raw[..end]
        .iter()
        .map(|&b| if (0x20..0x7f).contains(&b) { char::from(b).to_string() } else { format!("\\x{b:02x}") })
        .collect()
}

/// In place of `0x59d960`: the title's fill, then the line.
unsafe extern "C" fn fill_hook(this: usize, rdx: usize, out: usize, r9: usize) -> u64 {
    // SAFETY: as above.
    let count = unsafe { std::mem::transmute::<usize, FillFn>(ORIGINAL_FILL.load(Ordering::Acquire))(this, rdx, out, r9) };
    FILLS.fetch_add(1, Ordering::Relaxed);
    let frame = larp_gpu::frame::current();
    if let Some(after) = frames_after(EVENT_FRAME.load(Ordering::Relaxed), frame) {
        FILLS_AFTER.fetch_add(1, Ordering::Relaxed);
        if FILL_LINES.fetch_add(1, Ordering::Relaxed) < LINES_PER_KIND {
            tracing::info!(
                frames_after_event = after,
                this = format_args!("{this:#x}"),
                out = format_args!("{out:#x}"),
                items = %item_texts(out),
                callers = %title_callers(),
                frame,
                "prompt refresh probe: prompt list filled (0x59d960) after the controller event (items = action id: the text the screen is given)"
            );
        }
    }
    summary_if_due();
    count
}

/// `crate::keymapscreen`'s detour of `0x2a52d80` (the icon objects; only
/// caller `0x1be3da0`) hands each icon list here: `list` = icons `i32` at
/// `+0`, count at `+0x18`, read through `crate::memcheck`'s checked copy.
pub(crate) fn note_icon_draw(list: usize) {
    if !active() || list == 0 {
        return;
    }
    DRAWS.fetch_add(1, Ordering::Relaxed);
    let frame = larp_gpu::frame::current();
    if let Some(after) = frames_after(EVENT_FRAME.load(Ordering::Relaxed), frame) {
        DRAWS_AFTER.fetch_add(1, Ordering::Relaxed);
        if DRAW_LINES.fetch_add(1, Ordering::Relaxed) < LINES_PER_KIND {
            let mut raw = [0u8; 0x1c];
            // SAFETY: the title's icon list of this `0x2a52d80` call (alive for
            // it, on its thread), read through `crate::memcheck`'s guarded copy.
            let icons = if unsafe { crate::memcheck::read_bytes(list, &mut raw) } {
                let count = u32::from_le_bytes([raw[0x18], raw[0x19], raw[0x1a], raw[0x1b]]).min(6) as usize;
                (0..count)
                    .map(|i| i32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]]).to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            } else {
                "unreadable".to_string()
            };
            tracing::info!(
                frames_after_event = after,
                icons = %icons,
                callers = %title_callers(),
                frame,
                "prompt refresh probe: icon objects drawn (0x2a52d80, from 0x1be3da0) after the controller event"
            );
        }
    }
    summary_if_due();
}

fn image_size(base: usize) -> usize {
    // SAFETY: a mapped image keeps its headers.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((nt + 0x50) as *const u32).read_unaligned() as usize
    }
}

fn bytes_match(base: usize, rva: usize, expected: &[u8]) -> bool {
    if rva.saturating_add(expected.len()) > image_size(base) {
        return false;
    }
    // SAFETY: inside the mapped image, whose headers gave its size.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
}

/// Places the probe when `LARP_PROMPT_REFRESH_PROBE=1` and the code is build
/// 1.0.2.1's (the two functions' bytes, and the vtable's slot +8 pointing at
/// the fill).
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    if !*ON {
        return;
    }
    let size = image_size(base);
    let checks: [(&str, usize, &[u8]); 2] = [
        ("d8f300 (event sender)", SEND_EVENT, &SEND_EVENT_CODE),
        ("59d960 (prompt list fill)", FILL, &FILL_CODE),
    ];
    if let Some(&(what, rva, _)) = checks.iter().find(|&&(_, rva, code)| !bytes_match(base, rva, code)) {
        tracing::warn!(
            at = format_args!("{:#x}", PREFERRED + rva),
            function = what,
            "prompt refresh probe: not build 1.0.2.1's code: no probe"
        );
        return;
    }
    // SAFETY: the slot read is inside the image (checked).
    let slot = (SOURCE_VTABLE + 16 <= size).then(|| unsafe { ((base + SOURCE_VTABLE + 8) as *const usize).read_unaligned() });
    if slot != Some(base + FILL) {
        tracing::warn!("prompt refresh probe: the prompt source's vtable 0x6195cd0 slot +8 is not 0x59d960: no probe");
        return;
    }
    BASE.store(base, Ordering::Release);
    IMAGE_SIZE.store(size, Ordering::Relaxed);
    let hooks: [(&str, usize, &[u8], usize, &AtomicUsize); 2] = [
        ("d8f300", SEND_EVENT, &SEND_EVENT_PROLOGUE, send_hook as *const () as usize, &ORIGINAL_SEND),
        ("59d960", FILL, &FILL_PROLOGUE, fill_hook as *const () as usize, &ORIGINAL_FILL),
    ];
    for (what, rva, prologue, hook, original) in hooks {
        // SAFETY: the caller's promise; whole instructions (pushes) without
        // branches or RIP-relative operands, at the function's entry.
        if let Err(e) = unsafe { larp_loader::detour(base + rva, prologue, &[], hook, original) } {
            tracing::warn!(function = what, error = %e, "prompt refresh probe: hook not placed");
            BASE.store(0, Ordering::Release);
            return;
        }
    }
    tracing::info!(
        sender = format_args!("{:#x}", PREFERRED + SEND_EVENT),
        fill = format_args!("{:#x}", PREFERRED + FILL),
        icon_draws = "0x2a52d80 through crate::keymapscreen (LARP_KEYMAP_SCREEN)",
        "prompt refresh probe: hooks placed (LARP_PROMPT_REFRESH_PROBE): the controller event, the prompt list's fills and the icon objects drawn after it"
    );
}

#[cfg(test)]
mod tests {
    use super::{frames_after, text_of};

    #[test]
    fn item_texts_stop_at_the_nul_and_show_control_bytes() {
        assert_eq!(text_of(b"~INPUT_30~ Accept\0junk"), "~INPUT_30~ Accept");
        assert_eq!(text_of(b"a\x01b\0"), "a\\x01b");
        assert_eq!(text_of(b"no end"), "no end");
    }

    #[test]
    fn a_fill_follows_the_event_for_120_frames() {
        assert_eq!(frames_after(0, 50), None);
        assert_eq!(frames_after(101, 100), Some(0));
        assert_eq!(frames_after(101, 220), Some(120));
        assert_eq!(frames_after(101, 221), None);
        assert_eq!(frames_after(101, 99), None);
    }
}
