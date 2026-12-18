//! What the title's UI texts say, in the log: the text of a help box, a
//! notification or any other rich text with input tokens, once per distinct
//! text, with the tokens it holds (`~INPUT_<action>~`) and the icon each one
//! got (build 1.0.2.1, RVAs from the preferred base `0x140000000`).
//! Log only, off by default: `LARP_PROMPT_TEXT_LOG=1` (texts with an input
//! token) or `all` (every text laid out). Nothing of the title's is written;
//! both functions run as before, with their own arguments.
//!
//! Why: what the player saw ("Press ~INPUT_MELEE_ATTACK~ to fight") is
//! reported from memory, and `crate::prompticons` logs action -> icon only.
//! The line here pairs the text with the actions and icons, with the frame
//! (the log's time stamp is the moment), to put the two side by side.
//!
//! Read from the 1.0.2.1 binary for this module (`RE\ui\log-texto-dicas.md`):
//! - `0x7bed20` (a text field's layout, slot of the vtables `0x61a2c90` and
//!   `0x61a3690`; it reads `"width"`/`"textWidth"`) calls `0x1561b30(field,
//!   out)`, whose only call of the rich-text converter is `0x1561ccc`:
//!   `0x1561fb0(resolver rcx, text rdx, out r8, r9b, 5 more on the stack)`.
//!   `text` is the field's string (`[field + 0x1b0]`, else `0xb853b0`'s), a
//!   C string of UTF-8 bytes: the converter looks for `~` in it with
//!   `strchr` (`0x1562183`) and writes Flash HTML (`<FONT FACE ...>`,
//!   `~%d~` for an icon) into `out` (room `0x1800`).
//! - A token whose name starts with `INPUT` or `ACTION` (or `BLIP_`,
//!   `DBLIP_`) goes to a callback (`0x22b8d90` -> `0x22b8e20` ->
//!   `0x1be3da0` -> `0x5b6c900`, the token's parameters), which asks the
//!   input icons, slot 0 of the vtable `0x62f3370` = `0x1d87150(this,
//!   name rdx, length r8, list r9, ...)`, the one call `0x5b6ca69`. That
//!   function looks the action up (`0x1ac58b0`: `INPUT...`, `INPUTHC_<hex>`
//!   or `ACTION...`), then `0x1b4e3d0` (`crate::prompticons`' hook; return
//!   address `0x141d871f2`) or the icon number of `INPUT_<n>`; the icons go
//!   to the list (`i32` at `+0`, count `u32` at `+0x18`, room 6).
//!
//! What it does: a detour on `0x1561fb0` reads the text (guarded copies of
//! 64-byte aligned pieces, at most [`MOST_TEXT`] bytes) before the title's
//! converter runs; a detour on `0x1d87150` notes, while the converter runs
//! on that thread, each token's name and the icons it added. After the
//! converter: a line when the text with those icons was not logged yet
//! (`hash` of the text's bytes and the icons; a text whose icons change with
//! the device in use is logged again; a number-like text, "113 m" or
//! "12:34", once for all its numbers), at most `LARP_PROMPT_TEXT_LOG_MAX`
//! lines (default 3000) and [`LINES_PER_SECOND`] a second (a text left out
//! by the second's budget is tried again at its next layout).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const PREFERRED: usize = 0x1_4000_0000;

/// The rich-text converter, detoured.
const CONVERTER: usize = 0x0156_1fb0;
/// `push r15; push r14; push r13`.
const CONVERTER_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// Its entry up to `mov r14, rdx` (the text) and the stack arguments' reads.
const CONVERTER_CODE: [u8; 0x30] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xb8,
    0x04, 0x00, 0x00, 0xc5, 0x78, 0x29, 0x84, 0x24, 0xa0, 0x04, 0x00, 0x00, 0xc5, 0xf8, 0x29, 0xbc,
    0x24, 0x90, 0x04, 0x00, 0x00, 0xc5, 0xf8, 0x29, 0xb4, 0x24, 0x80, 0x04, 0x00, 0x00, 0x49, 0x89,
];
/// Its only call (`0x1561b30`): `call 0x1561fb0`.
const CONVERTER_CALL: usize = 0x0156_1ccc;
const CONVERTER_CALL_CODE: [u8; 5] = [0xe8, 0xdf, 0x02, 0x00, 0x00];

/// The icons of an inline token (`rdx` = name, `r8` = its length, `r9` =
/// the icon list; 5 more on the stack), detoured.
const TOKEN_ICONS: usize = 0x01d8_7150;
/// `push r14; push rsi; push rdi; push rbx`.
const TOKEN_ICONS_PROLOGUE: [u8; 5] = [0x41, 0x56, 0x56, 0x57, 0x53];
const TOKEN_ICONS_CODE: [u8; 0x30] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48, 0x31, 0xc0, 0x83, 0x3d, 0x0a, 0x0a, 0xdf,
    0x08, 0x00, 0x0f, 0x85, 0x1d, 0x01, 0x00, 0x00, 0x48, 0x89, 0xd7, 0x48, 0x89, 0xd1, 0x4c, 0x89,
    0xc2, 0x4c, 0x89, 0xce, 0x4d, 0x89, 0xc6, 0xe8, 0x34, 0xe7, 0xd3, 0xff, 0x89, 0xc1, 0x89, 0xc3,
];
/// The input icons' vtable: slot 0 is [`TOKEN_ICONS`].
const ICONS_VTABLE: usize = 0x062f_3370;
/// Its one call (`0x5b6c900`): `mov [rsp+0x20], r12d; mov byte [rsp+0x28],
/// 1; call [rax]; test eax, eax; setg al`.
const TOKEN_CALL: usize = 0x05b6_ca5f;
const TOKEN_CALL_CODE: [u8; 0x11] = [
    0x44, 0x89, 0x64, 0x24, 0x20, 0xc6, 0x44, 0x24, 0x28, 0x01, 0xff, 0x10, 0x85, 0xc0, 0x0f, 0x9f,
    0xc0,
];

