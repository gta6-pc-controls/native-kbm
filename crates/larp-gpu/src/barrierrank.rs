//! Barriers by the title's render phase (with `LARP_GPU_RANK`, `crate::cardzones`):
//! what each phase's barrier calls hold, the title's and the layer's apart, so the
//! phases the card spends most in can be read for barriers it does not need.
//!
//! Counted per phase (the title's render phase on the recording thread,
//! `crate::cardzones::scope_now`), every ~5 s one block, a frame each:
//! - The title's calls: barrier groups (`BarrierGroupsX`), legacy
//!   `ResourceBarrier`s, calls that recorded nothing, and calls with no work of
//!   the title's recorded since the list's barrier call before (back to back).
//! - Their buffer entries, passed as global barriers, by what they order:
//!   a write before and a read after, write and write, a read before and a
//!   write after (execution only), read and read, NO_ACCESS on a side, any
//!   access (COMMON); those dropped (SyncBefore or SyncAfter NONE); duplicates
//!   of an entry before them in the same call.
//! - Their texture entries: a layout change, the same layout (memory only), and
//!   of those read and read.
//! - The layer's own: copies between depth textures and their twins, its waits
//!   (after a clamp, around copies on the card), the title's pipeline syncs
//!   (each a full barrier), the wait a legacy barrier on a buffer adds, and the
//!   indirect executions by kind, with those run in parts behind a clamp.
//! - What the barrier switches took out (`LARP_BAR_*`, [`crate::barrierswitch`]).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use crate::barriers::{ACCESS_COMMON, Global};
use crate::host::HostList;

/// The access bits that write (D3D12_BARRIER_ACCESS): render target,
/// unordered access, depth write, stream output, copy and resolve
/// destination, ray-tracing structure write.
pub(crate) const ACCESS_WRITES: u32 = 0x8 | 0x10 | 0x20 | 0x100 | 0x400 | 0x1000 | 0x8000;
/// The access bits that only read: vertex, constant and index buffers, depth
/// read, shader resource, indirect argument (and predication), copy and
/// resolve source, ray-tracing structure read, shading rate source.
pub(crate) const ACCESS_READS: u32 = 0x1 | 0x2 | 0x4 | 0x40 | 0x80 | 0x200 | 0x800 | 0x2000 | 0x4000 | 0x1_0000;
const ACCESS_NO_ACCESS: u32 = 0x8000_0000;

/// Whether an access value names reads alone (some, and nothing else: not
/// COMMON, which is any access, nor NO_ACCESS).
pub(crate) fn reads_only(access: u32) -> bool {
    access != ACCESS_COMMON && access & !ACCESS_READS == 0
}

/// What a global barrier orders, by its accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// A write before, reads after: the memory made visible.
    WriteRead,
    /// Writes before and after.
    WriteWrite,
    /// Reads before, a write after: execution only.
    ReadWrite,
    /// Reads before and after: no hazard.
    ReadRead,
    /// NO_ACCESS on a side.
    NoAccess,
    /// Any access (COMMON) on a side.
    Any,
}

/// [`Order`] of a global barrier.
pub(crate) fn order(g: &Global) -> Order {
    let [before, after] = g.access;
    if before == ACCESS_COMMON || after == ACCESS_COMMON {
        return Order::Any;
    }
    if before & ACCESS_NO_ACCESS != 0 || after & ACCESS_NO_ACCESS != 0 {
        return Order::NoAccess;
    }
    match (before & ACCESS_WRITES != 0, after & ACCESS_WRITES != 0) {
        (true, false) => Order::WriteRead,
        (true, true) => Order::WriteWrite,
        (false, true) => Order::ReadWrite,
        (false, false) => Order::ReadRead,
    }
}

/// The counts of one phase ([`N`] by index).
type Counts = [u64; N_COUNT];

macro_rules! counts {
    ($($id:ident => $name:literal,)*) => {
        /// A count of [`Counts`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        #[allow(dead_code)]
        pub(crate) enum N { $($id,)* }
        const N_COUNT: usize = [$(stringify!($id)),*].len();
        const N_NAMES: [&str; N_COUNT] = [$($name),*];
    };
}

