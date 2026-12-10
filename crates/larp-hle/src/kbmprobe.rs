//! Probe of the shop's PC branch (build 1.0.2.1; RVAs from the preferred base
//! `0x140000000`). Measurement only, off by default: `LARP_KBM_QUERY_PROBE=1`.
//! It answers, at run time: do the scripts ask the title "is the keyboard and
//! mouse in use?", which scripts (the shop's?), what the title answers, and
//! does anyone ask for the input context `GameMenuMouse` (`0xb754a08a`, the
//! mouse twin of `ShopCatalogue`), from where. Nothing the title reads or
//! returns is changed. Study: `RE\ui\sonda-ramo-pc-loja.md`.
//!
//! Read from the 1.0.2.1 binary for this module:
//! - `0x4bd2520` is the script native `IS_USING_KEYBOARD_AND_MOUSE` (the shvi
//!   native table, "corroborated"; its id `0xd81d48e75a8e2b98`, kept in the
//!   bridge itself, is `!rol64(0xa571d46727e2b718, 32)`, the id of the same
//!   native in GTA V and RDR2, the rule every id of the table follows:
//!   [`gta6_native_id`]). Its body, under the natives' lock `0x14aad44e0`, is
//!   `*(u64*)ctx->ret = 0`: it reads neither its argument nor any device.
//!   RDR2 PC's (`0xfb9714` -> `0xfde704`) reads the last input and answers
//!   "source type is key, mouse or cursor" ([`pc_formula`]). So in this build
//!   the answer is FALSE whatever our layer writes to `[0x9ab14c0]` /
//!   `[0xab7b114]`; this probe measures who asks.
//! - The script natives that ask for an input context: shvi `_0x57C08508BA6108A5`
//!   (bridge `0x4bc60c0` -> `0x5e8f690`) and `_0xFCF521ABE199E7EF` (bridge
//!   `0x4bc6130` -> `0x4befaa0`). Both call `0x19cfa60(out, 1, hash, mode,
//!   &bytes)`, the request `crate::contextprobe` already detours; the return
//!   addresses right after those calls ([`RET_NATIVE_A`], [`RET_NATIVE_B`])
//!   say a request came from a script. The other 24 callers of `0x19cfa60`
//!   are the title's C++.
//! - The script asking: `0x20f36c0` (`GET_HASH_OF_THIS_SCRIPT_NAME`'s body)
//!   is `0x4f61e80(&id)` (the running script thread's id, 0 for none),
//!   `0x4f61f30(id)` (the thread, null for none) and `[thread + 0x2b8]`.
//!   [`script_hash`] does the same, with both null checks, and only on the
//!   script natives' path (a script thread runs there).
//!
//! Lines: `kbm probe: ...`. The first [`FIRST_LINES`] calls of each (script,
//! caller) for the keyboard+mouse query and for each watched context, every
//! `GameMenuMouse` request up to [`GAME_MENU_MOUSE_LINES`], and a summary
//! every ~5 s while something was asked.
//!
//! Hook pattern as `crate::contextprobe` (the code bytes of build 1.0.2.1
//! are compared before anything is written; another build gets no hook and a
//! log line). GPL-3.0, like the other input modules.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use crate::namehash::joaat;

const PREFERRED: usize = 0x1_4000_0000;

static ON: LazyLock<bool> = LazyLock::new(|| larp_core::switch::on("LARP_KBM_QUERY_PROBE"));

/// The probe is asked for (`LARP_KBM_QUERY_PROBE=1`).
pub(crate) fn on() -> bool {
    *ON
}

// ---------------------------------------------------------------------------
// The title's code this module relies on (build 1.0.2.1).
// ---------------------------------------------------------------------------

/// `IS_USING_KEYBOARD_AND_MOUSE`'s bridge, detoured (log only).
const KBM_NATIVE: usize = 0x04bd_2520;
/// `push rsi; push rdi; sub rsp, 0x28`: whole instructions, no branch or
/// RIP-relative operand; the only branch back lands at `+0xf`.
const KBM_NATIVE_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28];
/// `0x4bd2520..0x4bd2569`: lock, `*ret = 0`, unlock; the id at `+0x3c`.
const KBM_NATIVE_CODE: [u8; 0x49] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x28, 0x48,
    0x8d, 0x3d, 0xaa, 0x1f, 0xf0, 0x05, 0x48, 0x89, 0xf9, 0xe8, 0x02, 0x26, 0x43, 0xfb, 0x48, 0x8b,
    0x46, 0x08, 0x48, 0x89, 0xf9, 0x48, 0xc7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x48, 0x83, 0xc4, 0x28,
    0x5f, 0x5e, 0xe9, 0x59, 0xb5, 0x1c, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0x98, 0x2b, 0x8e, 0x5a,
    0xe7, 0x48, 0x1d, 0xd8, 0x48, 0x89, 0x08, 0xeb, 0xc6,
];
/// The native's id in this build and in GTA V / RDR2 (alloc8or's NativeDB).
const KBM_NATIVE_ID: u64 = 0xd81d_48e7_5a8e_2b98;
const KBM_NATIVE_ID_PC: u64 = 0xa571_d467_27e2_b718;
const _: () = assert!(gta6_native_id(KBM_NATIVE_ID_PC) == KBM_NATIVE_ID);