/// The icon list: count `u32` at `+0x18`, room for 6 `i32`.
const LIST_COUNT: usize = 0x18;
const LIST_ROOM: usize = 6;

/// A text is read up to its NUL, at most this many bytes (the converter's
/// output has room for `0x1800`).
const MOST_TEXT: usize = 0x1800;
/// The text in the line, at most (characters).
const MOST_SHOWN: usize = 600;
/// Lines a second at most (a menu that opens lays out many texts at once).
const LINES_PER_SECOND: u32 = 12;
/// Lines in a run, by default and at most (`LARP_PROMPT_TEXT_LOG_MAX`).
/// 09/12: 300 ran out at 19:58 UTC (play-v130rc1: 222 of the 300 were
/// "113 m", "12:34", "5 km"...): now 3000, and a number-like text is logged
/// once per shape ([`pure::seen_hash`]).
const DEFAULT_LINES: u64 = 3000;
const MOST_LINES: u64 = 20_000;
/// Tokens noted per text at most.
const MOST_TOKENS: usize = 8;
/// A token's name is read up to this many bytes.
const MOST_NAME: usize = 64;
const SUMMARY_EVERY_US: u64 = 5_000_000;

/// Which texts get a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    /// Texts with an `INPUT`/`ACTION` token.
    Tokens,
    /// Every text laid out.
    All,
}

static MODE: LazyLock<Mode> = LazyLock::new(|| {
    match larp_core::switch::word(
        "LARP_PROMPT_TEXT_LOG",
        &["0", "off", "1", "on", "tokens", "all"],
    ) {
        Some("1" | "on" | "tokens") => Mode::Tokens,
        Some("all") => Mode::All,
        _ => Mode::Off,
    }
});
static MAX_LINES: LazyLock<u64> = LazyLock::new(|| {
    std::env::var("LARP_PROMPT_TEXT_LOG_MAX")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_LINES, |n| n.min(MOST_LINES))
});

static BASE: AtomicUsize = AtomicUsize::new(0);
static IMAGE_SIZE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CONVERTER: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_TOKEN_ICONS: AtomicUsize = AtomicUsize::new(0);
/// This module's detour of `0x1d87150` is in place (then `crate::keymapscreen`
/// leaves that function to it and notes the resolved lists through its hook).
static TOKEN_ICONS_HOOKED: AtomicBool = AtomicBool::new(false);
static LINES: AtomicU64 = AtomicU64::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
static WITH_TOKENS: AtomicU64 = AtomicU64::new(0);
static UNREADABLE: AtomicU64 = AtomicU64::new(0);
static HELD_BACK: AtomicU64 = AtomicU64::new(0);
static LOGGED_WINDOW: AtomicU64 = AtomicU64::new(0);
static OUR_NS: AtomicU64 = AtomicU64::new(0);
static NEXT_SUMMARY_US: AtomicU64 = AtomicU64::new(0);
static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);
static SEEN: LazyLock<pure::Seen> = LazyLock::new(|| pure::Seen::new(4096));
static BUDGET: Mutex<pure::Budget> = Mutex::new(pure::Budget::new(LINES_PER_SECOND));

thread_local! {
    /// The converter runs on this thread (depth), and the tokens its
    /// callback resolved so far.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static CAPTURE: RefCell<pure::Capture> = const { RefCell::new(pure::Capture::EMPTY) };
}

fn now_us() -> u64 {
    CLOCK.elapsed().as_micros() as u64
}

// ---------------------------------------------------------------------------
// The pure parts (no title memory, no global state): tested below.
// ---------------------------------------------------------------------------

pub(crate) mod pure {
    use std::sync::atomic::{AtomicU64, Ordering};