counts! {
    Calls => "title calls",
    Groups => "barrier groups calls",
    Legacy => "legacy ResourceBarrier calls",
    Empty => "calls that recorded nothing",
    BackToBack => "calls with no title work since the list's barrier call before",
    GlobalWriteRead => "globals write>read",
    GlobalWriteWrite => "globals write>write",
    GlobalReadWrite => "globals read>write",
    GlobalReadRead => "globals read>read",
    GlobalNoAccess => "globals with NO_ACCESS",
    GlobalAny => "globals any access",
    GlobalDuplicate => "globals repeating one of the same call",
    Dropped => "entries dropped (sync NONE)",
    TextureLayout => "textures changing layout",
    TextureSame => "textures keeping their layout",
    TextureSameReadRead => "textures keeping their layout read>read",
    TwinIn => "copies depth>twin",
    TwinOut => "copies twin>depth",
    WaitClamp => "layer waits after a clamp",
    WaitCopy => "layer waits around copies on the card",
    SyncFull => "title pipeline syncs (a full barrier each)",
    LegacyBufferWait => "waits a legacy buffer barrier adds",
    IndirectDraw => "indirect draws",
    IndirectDispatch => "indirect dispatches",
    IndirectMesh => "indirect mesh dispatches",
    IndirectParts => "indirect dispatches in parts (a clamp each)",
    OffReadRead => "taken out: read>read (LARP_BAR_READ_READ)",
    OffDuplicate => "taken out: duplicates (LARP_BAR_DEDUPE)",
    OffCalls => "calls taken out whole by the switches",
}

/// Whether the barriers are counted: with the card's ranking on.
#[inline]
pub(crate) fn on() -> bool {
    crate::cardzones::rank()
}