/// The script natives that ask for an input context: bridges and bodies,
/// compared (not hooked): a request returning to [`RET_NATIVE_A`] or
/// [`RET_NATIVE_B`] is a script's.
const NATIVE_A_BRIDGE: usize = 0x04bc_60c0;
const NATIVE_A_BRIDGE_CODE: [u8; 0x62] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x40,
    0x48, 0x8d, 0x3d, 0x09, 0xe4, 0xf0, 0x05, 0x48, 0x89, 0xf9, 0xe8, 0x61, 0xea, 0x43, 0xfb, 0x48,
    0x8b, 0x06, 0x48, 0x8d, 0x5c, 0x24, 0x2c, 0x48, 0x89, 0xd9, 0x44, 0x8a, 0x40, 0x08, 0x44, 0x8a,
    0x48, 0x09, 0x8b, 0x10, 0xe8, 0x97, 0x95, 0x2c, 0x01, 0x48, 0x8b, 0x46, 0x08, 0x8b, 0x0b, 0x89,
    0x08, 0x48, 0x89, 0xf9, 0x48, 0x83, 0xc4, 0x30, 0x5b, 0x5f, 0x5e, 0xe9, 0xa0, 0x79, 0x1d, 0x00,
    0x48, 0x8b, 0x06, 0x48, 0xb9, 0xa5, 0x08, 0x61, 0xba, 0x08, 0x85, 0xc0, 0x57, 0x48, 0x89, 0x08,
    0xeb, 0xae,
];
const NATIVE_A_BODY: usize = 0x05e8_f690;
const NATIVE_A_BODY_CODE: [u8; 0x2d] = [
    0x48, 0x83, 0xec, 0x38, 0x89, 0xd0, 0x48, 0x8d, 0x54, 0x24, 0x36, 0x44, 0x88, 0x02, 0x44, 0x88,
    0x4a, 0x01, 0x48, 0x89, 0x54, 0x24, 0x20, 0xba, 0x01, 0x00, 0x00, 0x00, 0x41, 0x89, 0xc0, 0x45,
    0x31, 0xc9, 0xe8, 0xa9, 0x03, 0xb4, 0xfb, 0x90, 0x48, 0x83, 0xc4, 0x38, 0xc3,
];
const NATIVE_B_BRIDGE: usize = 0x04bc_6130;
const NATIVE_B_BRIDGE_CODE: [u8; 0x69] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x47,
    0x48, 0x8d, 0x3d, 0x99, 0xe3, 0xf0, 0x05, 0x48, 0x89, 0xf9, 0xe8, 0xf1, 0xe9, 0x43, 0xfb, 0x48,
    0x8b, 0x06, 0x48, 0x8d, 0x5c, 0x24, 0x2c, 0x8a, 0x48, 0x11, 0x44, 0x8a, 0x48, 0x10, 0x8b, 0x10,
    0x44, 0x8b, 0x40, 0x08, 0x88, 0x4c, 0x24, 0x20, 0x48, 0x89, 0xd9, 0xe8, 0x30, 0x99, 0x02, 0x00,
    0x48, 0x8b, 0x46, 0x08, 0x8b, 0x0b, 0x89, 0x08, 0x48, 0x89, 0xf9, 0x48, 0x83, 0xc4, 0x30, 0x5b,
    0x5f, 0x5e, 0xe9, 0x29, 0x79, 0x1d, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0xef, 0xe7, 0x99, 0xe1,
    0xab, 0x21, 0xf5, 0xfc, 0x48, 0x89, 0x08, 0xeb, 0xa7,
];
const NATIVE_B_BODY: usize = 0x04be_faa0;
const NATIVE_B_BODY_CODE: [u8; 0x32] = [
    0x48, 0x83, 0xec, 0x38, 0x44, 0x89, 0xc0, 0x41, 0x89, 0xd0, 0x8a, 0x54, 0x24, 0x60, 0x4c, 0x8d,
    0x54, 0x24, 0x36, 0x45, 0x88, 0x0a, 0x41, 0x89, 0xc1, 0x4c, 0x89, 0x54, 0x24, 0x20, 0x41, 0x88,
    0x52, 0x01, 0xba, 0x01, 0x00, 0x00, 0x00, 0xe8, 0x94, 0xff, 0xdd, 0xfc, 0x90, 0x48, 0x83, 0xc4,
    0x38, 0xc3,
];
/// After `call 0x19cfa60` in each body.
const RET_NATIVE_A: usize = NATIVE_A_BODY + 0x27;
const RET_NATIVE_B: usize = NATIVE_B_BODY + 0x2c;
#[cfg(test)]
const NATIVE_A_ID: u64 = 0x57c0_8508_ba61_08a5;
#[cfg(test)]
const NATIVE_B_ID: u64 = 0xfcf5_21ab_e199_e7ef;