    /// FNV-1a, 64 bits, from `seed` (the offset basis to start).
    pub const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;
    pub fn fnv1a(seed: u64, bytes: &[u8]) -> u64 {
        let mut h = seed;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// A number-like text: digits with at most separators (`.,:-+/%°'"`,
    /// spaces) and a unit of one or two ASCII letters (`113 m`, `5 km`,
    /// `12:34`, `1.234`): the radar's distances and the clock, laid out
    /// again at each change.
    pub fn number_like(text: &[u8]) -> bool {
        let mut digits = false;
        let mut letters = 0;
        for &b in text {
            match b {
                b'0'..=b'9' => digits = true,
                b' ' | b'.' | b',' | b':' | b'-' | b'+' | b'/' | b'%' | b'\'' | b'"' => {}
                b'a'..=b'z' | b'A'..=b'Z' => letters += 1,
                // ° in UTF-8.
                0xC2 | 0xB0 => {}
                _ => return false,
            }
        }
        digits && letters <= 2
    }

    /// The hash a text is logged once under: its bytes; a number-like
    /// text ([`number_like`]) with each run of digits as one `0`, so
    /// "113 m" and "87 m" are one line (09/12: 222 of the 300 lines of
    /// play-v130rc1 were such texts).
    pub fn seen_hash(text: &[u8]) -> u64 {
        if !number_like(text) {
            return fnv1a(FNV_START, text);
        }
        let mut shape = Vec::with_capacity(text.len());
        for &b in text {
            match b {
                b'0'..=b'9' if shape.last() == Some(&b'0') => {}
                b'0'..=b'9' => shape.push(b'0'),
                _ => shape.push(b),
            }
        }
        fnv1a(FNV_START ^ 0x6e75_6d62, &shape)
    }

    /// An inline token the converter hands to the input icons: the text
    /// between two `~`, its name up to `|` (the parameters after it:
    /// `MappingIndex=`, `Device=`, `PromptStyle=` ...).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Token {
        pub name: String,
        pub params: String,
    }