struct Window {
    since: Option<Instant>,
    frame: u64,
    /// By the scope's text address (0: none): its text and counts.
    phases: HashMap<usize, (Option<&'static str>, Counts)>,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

/// Seconds between blocks.
const WINDOW_SECS: f64 = 5.0;
/// Phases in a block, by title calls.
const TOP: usize = 16;

/// `f` on the counts of the phase recording on this thread now. With the
/// ranking off: nothing.
pub(crate) fn note(f: impl FnOnce(&mut Counts)) {
    if !on() {
        return;
    }
    let scope = crate::cardzones::scope_now();
    let key = scope.map_or(0, |s| s.as_ptr() as usize);
    let lines = {
        let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        let w = w.get_or_insert_with(|| Window {
            since: None,
            frame: crate::frame::current(),
            phases: HashMap::new(),
        });
        f(&mut w.phases.entry(key).or_insert((scope, [0; N_COUNT])).1);
        let now = Instant::now();
        let since = *w.since.get_or_insert(now);
        let secs = now.saturating_duration_since(since).as_secs_f64();
        if secs < WINDOW_SECS {
            return;
        }
        let frame = crate::frame::current();
        let frames = frame.saturating_sub(w.frame);
        w.frame = frame;
        w.since = Some(now);
        // (The block says the switches of the window that ends; the next
        // window flips them under `LARP_BAR_AB`.)
        let lines = {
            let phases: Vec<(Option<&'static str>, Counts)> = w.phases.drain().map(|(_, v)| v).collect();
            block(secs, frames, phases)
        };
        crate::barrierswitch::window_closed();
        lines
    };
    for line in lines {
        tracing::info!("{line}");
    }
}

/// `n` more of count `what` in the phase recording now.
#[inline]
pub(crate) fn add(what: N, n: u64) {
    if n > 0 && on() {
        note(|c| c[what as usize] += n);
    }
}

/// The block's lines: the head, then the phases with the most title calls.
pub(crate) fn block(secs: f64, frames: u64, mut phases: Vec<(Option<&'static str>, Counts)>) -> Vec<String> {
    let per = frames.max(1) as f64;
    phases.sort_by(|a, b| b.1[N::Calls as usize].cmp(&a.1[N::Calls as usize]).then(a.0.cmp(&b.0)));
    let mut all = [0u64; N_COUNT];
    for (_, c) in &phases {
        for (sum, n) in all.iter_mut().zip(c) {
            *sum += n;
        }
    }
    let mut lines = vec![format!(
        "gpu ranking barriers (LARP_GPU_RANK, per frame, {secs:.1} s, {frames} frames; switches: {}): all phases: {}",
        crate::barrierswitch::words(),
        counts_text(&all, per)
    )];
    for (scope, c) in phases.iter().take(TOP) {
        lines.push(format!(
            "gpu ranking barriers of {}: {}",
            scope.unwrap_or("no phase"),
            counts_text(c, per)
        ));
    }
    lines
}

/// The counts that are not zero, a frame each.
fn counts_text(c: &Counts, per: f64) -> String {
    let parts: Vec<String> = (0..N_COUNT)
        .filter(|&i| c[i] > 0)
        .map(|i| format!("{} {:.1}", N_NAMES[i], c[i] as f64 / per))
        .collect();
    if parts.is_empty() { "none".to_owned() } else { parts.join(", ") }
}

thread_local! {
    /// The list (its number) and the title's work counted in it at this
    /// thread's last barrier call ([`back_to_back`]).
    static LAST: std::cell::Cell<(u64, u32)> = const { std::cell::Cell::new((u64::MAX, 0)) };
}

/// Whether the title recorded no work into `list` since its barrier call
/// before on this thread; this call noted for the next.
pub(crate) fn back_to_back(list: &HostList) -> bool {
    let now = (list.id(), crate::cardzones::list_work_sum(list));
    LAST.replace(now) == now
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNC: [u32; 2] = [0x80, 0x80];

    fn g(before: u32, after: u32) -> Global {
        Global { sync: SYNC, access: [before, after] }
    }

    #[test]
    fn orders_by_access() {
        const UAV: u32 = 0x10;
        const SRV: u32 = 0x80;
        const ARGS: u32 = 0x200;
        assert_eq!(order(&g(UAV, SRV)), Order::WriteRead);
        assert_eq!(order(&g(UAV, UAV)), Order::WriteWrite);
        assert_eq!(order(&g(SRV, UAV)), Order::ReadWrite);
        assert_eq!(order(&g(SRV, SRV | ARGS)), Order::ReadRead);
        assert_eq!(order(&g(0, SRV)), Order::Any);
        assert_eq!(order(&g(SRV, 0)), Order::Any);
        assert_eq!(order(&g(ACCESS_NO_ACCESS, SRV)), Order::NoAccess);
        // A write among reads is a write.
        assert_eq!(order(&g(SRV | 0x400, SRV)), Order::WriteRead);
        assert!(reads_only(SRV | ARGS | 0x800));
        assert!(!reads_only(0));
        assert!(!reads_only(ACCESS_NO_ACCESS));
        assert!(!reads_only(SRV | UAV));
        // Every access bit is a read or a write, none both.
        assert_eq!(ACCESS_READS & ACCESS_WRITES, 0);
        assert_eq!(ACCESS_READS | ACCESS_WRITES, 0x1_FFFF);
    }

    #[test]
    fn a_block_ranks_phases_by_calls() {
        let mut lighting = [0; N_COUNT];
        lighting[N::Calls as usize] = 2000;
        lighting[N::GlobalReadRead as usize] = 300;
        let mut water = [0; N_COUNT];
        water[N::Calls as usize] = 500;
        let lines = block(5.0, 100, vec![(Some("phase 11: water"), water), (Some("phase 1: lighting"), lighting)]);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("all phases: title calls 25.0, globals read>read 3.0"), "{}", lines[0]);
        assert!(lines[1].starts_with("gpu ranking barriers of phase 1: lighting: title calls 20.0"), "{}", lines[1]);
        assert!(lines[2].contains("phase 11: water: title calls 5.0"), "{}", lines[2]);
    }
}