/// `GET_HASH_OF_THIS_SCRIPT_NAME`'s body (`0x20f36c0`): compared, for the
/// thread's name hash at `+0x2b8`; its two callees are called.
const SCRIPT_HASH_BODY: usize = 0x020f_36c0;
const SCRIPT_HASH_BODY_CODE: [u8; 0x25] = [
    0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x74, 0x24, 0x2c, 0x48, 0x89, 0xf1, 0xe8, 0xae, 0xe7,
    0xe6, 0x02, 0x8b, 0x0e, 0xe8, 0x57, 0xe8, 0xe6, 0x02, 0x8b, 0x80, 0xb8, 0x02, 0x00, 0x00, 0x48,
    0x83, 0xc4, 0x30, 0x5e, 0xc3,
];
const THIS_THREAD_ID: usize = 0x04f6_1e80;
/// `0x4f61e80`: the id, 0 without a running thread (checks `0x4f61f30`'s null).
const THIS_THREAD_ID_CODE: [u8; 0x20] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x7c, 0x24, 0x2c, 0x48, 0x89, 0xce, 0x48,
    0x89, 0xf9, 0xe8, 0x69, 0x00, 0x00, 0x00, 0x8b, 0x0f, 0x31, 0xdb, 0x85, 0xc9, 0x74, 0x3f, 0xe8,
];
const THREAD_BY_ID: usize = 0x04f6_1f30;
/// `0x4f61f30`: id 0 gives null at once.
const THREAD_BY_ID_CODE: [u8; 0x11] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x85, 0xc9, 0x75, 0x08, 0x31, 0xc0, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3,
];
const SCRIPT_NAME_HASH_AT: usize = 0x2b8;
type ThisThreadIdFn = unsafe extern "C" fn(*mut u32);
type ThreadByIdFn = unsafe extern "C" fn(u32) -> usize;

/// The input system's last input and the device in use (`crate::lastinput`).
const LAST_INPUT: usize = 0x09ab_14c0;
const IN_USE: usize = 0x0ab7_b114;

const GAME_MENU_MOUSE: u32 = joaat("GameMenuMouse");
const SHOP_CATALOGUE: u32 = joaat("ShopCatalogue");
/// `ShopMenu` (by hash in the contexts file).
const SHOP_MENU: u32 = 0xed4a_bc4c;
const _: () = assert!(GAME_MENU_MOUSE == 0xb754_a08a);
const _: () = assert!(SHOP_CATALOGUE == 0x7685_ccab);

/// Lines for the first calls of each (script, caller).
const FIRST_LINES: u64 = 3;
/// Distinct (script, caller) keys that get first lines; later ones are counted.
const MAX_KEYS_LOGGED: usize = 96;
/// Every `GameMenuMouse` request gets a line, up to this many.
const GAME_MENU_MOUSE_LINES: u64 = 64;
const SUMMARY_EVERY_US: u64 = 5_000_000;
/// Title return addresses kept per call.
const CALLERS_KEPT: usize = 3;

// ---------------------------------------------------------------------------
// Pure parts (tested).
// ---------------------------------------------------------------------------

/// The id this build gives a native whose GTA V / RDR2 id is `pc`: the
/// halves swapped, then every bit flipped (`IS_CONTROL_PRESSED`
/// `0xf3a21bcd95725a4a` -> `0x6a8da5b50c5de432`, verified in the table).
pub(crate) const fn gta6_native_id(pc: u64) -> u64 {
    !pc.rotate_left(32)
}