    /// What a token's name stands for (as `0x1ac58b0` and `0x1d87150` read it).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Meaning {
        /// `INPUT_<name>` / `ACTION_<name>`: an action by its name.
        Action(String),
        /// `INPUTHC_<hex>`: an action by its hash.
        Hash(u32),
        /// `INPUT_<n>`: an icon number (`Main_Button_<n>`).
        Icon(u32),
    }

    /// The converter's input tokens: names that start with `INPUT` or
    /// `ACTION` (the title also sends `BLIP_`/`DBLIP_` to the callback; they
    /// are no input). Other `~x~` tokens (`~n~`, `~s~`, `~b~`, colours) are
    /// skipped; an unclosed `~` ends the scan, as the converter's.
    pub fn input_tokens(text: &[u8]) -> Vec<Token> {
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.iter().position(|&b| b == b'~') {
            let after = &rest[open + 1..];
            let Some(close) = after.iter().position(|&b| b == b'~') else {
                break;
            };
            let inner = &after[..close];
            if inner.starts_with(b"INPUT") || inner.starts_with(b"ACTION") {
                let bar = inner.iter().position(|&b| b == b'|').unwrap_or(inner.len());
                out.push(Token {
                    name: String::from_utf8_lossy(&inner[..bar]).into_owned(),
                    params: String::from_utf8_lossy(inner.get(bar + 1..).unwrap_or(&[]))
                        .into_owned(),
                });
            }
            rest = &after[close + 1..];
        }
        out
    }

    pub fn meaning(name: &str) -> Meaning {
        if let Some(hex) = name.strip_prefix("INPUTHC_")
            && let Ok(h) = u32::from_str_radix(hex, 16)
            && h != 0
        {
            return Meaning::Hash(h);
        }
        if let Some(n) = name.strip_prefix("INPUT_")
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = n.parse::<u32>()
        {
            return Meaning::Icon(n);
        }
        Meaning::Action(name.to_owned())
    }

    /// The text for the log: lossy UTF-8, control bytes as `\xNN`, at most
    /// `most` characters (then `...(+N bytes)`).
    pub fn shown(text: &[u8], most: usize) -> String {
        let lossy = String::from_utf8_lossy(text);
        let mut out = String::new();
        let mut taken_bytes = 0;
        for (i, c) in lossy.chars().enumerate() {
            if i == most {
                let left = lossy.len() - taken_bytes;
                out.push_str(&format!("...(+{left} bytes)"));
                return out;
            }
            taken_bytes += c.len_utf8();
            if c.is_control() {
                out.push_str(&format!("\\x{:02x}", u32::from(c)));
            } else {
                out.push(c);
            }
        }
        out
    }

    /// The tokens a converter call resolved: each name's hash (FNV of the
    /// bytes `0x1d87150` got) and the icons it added. Fixed size: no heap on
    /// the title's thread for a text already logged.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Capture {
        pub count: usize,
        pub lost: bool,
        pub items: [(u64, [i32; 6], u8); 8],
    }

    impl Capture {
        pub const EMPTY: Capture = Capture {
            count: 0,
            lost: false,
            items: [(0, [0; 6], 0); 8],
        };

        pub fn push(&mut self, name_hash: u64, icons: &[i32]) {
            if self.count == self.items.len() {
                self.lost = true;
                return;
            }
            let mut kept = [0i32; 6];
            let n = icons.len().min(6);
            kept[..n].copy_from_slice(&icons[..n]);
            self.items[self.count] = (name_hash, kept, n as u8);
            self.count += 1;
        }

        /// The icons noted for a token's name (the first not yet used).
        pub fn icons_of(&self, name: &str, used: &mut [bool; 8]) -> Option<&[i32]> {
            let h = fnv1a(FNV_START, name.as_bytes());
            (0..self.count)
                .find(|&i| !used[i] && self.items[i].0 == h)
                .map(|i| {
                    used[i] = true;
                    let (_, icons, n) = &self.items[i];
                    &icons[..usize::from(*n)]
                })
        }

        /// A hash of every icon noted, in order (the device in use shows in it).
        pub fn icons_hash(&self) -> u64 {
            let mut h = FNV_START;
            for (name, icons, n) in &self.items[..self.count] {
                h = fnv1a(h, &name.to_le_bytes());
                for icon in &icons[..usize::from(*n)] {
                    h = fnv1a(h, &icon.to_le_bytes());
                }
                h = fnv1a(h, &[0xff]);
            }
            h
        }
    }

    /// The key a text and its icons are logged under (never 0: 0 is an empty slot).
    pub fn key(text_hash: u64, icons_hash: u64) -> u64 {
        let k = fnv1a(text_hash, &icons_hash.to_le_bytes());
        if k == 0 { 1 } else { k }
    }

    /// The keys logged: open addressing over atomics, no lock and no heap
    /// after it is made. A full table answers "seen" (no more lines).
    pub struct Seen {
        slots: Box<[AtomicU64]>,
    }

    impl Seen {
        pub fn new(slots: usize) -> Seen {
            let slots = slots.next_power_of_two().max(16);
            Seen {
                slots: (0..slots).map(|_| AtomicU64::new(0)).collect(),
            }
        }

        fn probe(&self, key: u64) -> impl Iterator<Item = &AtomicU64> {
            let mask = self.slots.len() - 1;
            let start = (key as usize) & mask;
            (0..self.slots.len().min(64)).map(move |i| &self.slots[(start + i) & mask])
        }

        pub fn contains(&self, key: u64) -> bool {
            for slot in self.probe(key) {
                match slot.load(Ordering::Relaxed) {
                    0 => return false,
                    k if k == key => return true,
                    _ => {}
                }
            }
            true
        }

        /// True when the key is new (and now kept).
        pub fn insert(&self, key: u64) -> bool {
            for slot in self.probe(key) {
                match slot.compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed) {
                    Ok(_) => return true,
                    Err(k) if k == key => return false,
                    Err(_) => {}
                }
            }
            false
        }
    }

    /// Lines a second: a window of one second, `per_second` lines in it.
    #[derive(Debug)]
    pub struct Budget {
        per_second: u32,
        window_us: u64,
        used: u32,
    }

    impl Budget {
        pub const fn new(per_second: u32) -> Budget {
            Budget {
                per_second,
                window_us: 0,
                used: 0,
            }
        }

        pub fn take(&mut self, now_us: u64) -> bool {
            if now_us.saturating_sub(self.window_us) >= 1_000_000 || self.window_us == 0 {
                self.window_us = now_us.max(1);
                self.used = 0;
            }
            if self.used < self.per_second {
                self.used += 1;
                true
            } else {
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Title memory.
// ---------------------------------------------------------------------------

/// The C string at `at`, up to its NUL (`None`: unreadable or no NUL in
/// [`MOST_TEXT`] bytes), read in 64-byte aligned pieces (a piece never
/// crosses a page, so never a region the guarded copy refuses whole).
///
/// # Safety
/// `at` is the text the title's converter is about to read, on its thread
/// (alive for the call; `crate::memcheck::read_bytes`' contract).
unsafe fn read_text(at: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(128);
    let mut cursor = at;
    while out.len() < MOST_TEXT {
        let end = (cursor | 63) + 1;
        let mut piece = [0u8; 64];
        let piece = &mut piece[..end - cursor];
        // SAFETY: the caller's promise; a guarded copy.
        if !unsafe { crate::memcheck::read_bytes(cursor, piece) } {
            return None;
        }
        if let Some(nul) = piece.iter().position(|&b| b == 0) {
            out.extend_from_slice(&piece[..nul]);
            return Some(out);
        }
        out.extend_from_slice(piece);
        cursor = end;
    }
    None
}

/// The icons of the list `0x1d87150` fills (`i32` at `+0`, count at `+0x18`).
///
/// # Safety
/// `list` is that call's list (the caller's stack, alive for the call).
unsafe fn read_list(list: usize) -> Option<([i32; LIST_ROOM], usize)> {
    let mut raw = [0u8; LIST_COUNT + 4];
    // SAFETY: the caller's promise; a guarded copy.
    if list == 0 || !unsafe { crate::memcheck::read_bytes(list, &mut raw) } {
        return None;
    }
    let count = u32::from_le_bytes([
        raw[LIST_COUNT],
        raw[LIST_COUNT + 1],
        raw[LIST_COUNT + 2],
        raw[LIST_COUNT + 3],
    ]);
    let mut icons = [0i32; LIST_ROOM];
    for (i, icon) in icons.iter_mut().enumerate() {
        *icon = i32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]]);
    }
    Some((icons, (count as usize).min(LIST_ROOM)))
}

// ---------------------------------------------------------------------------
// The detours.
// ---------------------------------------------------------------------------

type NineFn =
    unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> u64;