/// What RDR2 PC's `IS_USING_KEYBOARD_AND_MOUSE` (`0xfde704`) answers for a
/// last input `{param << 8 | device}`: the source type (`param & 0xff000`)
/// is the keyboard (0), the mouse (`0x1000`) or the cursor (`0x2000`); the
/// pad (`0x3000`) and "none" (`0xf000`) are not.
pub(crate) const fn pc_formula(last: u32) -> bool {
    let kind = (last >> 8) & 0xff000;
    kind & 0xffff_cfff == 0 && kind != 0x3000
}

/// Where a request returned to: a script native or the title's C++.
fn via_native(caller: Option<usize>) -> &'static str {
    match caller {
        Some(RET_NATIVE_A) => "script native _0x57C08508BA6108A5 (0x4bc60c0 -> 0x5e8f690)",
        Some(RET_NATIVE_B) => "script native _0xFCF521ABE199E7EF (0x4bc6130 -> 0x4befaa0)",
        Some(_) => "C++ (not a script native)",
        None => "unknown (no title frame)",
    }
}

fn is_script_native(caller: Option<usize>) -> bool {
    matches!(caller, Some(RET_NATIVE_A | RET_NATIVE_B))
}

/// The contexts watched: `GameMenuMouse` and the shop's two.
fn watched_name(hash: u32) -> Option<&'static str> {
    match hash {
        GAME_MENU_MOUSE => Some("GameMenuMouse"),
        SHOP_CATALOGUE => Some("ShopCatalogue"),
        SHOP_MENU => Some("ShopMenu"),
        _ => None,
    }
}

/// The dedup key of a (script, caller): the script hash high, the first
/// caller's RVA low.
fn key_of(script: Option<u32>, caller: Option<usize>) -> u64 {
    (u64::from(script.unwrap_or(0)) << 32) | caller.map_or(0, |c| c as u64 & 0xffff_ffff)
}

/// Counts per key; says which calls get a line.
#[derive(Default)]
struct Dedup {
    calls: HashMap<u64, u64>,
    window: HashMap<u64, u64>,
}

impl Dedup {
    /// Counts a call of `key`; `Some(n)` (its number) when it gets a line.
    fn note(&mut self, key: u64) -> Option<u64> {
        let keys = self.calls.len();
        let known = self.calls.contains_key(&key);
        let n = self.calls.entry(key).or_insert(0);
        *n += 1;
        let n = *n;
        *self.window.entry(key).or_insert(0) += 1;
        (n <= FIRST_LINES && (known || keys < MAX_KEYS_LOGGED)).then_some(n)
    }

    /// The window's counts, most first (`key, count`), and a new window.
    fn take_window(&mut self) -> Vec<(u64, u64)> {
        let mut out: Vec<(u64, u64)> = self.window.drain().collect();
        out.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }
}

/// `script=0x... caller=0x...:count ...` of a window.
fn listing(counts: &[(u64, u64)]) -> String {
    if counts.is_empty() {
        return "none".to_owned();
    }
    let mut text: Vec<String> = counts
        .iter()
        .take(16)
        .map(|&(k, c)| format!("script {:#010x} at {:#x}: {c}", k >> 32, PREFERRED as u64 + (k & 0xffff_ffff)))
        .collect();
    if counts.len() > 16 {
        text.push(format!("+{} more", counts.len() - 16));
    }
    text.join(", ")
}

// ---------------------------------------------------------------------------
// State.
// ---------------------------------------------------------------------------

static BASE: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_KBM: AtomicUsize = AtomicUsize::new(0);
/// The script natives' bytes matched (the request's caller can be named).
static NATIVES_OK: AtomicBool = AtomicBool::new(false);
/// The thread functions' bytes matched ([`script_hash`] may call them).
static SCRIPT_OK: AtomicBool = AtomicBool::new(false);
static NEXT_SUMMARY_US: AtomicU64 = AtomicU64::new(0);
static GAME_MENU_MOUSE_SEEN: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct State {
    kbm: Dedup,
    /// Per watched context.
    requests: HashMap<u32, Dedup>,
    /// The scripts that asked for `ShopCatalogue`/`ShopMenu` (the shop's).
    shop_scripts: Vec<u32>,
    /// Those of them that asked the keyboard+mouse query.
    shop_scripts_asking: Vec<u32>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

fn now_us() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_micros() as u64
}

fn read_u32(rva: usize) -> u32 {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return 0;
    }
    // SAFETY: an RVA inside the mapped image (checked against its size at install).
    unsafe { ((base + rva) as *const u32).read_volatile() }
}