/// In place of `0x1d87150`: the title's, then (while the converter runs on
/// this thread) the token's name and the icons it added are noted.
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn token_icons_hook(
    this: usize,
    name: usize,
    len: usize,
    list: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
) -> u64 {
    let noting = DEPTH.with(Cell::get) > 0;
    // SAFETY: `list` is this call's list (title stack), read before and after.
    let before = if noting {
        unsafe { read_list(list) }.map_or(0, |(_, n)| n)
    } else {
        0
    };
    let original = ORIGINAL_TOKEN_ICONS.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached; the title's arguments, all nine forwarded.
    let r = unsafe {
        crate::carryprobe::call_with_carry_token(name, len, list, |n, l| {
            std::mem::transmute::<usize, NineFn>(original)(this, n, l, list, a5, a6, a7, a8, a9)
        })
    };
    // SAFETY: `list` is this call's list (title stack), alive for the call.
    unsafe { crate::keymapscreen::note_resolved_list(list) };
    if noting {
        let began = Instant::now();
        let mut bytes = [0u8; MOST_NAME];
        let n = len.min(MOST_NAME);
        // SAFETY: the token's name the title handed over (inside the text the
        // converter holds, on this thread), a guarded copy.
        let name_hash =
            if name != 0 && unsafe { crate::memcheck::read_bytes(name, &mut bytes[..n]) } {
                pure::fnv1a(pure::FNV_START, &bytes[..n])
            } else {
                0
            };
        // SAFETY: as above.
        let added = unsafe { read_list(list) }
            .map(|(icons, after)| icons[before.min(after)..after].to_vec());
        CAPTURE.with(|c| {
            c.borrow_mut()
                .push(name_hash, added.as_deref().unwrap_or(&[]))
        });
        OUR_NS.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
    r
}

/// In place of `0x1561fb0`: reads the text, runs the title's converter with
/// the token notes on, then the line when it is new.
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn converter_hook(
    resolver: usize,
    text: usize,
    out: usize,
    r9: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
) -> u64 {
    let original = ORIGINAL_CONVERTER.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached; the title's arguments, all nine forwarded.
    let call = || unsafe {
        std::mem::transmute::<usize, NineFn>(original)(resolver, text, out, r9, a5, a6, a7, a8, a9)
    };
    CALLS.fetch_add(1, Ordering::Relaxed);
    if text == 0 || LINES.load(Ordering::Relaxed) >= *MAX_LINES {
        return call();
    }
    let began = Instant::now();
    // SAFETY: the text the converter reads in this call, on this thread.
    let Some(raw) = (unsafe { read_text(text) }) else {
        UNREADABLE.fetch_add(1, Ordering::Relaxed);
        return call();
    };
    let tokens = pure::input_tokens(&raw);
    if !tokens.is_empty() {
        WITH_TOKENS.fetch_add(1, Ordering::Relaxed);
    }
    if raw.is_empty() || (*MODE == Mode::Tokens && tokens.is_empty()) {
        OUR_NS.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);
        return call();
    }
    let text_hash = pure::fnv1a(pure::FNV_START, &raw);
    OUR_NS.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);

    // The title's converter, with this thread's notes on (an outer call's
    // notes are kept aside and given back).
    let outer = CAPTURE.with(|c| c.replace(pure::Capture::EMPTY));
    DEPTH.with(|d| d.set(d.get() + 1));
    let r = call();
    DEPTH.with(|d| d.set(d.get() - 1));
    let capture = CAPTURE.with(|c| c.replace(outer));

    let began = Instant::now();
    let key = pure::key(pure::seen_hash(&raw), capture.icons_hash());
    if !SEEN.contains(key) {
        let allowed = BUDGET
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(now_us());
        if !allowed {
            HELD_BACK.fetch_add(1, Ordering::Relaxed);
        } else if SEEN.insert(key) {
            let line = LINES.fetch_add(1, Ordering::Relaxed) + 1;
            LOGGED_WINDOW.fetch_add(1, Ordering::Relaxed);
            log_text(&raw, &tokens, &capture, text_hash, key, line);
        }
    }
    OUR_NS.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);
    summary_if_due();
    r
}

/// An icon number as the log names it.
fn icon_name(icon: i32) -> String {
    match u32::try_from(icon) {
        Ok(n) if n >= larp_game::prompts::KEY_ICONS => {
            format!("{} ({n:#x})", larp_game::prompts::native_icon_text(n))
        }
        Ok(n) => format!("pad icon {n} (Main_Button_{n})"),
        Err(_) => "none (-1)".to_owned(),
    }
}

/// A token as the line shows it: its name, what the name stands for, and the icons drawn for it.
fn token_text(token: &pure::Token, capture: &pure::Capture, used: &mut [bool; 8]) -> String {
    let what = match pure::meaning(&token.name) {
        pure::Meaning::Action(name) => {
            match crate::actionnames::action_by_hash(crate::namehash::joaat(&name)) {
                Some(_) => String::new(),
                None => " (no action of that name known)".to_owned(),
            }
        }
        pure::Meaning::Hash(h) => format!(
            " (= {})",
            crate::actionnames::action_by_hash(h).unwrap_or("an unknown hash")
        ),
        pure::Meaning::Icon(n) => format!(" (icon number {n})"),
    };
    let params = if token.params.is_empty() {
        String::new()
    } else {
        format!("|{}", token.params)
    };
    let icons = match capture.icons_of(&token.name, used) {
        Some([]) => "no icon".to_owned(),
        Some(icons) => icons
            .iter()
            .map(|&i| icon_name(i))
            .collect::<Vec<_>>()
            .join(" + "),
        None => "not resolved in this layout".to_owned(),
    };
    format!("{}{params}{what} -> {icons}", token.name)
}

fn log_text(
    raw: &[u8],
    tokens: &[pure::Token],
    capture: &pure::Capture,
    text_hash: u64,
    key: u64,
    line: u64,
) {
    let mut used = [false; 8];
    let tokens_text = tokens
        .iter()
        .take(MOST_TOKENS)
        .map(|t| token_text(t, capture, &mut used))
        .collect::<Vec<_>>()
        .join(" | ");
    let contexts = crate::contextprobe::contexts_now(250_000)
        .into_iter()
        .take(4)
        .map(crate::contextprobe::context_label)
        .collect::<Vec<_>>()
        .join(",");
    tracing::info!(
        line,
        of = *MAX_LINES,
        text = %format_args!("\"{}\"", pure::shown(raw, MOST_SHOWN)),
        tokens = %tokens_text,
        tokens_lost = capture.lost,
        len = raw.len(),
        text_hash = format_args!("{text_hash:#018x}"),
        key = format_args!("{key:#018x}"),
        contexts = %contexts,
        callers = %title_callers(),
        frame = larp_gpu::frame::current(),
        "prompt text: a text laid out on screen (0x1561fb0; once per text and icons; tokens = name -> icon drawn)"
    );
}

/// The title's return addresses above our hook, as RVAs (at most 4: the
/// converter's caller `0x1561b30`, the field's layout `0x7bed20`, and who
/// laid the field out).
fn title_callers() -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let (base, size) = (
        BASE.load(Ordering::Acquire),
        IMAGE_SIZE.load(Ordering::Relaxed),
    );
    let mut frames = [std::ptr::null_mut(); 12];
    // SAFETY: fills at most `frames.len()` return addresses.
    let n = unsafe {
        RtlCaptureStackBackTrace(
            0,
            frames.len() as u32,
            frames.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    };
    frames[..usize::from(n)]
        .iter()
        .map(|&f| f as usize)
        .filter(|&a| a > base && a < base + size)
        .take(4)
        .map(|a| format!("{:#x}", PREFERRED + (a - base)))
        .collect::<Vec<_>>()
        .join(",")
}

/// One line each ~5 s while texts were logged or held back (or our work
/// took over 1 ms).
fn summary_if_due() {
    let now = now_us();
    let next = NEXT_SUMMARY_US.load(Ordering::Relaxed);
    if next == 0 {
        let _ = NEXT_SUMMARY_US.compare_exchange(
            0,
            now + SUMMARY_EVERY_US,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        return;
    }
    if now < next
        || NEXT_SUMMARY_US
            .compare_exchange(
                next,
                now + SUMMARY_EVERY_US,
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_err()
    {
        return;
    }
    let logged = LOGGED_WINDOW.swap(0, Ordering::Relaxed);
    let held = HELD_BACK.swap(0, Ordering::Relaxed);
    let calls = CALLS.swap(0, Ordering::Relaxed);
    let with_tokens = WITH_TOKENS.swap(0, Ordering::Relaxed);
    let unreadable = UNREADABLE.swap(0, Ordering::Relaxed);
    let ns = OUR_NS.swap(0, Ordering::Relaxed);
    // Quiet unless a text was logged or held back, or our work took more
    // than 1 ms in the window (what the hooks cost shows then).
    if logged == 0 && held == 0 && ns < 1_000_000 {
        return;
    }
    tracing::info!(
        converter_calls = calls,
        with_input_tokens = with_tokens,
        unreadable,
        logged,
        held_back_this_window = held,
        lines = LINES.load(Ordering::Relaxed),
        of = *MAX_LINES,
        our_us = ns / 1_000,
        frame = larp_gpu::frame::current(),
        "prompt text: the last ~5 s (texts laid out by 0x1561fb0; held back = over 12 lines a second, tried again at their next layout)"
    );
}

fn image_size(base: usize) -> usize {
    // SAFETY: a mapped image keeps its headers.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((nt + 0x50) as *const u32).read_unaligned() as usize
    }
}

fn bytes_match(base: usize, size: usize, rva: usize, expected: &[u8]) -> bool {
    if rva.saturating_add(expected.len()) > size {
        return false;
    }
    // SAFETY: inside the mapped image, whose headers gave its size.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
}

/// Places the two detours when `LARP_PROMPT_TEXT_LOG` is `1`/`all` and the
/// code is build 1.0.2.1's (every site's bytes, and the icons' vtable slot 0).
///
/// This module detoured `0x1d87150` (its hook notes the resolved icon
/// lists through `crate::keymapscreen::note_resolved_list` too).
pub(crate) fn token_icons_hooked() -> bool {
    TOKEN_ICONS_HOOKED.load(Ordering::Acquire)
}

/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    if *MODE == Mode::Off {
        return;
    }
    let size = image_size(base);
    let sites: [(&str, usize, &[u8]); 4] = [
        (
            "0x1561fb0 (the rich-text converter)",
            CONVERTER,
            &CONVERTER_CODE,
        ),
        (
            "0x1561ccc (its call in 0x1561b30)",
            CONVERTER_CALL,
            &CONVERTER_CALL_CODE,
        ),
        (
            "0x1d87150 (an inline token's icons)",
            TOKEN_ICONS,
            &TOKEN_ICONS_CODE,
        ),
        (
            "0x5b6ca5f (its call in 0x5b6c900)",
            TOKEN_CALL,
            &TOKEN_CALL_CODE,
        ),
    ];
    for (what, rva, code) in sites {
        if !bytes_match(base, size, rva, code) {
            tracing::warn!(
                at = format_args!("{:#x}", PREFERRED + rva),
                site = what,
                "prompt text: not build 1.0.2.1's code: no text log (LARP_PROMPT_TEXT_LOG)"
            );
            return;
        }
    }
    // SAFETY: the slot read is inside the image (checked).
    let slot = (ICONS_VTABLE + 8 <= size)
        .then(|| unsafe { ((base + ICONS_VTABLE) as *const usize).read_unaligned() });
    if slot != Some(base + TOKEN_ICONS) {
        tracing::warn!(
            "prompt text: the input icons' vtable 0x62f3370 slot 0 is not 0x1d87150: no text log"
        );
        return;
    }
    BASE.store(base, Ordering::Release);
    IMAGE_SIZE.store(size, Ordering::Relaxed);
    let hooks: [(&str, usize, &[u8], usize, &AtomicUsize); 2] = [
        (
            "1d87150",
            TOKEN_ICONS,
            &TOKEN_ICONS_PROLOGUE,
            token_icons_hook as *const () as usize,
            &ORIGINAL_TOKEN_ICONS,
        ),
        (
            "1561fb0",
            CONVERTER,
            &CONVERTER_PROLOGUE,
            converter_hook as *const () as usize,
            &ORIGINAL_CONVERTER,
        ),
    ];
    for (what, rva, prologue, hook, original) in hooks {
        // SAFETY: the caller's promise; whole instructions (pushes) without
        // branches or RIP-relative operands, at the function's entry.
        if let Err(e) = unsafe { larp_loader::detour(base + rva, prologue, &[], hook, original) } {
            tracing::warn!(function = what, error = %e, "prompt text: hook not placed (the one before it stays, it notes nothing without the converter's)");
            return;
        }
        if rva == TOKEN_ICONS {
            TOKEN_ICONS_HOOKED.store(true, Ordering::Release);
        }
    }
    tracing::info!(
        converter = format_args!("{:#x}", PREFERRED + CONVERTER),
        token_icons = format_args!("{:#x}", PREFERRED + TOKEN_ICONS),
        mode = ?*MODE,
        max_lines = *MAX_LINES,
        "prompt text: hooks placed (LARP_PROMPT_TEXT_LOG, log only): each new UI text with its input tokens and the icons drawn"
    );
}