/// The title's return addresses above this probe, as RVAs (the first is
/// the hooked function's caller).
fn title_callers() -> Vec<usize> {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let (base, size) = (BASE.load(Ordering::Acquire), SIZE.load(Ordering::Relaxed));
    let mut frames = [std::ptr::null_mut(); 16];
    // SAFETY: fills at most `frames.len()` return addresses.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)]
        .iter()
        .map(|&f| f as usize)
        .filter(|&a| a > base && a < base + size)
        .map(|a| a - base)
        .take(CALLERS_KEPT)
        .collect()
}

fn callers_text(callers: &[usize]) -> String {
    if callers.is_empty() {
        return "none".to_owned();
    }
    callers.iter().map(|c| format!("{:#x}", PREFERRED + c)).collect::<Vec<_>>().join(" <- ")
}

/// The running script's name hash, as `GET_HASH_OF_THIS_SCRIPT_NAME` reads
/// it (`0x20f36c0`), with the null checks it leaves out. Only on a script
/// native's path (the callers make sure).
fn script_hash() -> Option<u32> {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !SCRIPT_OK.load(Ordering::Relaxed) {
        return None;
    }
    let mut id = 0u32;
    // SAFETY: the title's functions (bytes compared at install), on a
    // script thread inside a native: `0x4f61e80` writes the id (0 for none),
    // `0x4f61f30` returns the thread or null; the name hash is a `u32` of it.
    unsafe {
        std::mem::transmute::<usize, ThisThreadIdFn>(base + THIS_THREAD_ID)(&mut id);
        if id == 0 {
            return None;
        }
        let thread = std::mem::transmute::<usize, ThreadByIdFn>(base + THREAD_BY_ID)(id);
        if thread == 0 {
            return None;
        }
        Some(((thread + SCRIPT_NAME_HASH_AT) as *const u32).read_unaligned())
    }
}

fn script_text(script: Option<u32>) -> String {
    script.map_or_else(|| "none".to_owned(), |h| format!("{h:#010x}"))
}

// ---------------------------------------------------------------------------
// The keyboard+mouse query.
// ---------------------------------------------------------------------------

/// The script natives' context: `args`, `ret`, and a count that is negative
/// when the bridge only stamps its id into `args[0]`.
#[repr(C)]
struct NativeCtx {
    args: *mut u64,
    ret: *mut u64,
    count: i32,
}

type NativeFn = unsafe extern "C" fn(*mut NativeCtx);

/// In place of `0x4bd2520`: the title's, then a line.
unsafe extern "C" fn kbm_native_hook(ctx: *mut NativeCtx) {
    // SAFETY: the VM's context (the title's own bridge reads the same
    // fields); `args[0]` only when the count is not negative.
    let pad = unsafe {
        (!ctx.is_null() && (*ctx).count >= 0 && !(*ctx).args.is_null()).then(|| (*ctx).args.read() as u32 as i32)
    };
    let script = script_hash();
    let original = ORIGINAL_KBM.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached; the title's argument.
    unsafe { std::mem::transmute::<usize, NativeFn>(original)(ctx) };
    // SAFETY: the bridge just wrote the 8-byte return cell.
    let answer = unsafe { (!ctx.is_null() && !(*ctx).ret.is_null()).then(|| (*ctx).ret.read()) };
    let answer_text = answer.map_or_else(|| "null".to_owned(), |a| format!("{a:#x}"));
    let callers = title_callers();
    let caller = callers.first().copied();
    let (why, shop) = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let shop = script.is_some_and(|s| state.shop_scripts.contains(&s));
        if shop {
            let s = script.unwrap_or(0);
            if !state.shop_scripts_asking.contains(&s) {
                state.shop_scripts_asking.push(s);
            }
        }
        (state.kbm.note(key_of(script, caller)), shop)
    };
    if let Some(call) = why {
        let (in_use, last) = (read_u32(IN_USE), read_u32(LAST_INPUT));
        tracing::info!(
            script = %script_text(script),
            shop_script = shop,
            call,
            pad = ?pad,
            answer = %answer_text,
            pc_would_answer = pc_formula(in_use),
            in_use = format_args!("{in_use:#010x}"),
            last_input = format_args!("{last:#010x}"),
            callers = %callers_text(&callers),
            frame = larp_gpu::frame::current(),
            "kbm probe: a script asked IS_USING_KEYBOARD_AND_MOUSE (0x4bd2520, a constant 0 in this build); pc_would_answer = RDR2 PC's rule on [0xab7b114]"
        );
    }
    maybe_summary();
}

// ---------------------------------------------------------------------------
// The requests (from `crate::contextprobe`'s detour of `0x19cfa60`).
// ---------------------------------------------------------------------------

/// A request of `hash` the title just made (`arg2`, `mode` and the 4-byte
/// result as `crate::contextprobe` saw them). Only the watched contexts.
pub(crate) fn note_request(hash: u32, arg2: u32, mode: u32, result: Option<u32>) {
    if !*ON || BASE.load(Ordering::Acquire) == 0 {
        return;
    }
    let Some(name) = watched_name(hash) else {
        return;
    };
    let callers = title_callers();
    let caller = callers.first().copied();
    let named = NATIVES_OK.load(Ordering::Relaxed);
    let script = (named && is_script_native(caller)).then(script_hash).flatten();
    let why = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if hash != GAME_MENU_MOUSE {
            if let Some(s) = script {
                if !state.shop_scripts.contains(&s) {
                    state.shop_scripts.push(s);
                    tracing::info!(
                        script = %script_text(script),
                        context = name,
                        frame = larp_gpu::frame::current(),
                        "kbm probe: the shop's script (it asks for the shop's context); its keyboard+mouse queries are marked shop_script=true"
                    );
                }
            }
        }
        state.requests.entry(hash).or_default().note(key_of(script, caller))
    };
    let game_menu_mouse = hash == GAME_MENU_MOUSE;
    let seen = if game_menu_mouse { GAME_MENU_MOUSE_SEEN.fetch_add(1, Ordering::Relaxed) + 1 } else { 0 };
    if why.is_some() || (game_menu_mouse && seen <= GAME_MENU_MOUSE_LINES) {
        let (in_use, last) = (read_u32(IN_USE), read_u32(LAST_INPUT));
        let requests_of_it = if game_menu_mouse { seen } else { why.unwrap_or(0) };
        let via = if named { via_native(caller) } else { "not named (the natives' bytes differ)" };
        let result = result.map_or_else(|| "null".to_owned(), |r| format!("{r:#010x}"));
        let what = if game_menu_mouse { "GameMenuMouse REQUESTED (the shop's mouse twin)" } else { "a shop context requested" };
        tracing::info!(
            context = name,
            hash = format_args!("{hash:#010x}"),
            requests_of_it,
            via,
            script = %script_text(script),
            arg2 = format_args!("{arg2:#x}"),
            mode = format_args!("{mode:#x}"),
            result = %result,
            in_use = format_args!("{in_use:#010x}"),
            last_input = format_args!("{last:#010x}"),
            callers = %callers_text(&callers),
            frame = larp_gpu::frame::current(),
            "kbm probe: {what}"
        );
    }
    maybe_summary();
}