#[cfg(test)]
mod tests {
    use super::pure::*;

    #[test]
    fn tokens_are_the_input_and_action_ones_with_their_parameters() {
        let t = input_tokens(b"Press ~INPUT_MELEE_ATTACK~ to fight.~n~Hold ~INPUT_AIM|PromptStyle=1~ and ~ACTION_X~ ~s~");
        assert_eq!(
            t,
            vec![
                Token {
                    name: "INPUT_MELEE_ATTACK".into(),
                    params: String::new()
                },
                Token {
                    name: "INPUT_AIM".into(),
                    params: "PromptStyle=1".into()
                },
                Token {
                    name: "ACTION_X".into(),
                    params: String::new()
                },
            ]
        );
    }

    #[test]
    fn other_tokens_and_an_unclosed_tilde_are_no_input() {
        assert!(input_tokens(b"~COLOR_RED~Warning~s~ ~b~bold~b~").is_empty());
        assert!(input_tokens(b"plain text").is_empty());
        assert!(input_tokens(b"").is_empty());
        assert!(input_tokens(b"~~").is_empty());
        // An unclosed `~` ends the scan.
        assert_eq!(input_tokens(b"~INPUT_A~ then ~INPUT_B").len(), 1);
        assert!(input_tokens(b"~BLIP_GANG~").is_empty());
        assert_eq!(input_tokens(b"x ~INPUT_39~ y").len(), 1);
    }

    #[test]
    fn accents_survive_and_tokens_after_them_are_found() {
        let text = "Aperte ~INPUT_SCRIPT_RUP~ para curar. Ação".as_bytes();
        let t = input_tokens(text);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].name, "INPUT_SCRIPT_RUP");
        assert_eq!(
            shown(text, 600),
            "Aperte ~INPUT_SCRIPT_RUP~ para curar. Ação"
        );
    }

    #[test]
    fn a_name_is_an_action_a_hash_or_an_icon_number() {
        assert_eq!(
            meaning("INPUT_MELEE_ATTACK"),
            Meaning::Action("INPUT_MELEE_ATTACK".into())
        );
        assert_eq!(meaning("INPUT_39"), Meaning::Icon(39));
        assert_eq!(meaning("INPUT_338"), Meaning::Icon(338));
        assert_eq!(meaning("INPUTHC_CDC4E4E9"), Meaning::Hash(0xcdc4_e4e9));
        assert_eq!(meaning("INPUTHC_zz"), Meaning::Action("INPUTHC_zz".into()));
        assert_eq!(meaning("INPUT_"), Meaning::Action("INPUT_".into()));
    }

    #[test]
    fn the_shown_text_is_cut_and_control_bytes_escaped() {
        assert_eq!(shown(b"a\tb\x01", 10), "a\\x09b\\x01");
        assert_eq!(shown(b"abcdef", 3), "abc...(+3 bytes)");
        assert_eq!(shown(b"\xff\xfeok", 10), "\u{fffd}\u{fffd}ok");
    }

    /// 09/12 (play-v130rc1, the 300 lines gone at 19:58 UTC): the radar's
    /// distances and the clock are one line per shape; words are not.
    #[test]
    fn number_like_texts_are_logged_once_per_shape() {
        for t in [
            "113 m", "87 m", "5 km", "1,5 km", "12:34", "7", "-3 %", "25°",
        ] {
            assert!(number_like(t.as_bytes()), "{t}");
        }
        for t in [
            "",
            "°",
            "VAZIO",
            "USAR",
            "Mapa 3",
            "~INPUT_JUMP~ 3",
            "113 mi a pé",
            "Ação 1",
        ] {
            assert!(!number_like(t.as_bytes()), "{t}");
        }
        assert_eq!(seen_hash(b"113 m"), seen_hash(b"87 m"));
        assert_eq!(seen_hash(b"12:34"), seen_hash(b"09:05"));
        assert_ne!(seen_hash(b"113 m"), seen_hash(b"5 km"));
        assert_ne!(seen_hash(b"113 m"), seen_hash(b"12:34"));
        assert_ne!(seen_hash(b"USAR"), seen_hash(b"SOLTAR"));
        assert_eq!(
            seen_hash(b"USAR"),
            fnv1a(FNV_START, b"USAR"),
            "a word keeps its own hash"
        );
        assert_ne!(
            seen_hash(b"0 m"),
            fnv1a(FNV_START, b"0 m"),
            "a shape never meets a text's own hash"
        );
    }

    #[test]
    fn the_same_text_and_icons_are_seen_once_and_other_icons_again() {
        let seen = Seen::new(64);
        let text = fnv1a(FNV_START, b"Press ~INPUT_MELEE_ATTACK~ to fight");
        let mut keyboard = Capture::EMPTY;
        keyboard.push(fnv1a(FNV_START, b"INPUT_MELEE_ATTACK"), &[0x152]);
        let mut pad = Capture::EMPTY;
        pad.push(fnv1a(FNV_START, b"INPUT_MELEE_ATTACK"), &[7]);
        let k1 = key(text, keyboard.icons_hash());
        let k2 = key(text, pad.icons_hash());
        assert_ne!(k1, k2);
        assert!(!seen.contains(k1));
        assert!(seen.insert(k1));
        assert!(seen.contains(k1));
        assert!(!seen.insert(k1));
        assert!(!seen.contains(k2));
        assert!(seen.insert(k2));
        let other = key(fnv1a(FNV_START, b"Hold ~INPUT_AIM~"), keyboard.icons_hash());
        assert!(!seen.contains(other));
    }

    #[test]
    fn a_full_table_says_seen_and_takes_no_more() {
        let seen = Seen::new(16);
        let mut new = 0;
        for k in 1..=40u64 {
            if seen.insert(k.wrapping_mul(0x9e37_79b9_7f4a_7c15)) {
                new += 1;
            }
        }
        assert_eq!(new, 16);
        assert!(seen.contains(12345));
        assert!(!seen.insert(12345));
    }

    #[test]
    fn a_key_is_never_the_empty_slot() {
        for a in 0..1000u64 {
            assert_ne!(key(a, a.wrapping_mul(31)), 0);
        }
    }

    #[test]
    fn captured_icons_go_to_their_token_by_name_in_order() {
        let mut c = Capture::EMPTY;
        c.push(fnv1a(FNV_START, b"INPUT_A"), &[0x141]);
        c.push(fnv1a(FNV_START, b"INPUT_B"), &[]);
        c.push(fnv1a(FNV_START, b"INPUT_A"), &[0x152, 0x153]);
        let mut used = [false; 8];
        assert_eq!(c.icons_of("INPUT_A", &mut used), Some(&[0x141][..]));
        assert_eq!(c.icons_of("INPUT_A", &mut used), Some(&[0x152, 0x153][..]));
        assert_eq!(c.icons_of("INPUT_A", &mut used), None);
        assert_eq!(c.icons_of("INPUT_B", &mut used), Some(&[][..]));
        assert_eq!(c.icons_of("INPUT_C", &mut used), None);
        for i in 0..10 {
            c.push(i, &[1, 2, 3, 4, 5, 6, 7]);
        }
        assert_eq!(c.count, 8);
        assert!(c.lost);
    }

    #[test]
    fn the_budget_gives_n_lines_a_second() {
        let mut b = Budget::new(3);
        assert!(b.take(10));
        assert!(b.take(20));
        assert!(b.take(30));
        assert!(!b.take(999_999));
        assert!(b.take(1_000_010));
        assert!(b.take(1_000_020));
        assert!(b.take(1_000_030));
        assert!(!b.take(1_000_040));
    }
}