fn maybe_summary() {
    let now = now_us();
    let next = NEXT_SUMMARY_US.load(Ordering::Relaxed);
    if next == 0 {
        let _ = NEXT_SUMMARY_US.compare_exchange(0, now + SUMMARY_EVERY_US, Ordering::Relaxed, Ordering::Relaxed);
        return;
    }
    if now < next
        || NEXT_SUMMARY_US.compare_exchange(next, now + SUMMARY_EVERY_US, Ordering::Relaxed, Ordering::Relaxed).is_err()
    {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let kbm = state.kbm.take_window();
    let mut per_context: Vec<(u32, Vec<(u64, u64)>)> =
        state.requests.iter_mut().map(|(&h, d)| (h, d.take_window())).filter(|(_, w)| !w.is_empty()).collect();
    per_context.sort_unstable_by_key(|&(h, _)| h);
    if kbm.is_empty() && per_context.is_empty() {
        return;
    }
    let requests = per_context
        .iter()
        .map(|(h, w)| format!("{}: {}", watched_name(*h).unwrap_or("?"), listing(w)))
        .collect::<Vec<_>>()
        .join(" | ");
    let shops = state.shop_scripts.iter().map(|s| format!("{s:#010x}")).collect::<Vec<_>>().join(" ");
    let asking = state.shop_scripts_asking.iter().map(|s| format!("{s:#010x}")).collect::<Vec<_>>().join(" ");
    drop(state);
    let shops = if shops.is_empty() { "none yet".to_owned() } else { shops };
    let asking = if asking.is_empty() { "none".to_owned() } else { asking };
    tracing::info!(
        kbm_queries = %listing(&kbm),
        requests = %requests,
        shop_scripts = %shops,
        shop_scripts_asking_kbm = %asking,
        game_menu_mouse_total = GAME_MENU_MOUSE_SEEN.load(Ordering::Relaxed),
        pc_would_answer_now = pc_formula(read_u32(IN_USE)),
        frame = larp_gpu::frame::current(),
        "kbm probe: the last ~5 s"
    );
}

// ---------------------------------------------------------------------------
// Install.
// ---------------------------------------------------------------------------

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

/// Places the log-only detour on `IS_USING_KEYBOARD_AND_MOUSE` when
/// `LARP_KBM_QUERY_PROBE=1` and the code is build 1.0.2.1's; the requests
/// come through `crate::contextprobe` (which places its request detour when
/// this probe is on).
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    if !*ON {
        return;
    }
    let size = image_size(base);
    if IN_USE + 4 > size || LAST_INPUT + 4 > size {
        tracing::warn!("kbm probe: the image is too small for build 1.0.2.1: no hook");
        return;
    }
    BASE.store(base, Ordering::Release);
    SIZE.store(size, Ordering::Relaxed);
    let natives: [(usize, &[u8]); 4] = [
        (NATIVE_A_BRIDGE, &NATIVE_A_BRIDGE_CODE),
        (NATIVE_A_BODY, &NATIVE_A_BODY_CODE),
        (NATIVE_B_BRIDGE, &NATIVE_B_BRIDGE_CODE),
        (NATIVE_B_BODY, &NATIVE_B_BODY_CODE),
    ];
    let natives_ok = natives.iter().all(|&(rva, code)| bytes_match(base, rva, code));
    NATIVES_OK.store(natives_ok, Ordering::Relaxed);
    let script_ok = bytes_match(base, SCRIPT_HASH_BODY, &SCRIPT_HASH_BODY_CODE)
        && bytes_match(base, THIS_THREAD_ID, &THIS_THREAD_ID_CODE)
        && bytes_match(base, THREAD_BY_ID, &THREAD_BY_ID_CODE);
    SCRIPT_OK.store(script_ok, Ordering::Relaxed);
    if !bytes_match(base, KBM_NATIVE, &KBM_NATIVE_CODE) {
        tracing::warn!(
            at = format_args!("{:#x}", PREFERRED + KBM_NATIVE),
            natives_named = natives_ok,
            script_hash = script_ok,
            "kbm probe: IS_USING_KEYBOARD_AND_MOUSE is not build 1.0.2.1's code: no hook (the requests are still logged)"
        );
        return;
    }
    // SAFETY: the caller's promise; the prologue is whole instructions
    // without branches or RIP-relative operands, and the function's only
    // branch back lands after it.
    match unsafe {
        larp_loader::detour(base + KBM_NATIVE, &KBM_NATIVE_PROLOGUE, &[], kbm_native_hook as *const () as usize, &ORIGINAL_KBM)
    } {
        Ok(()) => tracing::info!(
            at = format_args!("{:#x}", PREFERRED + KBM_NATIVE),
            native_id = format_args!("{KBM_NATIVE_ID:#018x}"),
            natives_named = natives_ok,
            script_hash = script_ok,
            watched = "GameMenuMouse(0xb754a08a) ShopCatalogue(0x7685ccab) ShopMenu(0xed4abc4c)",
            "kbm probe: hook placed on IS_USING_KEYBOARD_AND_MOUSE (log only; the title's answer is returned unchanged)"
        ),
        Err(e) => tracing::warn!(error = %e, "kbm probe: hook not placed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_in(code: &[u8]) -> u64 {
        let at = code.windows(2).rposition(|w| w == [0x48, 0xb9]).expect("mov rcx, imm64");
        u64::from_le_bytes(code[at + 2..at + 10].try_into().unwrap())
    }

    /// The table's ids are GTA V / RDR2's with the halves swapped and the bits flipped.
    #[test]
    fn native_ids_follow_the_pc_ids() {
        assert_eq!(gta6_native_id(0xa571_d467_27e2_b718), 0xd81d_48e7_5a8e_2b98);
        assert_eq!(gta6_native_id(0xf3a2_1bcd_9572_5a4a), 0x6a8d_a5b5_0c5d_e432);
        let x = 0x1234_5678_9abc_def0u64;
        assert_eq!((!gta6_native_id(x)).rotate_left(32), x);
    }

    /// Each bridge keeps its own id: the code compared is the native's.
    #[test]
    fn the_bridges_hold_their_ids() {
        assert_eq!(id_in(&KBM_NATIVE_CODE), KBM_NATIVE_ID);
        assert_eq!(id_in(&NATIVE_A_BRIDGE_CODE), NATIVE_A_ID);
        assert_eq!(id_in(&NATIVE_B_BRIDGE_CODE), NATIVE_B_ID);
        assert_eq!(&KBM_NATIVE_CODE[..KBM_NATIVE_PROLOGUE.len()], &KBM_NATIVE_PROLOGUE);
        // `mov qword [rax], 0`: the constant answer.
        assert!(KBM_NATIVE_CODE.windows(7).any(|w| w == [0x48, 0xc7, 0x00, 0x00, 0x00, 0x00, 0x00]));
    }

    /// The return addresses follow the calls to `0x19cfa60` in the bodies.
    #[test]
    fn the_return_addresses_follow_the_request_calls() {
        assert_eq!(NATIVE_A_BODY_CODE[RET_NATIVE_A - NATIVE_A_BODY - 5], 0xe8);
        assert_eq!(NATIVE_B_BODY_CODE[RET_NATIVE_B - NATIVE_B_BODY - 5], 0xe8);
        let rel = |code: &[u8], ret: usize, body: usize| {
            let at = ret - body - 4;
            (ret as i64 + i64::from(i32::from_le_bytes(code[at..at + 4].try_into().unwrap()))) as usize
        };
        assert_eq!(rel(&NATIVE_A_BODY_CODE, RET_NATIVE_A, NATIVE_A_BODY), 0x019c_fa60);
        assert_eq!(rel(&NATIVE_B_BODY_CODE, RET_NATIVE_B, NATIVE_B_BODY), 0x019c_fa60);
        assert!(is_script_native(Some(RET_NATIVE_A)) && is_script_native(Some(RET_NATIVE_B)));
        assert!(!is_script_native(Some(0x0286_6d58)) && !is_script_native(None));
        assert!(via_native(Some(0x0286_6d58)).starts_with("C++"));
    }

    /// The script hash is read where `GET_HASH_OF_THIS_SCRIPT_NAME` reads it.
    #[test]
    fn the_script_hash_offset_is_the_natives() {
        let at = SCRIPT_HASH_BODY_CODE.windows(2).position(|w| w == [0x8b, 0x80]).unwrap();
        let off = u32::from_le_bytes(SCRIPT_HASH_BODY_CODE[at + 2..at + 6].try_into().unwrap());
        assert_eq!(off as usize, SCRIPT_NAME_HASH_AT);
    }

    /// RDR2 PC's rule: keys, mouse and cursor are the keyboard+mouse; pad and none are not.
    #[test]
    fn the_pc_rule_on_the_sources() {
        assert!(pc_formula(0x0000_5700)); // KEY_W, device 0
        assert!(pc_formula(0x0010_0a02)); // MOUSE_X, the keyboard+mouse device
        assert!(pc_formula(0x0010_0002)); // MOUSE_LEFT
        assert!(pc_formula(0x0020_0002)); // CURSOR_X
        assert!(!pc_formula(0x0030_1101)); // PAD_LY
        assert!(!pc_formula(0x0030_0b01)); // a pad button
        assert!(!pc_formula(0x00f0_00ff)); // the title's "none"
        assert!(!pc_formula(0x00e0_0000));
    }

    #[test]
    fn the_watched_contexts() {
        assert_eq!(watched_name(0xb754_a08a), Some("GameMenuMouse"));
        assert_eq!(watched_name(0x7685_ccab), Some("ShopCatalogue"));
        assert_eq!(watched_name(0xed4a_bc4c), Some("ShopMenu"));
        assert_eq!(watched_name(0x4418_df2d), None);
    }

    /// First lines per key, the rest counted; the window empties.
    #[test]
    fn dedup_by_script_and_caller() {
        let mut d = Dedup::default();
        let a = key_of(Some(0x1111_2222), Some(0x0123_4567));
        let b = key_of(None, Some(0x0123_4567));
        assert_ne!(a, b);
        assert_eq!(a >> 32, 0x1111_2222);
        assert_eq!((1..=5).map(|_| d.note(a)).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), None, None]);
        assert_eq!(d.note(b), Some(1));
        assert_eq!(d.take_window(), [(a, 5), (b, 1)]);
        assert!(d.take_window().is_empty());
        assert_eq!(d.note(a), None);
        for k in 0..MAX_KEYS_LOGGED as u64 {
            d.note(0x9_0000_0000 + k);
        }
        assert_eq!(d.note(0xffff_ffff_0000_0001), None);
        assert!(listing(&[(a, 5)]).contains("script 0x11112222 at 0x141234567: 5"));
        assert_eq!(listing(&[]), "none");
    }
}
