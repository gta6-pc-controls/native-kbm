//! Command ranking (`LARP_CMD_RANK=1`, off by default): where the CPU of a
//! frame goes, command by command, so the costliest one can be taken to
//! RDR2's way of issuing it and the ranking run again to measure the gain.
//!
//! Rows ([`Row`], names stable: they are the keys for the comparison with
//! RDR2's counter, `RE\rdr2\contador-desenhos`):
//! - `list.*`, `allocator.*`, `fence.*`: every method of the title's command
//!   lists (`crate::list`'s table), its allocators' reset and its fences'
//!   CPU calls. Counted at every call; their time is sampled, 1 call in
//!   [`STRIDE`] per thread and method (each method its own sequence, so a
//!   repeating pattern of methods cannot hide one), net of a calibrated empty
//!   timer pair (V39's and E28's way: the median of [`EMPTY_PAIRS`] pairs
//!   at the switch's first read), and scaled back to all calls (sampled time
//!   times calls over samples).
//! - `queue.*`: the title's queue calls (`ExecuteCommandLists`, `Signal`,
//!   `Wait`, the present), outside larp's stages below.
//! - `larp submit: *`, `larp execute_late: *`, `larp land: *`, ...: larp's
//!   own stages around a submission and a present, at the boundaries
//!   `crate::submitzones` already has for the profiler; `larp wait: *` and
//!   `larp host D3D12 call`: the waits and host calls inside them. Rows of
//!   this group are few a frame and each call is timed (the timer pair is
//!   tens of ns against stages of µs to ms), net of half an empty pair a
//!   segment (one clock read per boundary). They are exclusive: a stage
//!   interrupted by a place entered inside it gives that time to the place.
//!   A title method timed while a place runs inside it (a list cut that
//!   submits) gives that time to the place, not to itself; title methods
//!   called inside larp's places (larp's own calls of them) are not counted.
//!
//! - `draw stage: *` ([`Stage`]): where larp's time goes inside a sampled
//!   draw, dispatch or indirect execution (the [`PARENTS`] rows), at marks
//!   [`stage`] puts along the path (`crate::draw`): each segment from a mark
//!   to the next (or the call's end) is its stage's, net of half an empty
//!   pair and of larp's places entered inside it, and the title row's own
//!   sample is net of the marks' clock reads, so its figure stays the one
//!   measured without them. Per parent row and summed over them, scaled as
//!   the parent's time is. Not in the top rows or the sum (they are inside
//!   the title rows), one line each after them.
//! - Pre-draw counts ([`Event`]): how often the path finds what it needs
//!   kept (memo hits, standing tables, root arguments the list had), counted
//!   at every call.
//!
//! Every ~5 s, one block ([`report`]): the top [`TOP`] rows by ms a frame,
//! the sum against the frame time, the threads, lists and submissions, and
//! every row's calls a frame; then the draw stages and the pre-draw counts.
//! Off, each instrumented call and each mark costs one relaxed atomic load.

use std::cell::UnsafeCell;
use std::ffi::OsStr;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize};
use std::time::Instant;

/// The switch: on only for exactly `1` (trimmed), as E28's.
pub(crate) const SWITCH: &str = "LARP_CMD_RANK";

/// Title methods: 1 call in this many is timed, per thread and method.
pub(crate) const STRIDE: u32 = 64;

/// Seconds between blocks.
const WINDOW_SECS: f64 = 5.0;

/// Rows in the ranking.
const TOP: usize = 20;

/// Empty timer pairs timed at the switch's first read (V39's count).
const EMPTY_PAIRS: usize = 4096;

/// A thread's counts go to the shared totals every this many title calls.
const FLUSH_EVERY: u32 = 1024;

/// Threads named in the totals; past these, one row for the rest.
const MAX_THREADS: usize = 48;

/// Places open at once on a thread (deeper ones are not timed).
const MAX_DEPTH: usize = 16;

/// Calls of the guard timed at the switch's first read, for its own cost.
const GUARD_CALIBRATION_CALLS: u32 = 1 << 16;

/// What a row is, for the sums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A title method of a list, allocator or fence: counted, time sampled.
    Title,
    /// A title queue call, outside larp's stages: every call timed.
    Queue,
    /// A stage of larp's own: every call timed.
    Stage,
    /// A wait or host call of larp's own: every call timed.
    Wait,
    /// The calibration's own rows: never reported.
    Hidden,
}

macro_rules! rows {
    ($($id:ident => $kind:ident $name:literal,)*) => {
        /// A ranked row: a title method or a larp stage.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        #[allow(dead_code)] // some rows exist only on some paths
        pub(crate) enum Row { $($id,)* }
        /// How many rows.
        pub(crate) const ROWS: usize = [$(stringify!($id)),*].len();
        /// Each row's name, as logged: stable keys.
        pub(crate) const NAMES: [&str; ROWS] = [$($name),*];
        /// Each row's kind.
        pub(crate) const KINDS: [Kind; ROWS] = [$(Kind::$kind),*];
    };
}

rows! {
    // The title's command lists (`crate::list`, slot order of METHODS, MORE_METHODS, NEWER_METHODS).
    ListQueryInterface => Title "list.QueryInterface",
    ListRelease => Title "list.Release",
    ListGetType => Title "list.GetType",
    ListClose => Title "list.Close",
    ListReset => Title "list.Reset",
    ListDrawInstanced => Title "list.DrawInstanced",
    ListDrawIndexedInstanced => Title "list.DrawIndexedInstanced",
    ListDispatch => Title "list.Dispatch",
    ListCopyBufferRegion => Title "list.CopyBufferRegion",
    ListCopyTextureRegion => Title "list.CopyTextureRegion",
    ListCopyResource => Title "list.CopyResource",
    ListResolveSubresource => Title "list.ResolveSubresource",
    ListIASetPrimitiveTopology => Title "list.IASetPrimitiveTopology",
    ListRSSetViewports => Title "list.RSSetViewports",
    ListRSSetScissorRects => Title "list.RSSetScissorRects",
    ListOMSetBlendFactor => Title "list.OMSetBlendFactor",
    ListOMSetStencilRef => Title "list.OMSetStencilRef",
    ListSetPipelineState => Title "list.SetPipelineState",
    ListResourceBarrier => Title "list.ResourceBarrier",
    ListSetDescriptorHeaps => Title "list.SetDescriptorHeaps",
    ListSetComputeRootSignature => Title "list.SetComputeRootSignature",
    ListSetGraphicsRootSignature => Title "list.SetGraphicsRootSignature",
    ListSetComputeRootDescriptorTable => Title "list.SetComputeRootDescriptorTable",
    ListSetGraphicsRootDescriptorTable => Title "list.SetGraphicsRootDescriptorTable",
    ListSetComputeRoot32BitConstant => Title "list.SetComputeRoot32BitConstant",
    ListSetGraphicsRoot32BitConstant => Title "list.SetGraphicsRoot32BitConstant",
    ListSetComputeRoot32BitConstants => Title "list.SetComputeRoot32BitConstants",
    ListSetGraphicsRoot32BitConstants => Title "list.SetGraphicsRoot32BitConstants",
    ListSetComputeRootConstantBufferView => Title "list.SetComputeRootConstantBufferView",
    ListSetGraphicsRootConstantBufferView => Title "list.SetGraphicsRootConstantBufferView",
    ListSetComputeRootShaderResourceView => Title "list.SetComputeRootShaderResourceView",
    ListSetGraphicsRootShaderResourceView => Title "list.SetGraphicsRootShaderResourceView",
    ListSetComputeRootUnorderedAccessView => Title "list.SetComputeRootUnorderedAccessView",
    ListSetGraphicsRootUnorderedAccessView => Title "list.SetGraphicsRootUnorderedAccessView",
    ListIASetIndexBuffer => Title "list.IASetIndexBuffer",
    ListIASetVertexBuffers => Title "list.IASetVertexBuffers",
    ListOMSetRenderTargets => Title "list.OMSetRenderTargets",
    ListClearDepthStencilView => Title "list.ClearDepthStencilView",
    ListClearRenderTargetView => Title "list.ClearRenderTargetView",
    ListSetMarker => Title "list.SetMarker",
    ListBeginEvent => Title "list.BeginEvent",
    ListEndEvent => Title "list.EndEvent",
    ListExecuteIndirect => Title "list.ExecuteIndirect",
    ListCopyMemoryX => Title "list.CopyMemoryX",
    ListOMSetDepthBounds => Title "list.OMSetDepthBounds",
    ListWriteValue32X => Title "list.WriteValue32X",
    ListWriteValue64X => Title "list.WriteValue64X",
    ListWaitValue32X => Title "list.WaitValue32X",
    ListWaitValue64X => Title "list.WaitValue64X",
    ListSetPixelShaderDepthOrderX => Title "list.SetPixelShaderDepthOrderX",
    ListCopyTextureRegionX => Title "list.CopyTextureRegionX",
    ListCopyResourceX => Title "list.CopyResourceX",
    ListRSSetShadingRate => Title "list.RSSetShadingRate",
    ListDispatchMesh => Title "list.DispatchMesh",
    ListBeginQuery => Title "list.BeginQuery",
    ListEndQuery => Title "list.EndQuery",
    ListResolveQueryData => Title "list.ResolveQueryData",
    ListDispatchX => Title "list.DispatchX",
    ListDispatchMeshX => Title "list.DispatchMeshX",
    ListDriverHintX => Title "list.DriverHintX",
    ListPipelineSyncCacheX => Title "list.PipelineSyncCacheX",
    ListPipelineSyncWaitX => Title "list.PipelineSyncWaitX",
    ListResetX => Title "list.ResetX",
    ListInsertGpuMarkerX => Title "list.InsertGpuMarkerX",
    ListInsertTimingMarkerX => Title "list.InsertTimingMarkerX",
    ListSetQuadSampleMaskX => Title "list.SetQuadSampleMaskX",
    ListBarrierGroupsX => Title "list.BarrierGroupsX",
    ListAllocateUploadX => Title "list.AllocateUploadX",
    AllocatorReset => Title "allocator.Reset",
    // The title's fences, CPU side (`crate::fence`).
    FenceGetCompletedValue => Title "fence.GetCompletedValue",
    FenceSetEventOnCompletion => Title "fence.SetEventOnCompletion",
    FenceSignal => Title "fence.Signal",
    // The title's queue calls, outside larp's stages (`crate::submitzones` places).
    QueueExecuteCommandLists => Queue "queue.ExecuteCommandLists",
    QueueSignal => Queue "queue.Signal",
    QueueWait => Queue "queue.Wait",
    QueuePresentX => Queue "queue.PresentX",
    // larp's stages of `Host::submit`, in order.
    SubmitLock => Stage "larp submit: the submission lock",
    SubmitPlan => Stage "larp submit: plan_card_order",
    SubmitBlocked => Stage "larp submit: late_blocked",
    SubmitSweep => Stage "larp submit: sweep",
    SubmitBegin => Stage "larp submit: make_waiting",
    SubmitAskOnce => Stage "larp submit: write-watch asking",
    SubmitSteps => Stage "larp submit: steps (copies, refreshes, fills)",
    SubmitPreludes => Stage "larp submit: preludes",
    SubmitFlush => Stage "larp submit: flushes",
    SubmitSnapshots => Stage "larp submit: snapshots",
    SubmitPiecesSend => Stage "larp submit: pieces_send",
    SubmitTextureSend => Stage "larp submit: texture_send",
    SubmitSmallSend => Stage "larp submit: small_send",
    SubmitCardBefore => Stage "larp submit: card_before",
    SubmitExecute => Stage "larp submit: execute and signal",
    SubmitAfter => Stage "larp submit: after the send",
    SubmitSync => Stage "larp submit: waited-for submission",
    // larp's places outside `Host::submit`.
    LateJoin => Stage "larp execute_late: join the line",
    LateMost => Stage "larp execute_late: wait under 256 lists",
    Land => Stage "larp land: lists reset",
    ReleaseHeld => Stage "larp release_held",
    HeapPass => Stage "larp heap buffer views pass (once a frame)",
    FrameWait => Stage "larp frame event wait",
    // Waits and host calls inside the above.
    WaitLandings => Wait "larp wait: landings or the card",
    WaitLock => Wait "larp wait: the submission lock",
    HostCall => Wait "larp host D3D12 call",
    // The calibration's own.
    CalibrationTitle => Hidden "calibration: title guard",
    CalibrationZone => Hidden "calibration: zone",
}

macro_rules! stages {
    ($($id:ident => $name:literal,)*) => {
        /// A stage of larp's work inside a sampled draw, dispatch or indirect
        /// execution ([`stage`]): the time from its mark to the next mark,
        /// or to the call's end, is its.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        #[allow(dead_code)] // some stages exist only on some paths
        pub(crate) enum Stage { $($id,)* }
        /// How many stages.
        pub(crate) const STAGES: usize = [$(stringify!($id)),*].len();
        /// Each stage's name, as logged: stable keys.
        pub(crate) const STAGE_NAMES: [&str; STAGES] = [$($name),*];
    };
}

stages! {
    Entry => "draw stage: entry (list lock, pipeline look-up, checks)",
    BindSetup => "draw stage: bind setup (memo scope, pass state, zones)",
    Pipeline => "draw stage: heaps, root signature, pipeline",
    TablesSetup => "draw stage: tables setup (live, seen, counts)",
    TablesBuild => "draw stage: tables built (entries taken)",
    TablesStand => "draw stage: tables standing (owed reads)",
    TablesOwn => "draw stage: tables own lists (twins, byte views)",
    TablesPlace => "draw stage: tables placed (scratch chunk, copies)",
    Samplers => "draw stage: sampler tables",
    Memory => "draw stage: title memory by address (directory)",
    UserData => "draw stage: user data (root constants)",
    RootCbv => "draw stage: root CBVs",
    RootSrv => "draw stage: root SRVs",
    LayerViews => "draw stage: layer views (strides, shifts, structures, lists)",
    RootUav => "draw stage: root UAVs",
    Inputs => "draw stage: vertex and index buffers",
    Targets => "draw stage: targets noted (barrier uses)",
    IndirectArgs => "draw stage: indirect arguments (find, refresh, signature)",
    HostCall => "draw stage: host D3D12 call",
    After => "draw stage: after (queries, hud, counters)",
    TablesNative => "draw stage: tables native (built from the fill's gather, LARP_NATIVE_TABLES)",
}

const _: () = assert!(STAGES <= 32, "a call's stages seen are a 32-bit mask");

/// The title rows whose sampled calls are timed by stage.
pub(crate) const PARENTS: [Row; 7] = [
    Row::ListDrawInstanced,
    Row::ListDrawIndexedInstanced,
    Row::ListDispatch,
    Row::ListDispatchMesh,
    Row::ListExecuteIndirect,
    Row::ListDispatchX,
    Row::ListDispatchMeshX,
];
const PARENT_COUNT: usize = PARENTS.len();
const NO_PARENT: u8 = u8::MAX;

/// The place of `row` in [`PARENTS`], or [`NO_PARENT`].
fn parent_of(row: u16) -> u8 {
    PARENTS
        .iter()
        .position(|&r| r as u16 == row)
        .map_or(NO_PARENT, |p| p as u8)
}

macro_rules! events {
    ($($id:ident => $name:literal,)*) => {
        /// A pre-draw count ([`event`]): counted at every call.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        #[allow(dead_code)]
        pub(crate) enum Event { $($id,)* }
        pub(crate) const EVENTS: usize = [$(stringify!($id)),*].len();
        pub(crate) const EVENT_NAMES: [&str; EVENTS] = [$($name),*];
    };
}

events! {
    Binds => "binds",
    BindsClean => "binds with no title set call since the state's last bind",
    MemoFinds => "memo finds",
    MemoHits => "memo hits",
    MemoFed => "memo fed-heap answers",
    MemoClears => "memo emptied (a change told or a new frame)",
    TablesBound => "view tables bound through lists",
    TablesBuilt => "tables built",
    TablesBuiltPersistent => "persistent tables built",
    TablesCarried => "tables built from the fill before at their slot",
    TableCacheHits => "tables built from a kept list of the same content (LARP_PD_TABLE_CACHE)",
    TableEntriesInBuilt => "entries of transient tables built",
    TableRepeatList => "transient fills repeating one built earlier in the same host list",
    TableRepeatFrame => "transient fills repeating one of another list of the frame",
    TableRepeatPrevFrame => "transient fills repeating one of the frame before",
    EntriesBuilt => "entries built",
    EntryFast => "entries found named and ready in the list",
    EntryTaken => "entries of staged views taken",
    EntryOwnSlot => "entries made at a single slot of the list's own",
    EntryConstant => "entries of constant views",
    EntryBytes => "entries naming bytes by their place",
    EntryNull => "entries past the heap's end",
    PipelineNotesSkipped => "pipeline notes skipped (LARP_PD_STATE_DIRTY)",
    TablesStood => "tables standing",
    TablesRetaken => "tables taken again (a staged slot moved)",
    EntriesOwed => "owed entries read",
    RefreshAsks => "refresh asks",
    RefreshNew => "refresh asks new to the list",
    RootArgs => "root arguments sent",
    RootArgsSame => "root arguments the list had",
    Constants => "root constant blocks sent",
    ConstantsSame => "root constant blocks the list had",
    RootViewsStood => "root views standing (LARP_PD_ROOT_VIEWS)",
    IndirectBorrowed => "indirect executions without reference counts (LARP_PD_INDIRECT_BORROW)",
    IndirectCounted => "indirect executions with a count buffer",
    HeapPasses => "heap buffer views passes",
    NativeTables => "tables built from the fill's gather (LARP_NATIVE_TABLES)",
    NativeEntries => "entries of tables built from the fill's gather",
    NativeHandedBack => "gathers handed back to the translation (another fill's, another table's)",
    NativeChecked => "gathered tables checked against title memory",
    NativeEntriesChecked => "gathered entries checked",
    NativeDiffering => "gathered entries differing from title memory (must be 0)",
}

const UNREAD: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(UNREAD);
/// The calibrated empty timer pair, ns.
static EMPTY_PAIR_NS: AtomicU64 = AtomicU64::new(0);
/// The guard's own cost a title call (sampled ones included), in ns times 100.
static GUARD_CENTI_NS: AtomicU64 = AtomicU64::new(0);
/// A place's own cost (enter and leave), in ns times 100.
static ZONE_CENTI_NS: AtomicU64 = AtomicU64::new(0);

/// Whether `LARP_CMD_RANK=1`; the first call reads it (and calibrates).
#[inline(always)]
pub(crate) fn on() -> bool {
    match STATE.load(Relaxed) {
        ON => true,
        OFF => false,
        _ => init(),
    }
}

fn switch_is_on(value: Option<&OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim) == Some("1")
}

#[cold]
#[inline(never)]
fn init() -> bool {
    let wanted = switch_is_on(std::env::var_os(SWITCH).as_deref());
    if !wanted {
        if STATE
            .compare_exchange(UNREAD, OFF, Relaxed, Relaxed)
            .is_ok()
        {
            tracing::info!("command ranking: off ({SWITCH} is not 1; nothing counted or timed)");
        }
        return STATE.load(Relaxed) == ON;
    }
    let empty = calibrate_empty_pair(EMPTY_PAIRS);
    EMPTY_PAIR_NS.store(empty, Relaxed);
    let _ = base();
    if STATE
        .compare_exchange(UNREAD, ON, Relaxed, Relaxed)
        .is_err()
    {
        return STATE.load(Relaxed) == ON;
    }
    let (guard, zone) = calibrate_own_cost();
    GUARD_CENTI_NS.store((guard * 100.0) as u64, Relaxed);
    ZONE_CENTI_NS.store((zone * 100.0) as u64, Relaxed);
    tracing::info!(
        stride = STRIDE,
        empty_pair_ns = empty,
        gpu_diagnostics = cfg!(feature = "diagnostics"),
        "command ranking: on ({SWITCH}=1): title list, allocator and fence methods counted at every call and timed 1 in \
         {STRIDE} per thread and method, the title's queue calls and larp's stages timed at every call; net of an empty \
         timer pair of {empty} ns (median of {EMPTY_PAIRS}); the ranking's own cost: {guard:.1} ns a title call, \
         {zone:.1} ns a stage or place; a block every ~{WINDOW_SECS:.0} s"
    );
    true
}

/// The median of `pairs` empty timer pairs (an `Instant` read and its
/// `elapsed`, the pair each sample takes), in ns: what each sample is net of.
fn calibrate_empty_pair(pairs: usize) -> u64 {
    let mut ns: Vec<u64> = (0..pairs.max(1))
        .map(|_| {
            let started = std::hint::black_box(Instant::now());
            started.elapsed().as_nanos() as u64
        })
        .collect();
    ns.sort_unstable();
    ns[ns.len() / 2]
}

/// The ranking's own cost: ns a title call (the guard with an empty body,
/// its 1-in-[`STRIDE`] timed calls and flushes included) and ns a place
/// entered and left. On the calibration's hidden rows.
fn calibrate_own_cost() -> (f64, f64) {
    let started = Instant::now();
    for _ in 0..GUARD_CALIBRATION_CALLS {
        drop(std::hint::black_box(call(Row::CalibrationTitle)));
    }
    let guard = started.elapsed().as_nanos() as f64 / f64::from(GUARD_CALIBRATION_CALLS);
    let places = GUARD_CALIBRATION_CALLS / 16;
    let started = Instant::now();
    for _ in 0..places {
        drop(std::hint::black_box(enter(Row::CalibrationZone)));
    }
    let zone = started.elapsed().as_nanos() as f64 / f64::from(places);
    (guard, zone)
}

/// The clock places are timed on: ns since the switch was read.
fn base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

fn now_ns() -> u64 {
    base().elapsed().as_nanos() as u64
}

// ---------------------------------------------------------------- pure parts

/// Whether the `seq`-th call (from 1) of a method on a thread is timed: the
/// first, then 1 in `stride` (so a method called less than `stride` times
/// still has a sample).
pub(crate) fn is_sampled(seq: u32, stride: u32) -> bool {
    stride <= 1 || seq % stride == 1
}

/// A sample's time net of what ran inside it in larp's places (`nested`,
/// timed there) and of the empty timer pair.
pub(crate) fn net_ns(raw: u64, nested: u64, empty_pair: u64) -> u64 {
    raw.saturating_sub(nested).saturating_sub(empty_pair)
}

/// All calls' time from the sampled ones: the samples' mean times the calls.
pub(crate) fn scale(sampled_ns: u64, sampled: u64, calls: u64) -> f64 {
    if sampled == 0 {
        return 0.0;
    }
    sampled_ns as f64 * calls as f64 / sampled as f64
}

/// A window: its seconds and frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    pub secs: f64,
    pub frames: u64,
}

impl Window {
    fn frames_f(&self) -> f64 {
        self.frames.max(1) as f64
    }
    /// ms a frame of wall time.
    pub fn frame_ms(&self) -> f64 {
        self.secs * 1e3 / self.frames_f()
    }
    pub fn fps(&self) -> f64 {
        if self.secs > 0.0 {
            self.frames as f64 / self.secs
        } else {
            0.0
        }
    }
    /// `total` a frame.
    pub fn per_frame(&self, total: f64) -> f64 {
        total / self.frames_f()
    }
    /// `ns` (a window's total) as ms a frame.
    pub fn ms_per_frame(&self, ns: f64) -> f64 {
        self.per_frame(ns) / 1e6
    }
}

/// A row of a window, its time scaled to all calls.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ranked {
    pub name: &'static str,
    pub kind: Kind,
    pub calls: u64,
    pub ns: f64,
}

/// Sorted by time, the costliest first (then by calls, then by name, so the
/// order is stable).
pub(crate) fn rank(rows: &mut [Ranked]) {
    rows.sort_by(|a, b| {
        b.ns.total_cmp(&a.ns)
            .then(b.calls.cmp(&a.calls))
            .then(a.name.cmp(b.name))
    });
}

/// One ranked row's line.
pub(crate) fn row_line(rank: usize, row: &Ranked, w: Window) -> String {
    let ms = w.ms_per_frame(row.ns);
    let us_call = if row.calls > 0 {
        row.ns / 1e3 / row.calls as f64
    } else {
        0.0
    };
    let pct = if w.frame_ms() > 0.0 {
        ms * 100.0 / w.frame_ms()
    } else {
        0.0
    };
    format!(
        "command ranking {rank:>2}. {:<48} {:>9.1} calls/frame {:>8.3} ms/frame {:>10.2} µs/call {:>5.1}% of the frame",
        row.name,
        w.per_frame(row.calls as f64),
        ms,
        us_call,
        pct,
    )
}

/// A thread's figures in a window.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct ThreadRow {
    /// OS thread id; 0 for the threads past [`MAX_THREADS`].
    pub tid: u32,
    pub calls: u64,
    pub lists: u64,
    /// Title methods' time (sampled, times [`STRIDE`]), ns.
    pub title_ns: f64,
    /// Queue calls', stages', waits' time, ns.
    pub larp_ns: f64,
    pub presents: bool,
}

/// The lists, submissions and threads line.
pub(crate) fn threads_line(
    w: Window,
    threads: &[ThreadRow],
    closes: u64,
    title_submits: u64,
    title_lists: u64,
    host_submits: u64,
) -> String {
    let mut threads: Vec<&ThreadRow> = threads
        .iter()
        .filter(|t| t.calls > 0 || t.larp_ns > 0.0)
        .collect();
    threads.sort_by(|a, b| {
        (b.title_ns + b.larp_ns)
            .total_cmp(&(a.title_ns + a.larp_ns))
            .then(a.tid.cmp(&b.tid))
    });
    let recording = threads.iter().filter(|t| t.lists > 0).count();
    let each = if title_submits > 0 {
        title_lists as f64 / title_submits as f64
    } else {
        0.0
    };
    let named: Vec<String> = threads
        .iter()
        .take(12)
        .map(|t| {
            let who = if t.tid == 0 {
                "others".to_owned()
            } else {
                format!("tid {}", t.tid)
            };
            format!(
                "{who}{}: {:.1} lists/f, {:.0} calls/f, {:.2} ms/f (title calls {:.2}, larp {:.2})",
                if t.presents { " (presents)" } else { "" },
                w.per_frame(t.lists as f64),
                w.per_frame(t.calls as f64),
                w.ms_per_frame(t.title_ns + t.larp_ns),
                w.ms_per_frame(t.title_ns),
                w.ms_per_frame(t.larp_ns),
            )
        })
        .collect();
    format!(
        "command ranking threads: {} threads with calls, {recording} recording lists; lists closed {:.1}/frame; title \
         submissions (queue.ExecuteCommandLists) {:.2}/frame with {each:.1} lists each ({:.1} lists/frame); larp host \
         submissions (Host::submit) {:.2}/frame; per thread: [{}]",
        threads.len(),
        w.per_frame(closes as f64),
        w.per_frame(title_submits as f64),
        w.per_frame(title_lists as f64),
        w.per_frame(host_submits as f64),
        named.join("; "),
    )
}

/// The block's lines: the head, the top rows, the sum, the threads, every
/// row's calls.
pub(crate) fn block(
    w: Window,
    mut rows: Vec<Ranked>,
    empty_pair: u64,
    own_ns: f64,
    present_thread_ns: Option<f64>,
    threads: String,
) -> Vec<String> {
    rows.retain(|r| r.kind != Kind::Hidden);
    rank(&mut rows);
    let frame_ms = w.frame_ms();
    let own_ms = w.ms_per_frame(own_ns);
    let mut lines = vec![format!(
        "command ranking ({SWITCH}=1, last ~5 s, per frame): {:.1} s, {} frames, {:.1} fps, {frame_ms:.2} ms/frame; title \
         methods timed 1 in {STRIDE} per thread and method and scaled to all calls, queue calls and larp stages every \
         call; net of an empty timer pair of {empty_pair} ns; the ranking's own cost ~{own_ms:.3} ms/frame ({:.2}%)",
        w.secs,
        w.frames,
        w.fps(),
        if frame_ms > 0.0 {
            own_ms * 100.0 / frame_ms
        } else {
            0.0
        },
    )];
    for (i, row) in rows.iter().filter(|r| r.ns > 0.0).take(TOP).enumerate() {
        lines.push(row_line(i + 1, row, w));
    }
    let sum = |kind: Kind| {
        w.ms_per_frame(
            rows.iter()
                .filter(|r| r.kind == kind)
                .map(|r| r.ns)
                .sum::<f64>(),
        )
    };
    let (title, queue, stages, waits) = (
        sum(Kind::Title),
        sum(Kind::Queue),
        sum(Kind::Stage),
        sum(Kind::Wait),
    );
    let all = title + queue + stages + waits;
    let present = present_thread_ns.map_or_else(
        || "the presenting thread: not seen".to_owned(),
        |ns| {
            let ms = w.ms_per_frame(ns);
            format!(
                "the presenting thread alone: {ms:.2} ms/frame measured, {:.2} ms/frame not covered there",
                (frame_ms - ms).max(0.0)
            )
        },
    );
    lines.push(format!(
        "command ranking sum: measured {all:.2} ms/frame over all threads (title list, allocator and fence methods \
         {title:.2}, title queue calls {queue:.2}, larp stages {stages:.2}, larp waits and host calls {waits:.2}) vs \
         {frame_ms:.2} ms/frame of wall time ({:.1}%; threads run side by side, so the sum may pass 100%); {present}",
        if frame_ms > 0.0 { all * 100.0 / frame_ms } else { 0.0 },
    ));
    lines.push(threads);
    let mut by_calls: Vec<&Ranked> = rows.iter().filter(|r| r.calls > 0).collect();
    by_calls.sort_by(|a, b| b.calls.cmp(&a.calls).then(a.name.cmp(b.name)));
    lines.push(format!(
        "command ranking calls/frame (every row with calls): {}",
        by_calls
            .iter()
            .map(|r| format!("{} {:.1}", r.name, w.per_frame(r.calls as f64)))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    lines
}

/// A parent row's stages in a window: its calls, sampled calls and time
/// (scaled to all calls), and per stage the sampled calls' net time and how
/// many of them entered it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParentStages {
    pub name: &'static str,
    pub calls: u64,
    pub sampled: u64,
    pub title_ns: f64,
    pub ns: [u64; STAGES],
    pub hits: [u64; STAGES],
}

impl ParentStages {
    /// Stage `s`'s time over all calls (scaled as the parent's), ns.
    fn scaled(&self, s: usize) -> f64 {
        scale(self.ns[s], self.sampled, self.calls)
    }
}

/// The draw stages' lines: one per parent row with samples (its stages by
/// cost, µs a call and the share of its calls that entered each), then one
/// per stage summed over the parents, by ms a frame.
pub(crate) fn stage_lines(w: Window, parents: &[ParentStages]) -> Vec<String> {
    let mut lines = Vec::new();
    let pct = |part: u64, of: u64| if of > 0 { part as f64 * 100.0 / of as f64 } else { 0.0 };
    for p in parents.iter().filter(|p| p.sampled > 0) {
        let per_call = |ns: f64| ns / 1e3 / p.calls.max(1) as f64;
        let mut order: Vec<usize> = (0..STAGES).filter(|&s| p.ns[s] > 0).collect();
        order.sort_by(|&a, &b| p.ns[b].cmp(&p.ns[a]).then(a.cmp(&b)));
        let staged: f64 = (0..STAGES).map(|s| p.scaled(s)).sum();
        let parts: Vec<String> = order
            .iter()
            .map(|&s| {
                format!(
                    "{} {:.2} µs ({:.0}%)",
                    STAGE_NAMES[s].trim_start_matches("draw stage: "),
                    per_call(p.scaled(s)),
                    pct(p.hits[s], p.sampled)
                )
            })
            .collect();
        lines.push(format!(
            "command ranking draw stages of {}: {:.1} calls/frame, {:.2} µs/call measured ({} sampled); stages \
             {:.2} µs/call, outside them {:.2}: {}",
            p.name,
            w.per_frame(p.calls as f64),
            per_call(p.title_ns),
            p.sampled,
            per_call(staged),
            per_call(p.title_ns - staged),
            parts.join(", ")
        ));
    }
    let calls: u64 = parents.iter().filter(|p| p.sampled > 0).map(|p| p.calls).sum();
    let mut sums: Vec<(usize, f64, f64)> = (0..STAGES)
        .map(|s| {
            let ns: f64 = parents.iter().map(|p| p.scaled(s)).sum();
            // The calls that entered it, scaled as its time.
            let entered: f64 = parents
                .iter()
                .map(|p| scale(p.hits[s], p.sampled, p.calls))
                .sum();
            (s, ns, entered)
        })
        .filter(|&(_, ns, _)| ns > 0.0)
        .collect();
    sums.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for (s, ns, entered) in sums {
        lines.push(format!(
            "command ranking {:<64} {:>8.3} ms/frame {:>7.2} µs per draw/dispatch call, entered by {:.0}% of them",
            STAGE_NAMES[s],
            w.ms_per_frame(ns),
            ns / 1e3 / calls.max(1) as f64,
            if calls > 0 { entered * 100.0 / calls as f64 } else { 0.0 },
        ));
    }
    lines
}

/// The pre-draw counts' line, a frame each, with the shares that say how
/// often the path found what it needed kept.
pub(crate) fn events_line(w: Window, counts: &[u64; EVENTS]) -> String {
    let c = |e: Event| counts[e as usize];
    let pct = |part: u64, of: u64| if of > 0 { part as f64 * 100.0 / of as f64 } else { 0.0 };
    // Transient fills built (persistent tables have no fill).
    let fills = c(Event::TablesBuilt).saturating_sub(c(Event::TablesBuiltPersistent));
    let all: Vec<String> = (0..EVENTS)
        .map(|e| format!("{} {:.1}", EVENT_NAMES[e], w.per_frame(counts[e] as f64)))
        .collect();
    format!(
        "command ranking pre-draw counts/frame: {}; shares: clean binds {:.1}%, memo hits {:.1}% (+fed {:.1}%), tables \
         standing {:.1}% of bound, built from the fill before {:.1}% of built, from a kept list {:.1}% of built, \
         entries a built transient table {:.1}, transient fills repeating one of the same list {:.1}% / another list \
         of the frame {:.1}% / the frame before {:.1}%, refresh asks new {:.1}%, root arguments the list had {:.1}%, \
         constant blocks the list had {:.1}%",
        all.join(", "),
        pct(c(Event::BindsClean), c(Event::Binds)),
        pct(c(Event::MemoHits), c(Event::MemoFinds)),
        pct(c(Event::MemoFed), c(Event::MemoFinds)),
        pct(c(Event::TablesStood), c(Event::TablesBound)),
        pct(c(Event::TablesCarried), c(Event::TablesBuilt)),
        pct(c(Event::TableCacheHits), c(Event::TablesBuilt)),
        if fills > 0 { c(Event::TableEntriesInBuilt) as f64 / fills as f64 } else { 0.0 },
        pct(c(Event::TableRepeatList), fills),
        pct(c(Event::TableRepeatFrame), fills),
        pct(c(Event::TableRepeatPrevFrame), fills),
        pct(c(Event::RefreshNew), c(Event::RefreshAsks)),
        pct(c(Event::RootArgsSame), c(Event::RootArgs) + c(Event::RootArgsSame)),
        pct(c(Event::ConstantsSame), c(Event::Constants) + c(Event::ConstantsSame)),
    )
}

/// Exclusive timing of nested places on one thread: the running segment's
/// row and start, and the rows to go back to as places end. `sink` gets
/// `(row, ns, counted)`: a segment's time, or a call (`counted`, 0 ns).
#[derive(Clone, Copy)]
struct Zones {
    current: u16,
    started: u64,
    outer: [u16; MAX_DEPTH],
    depth: u8,
    /// Places entered past [`MAX_DEPTH`], not timed.
    overflow: u32,
    /// The thread's time in places so far, ns: what a timed title method
    /// takes off its own.
    spent: u64,
}

const NONE: u16 = u16::MAX;

impl Zones {
    const fn new() -> Self {
        Zones {
            current: NONE,
            started: 0,
            outer: [NONE; MAX_DEPTH],
            depth: 0,
            overflow: 0,
            spent: 0,
        }
    }

    fn close(&mut self, now: u64, sink: &mut dyn FnMut(u16, u64, bool)) {
        if self.current != NONE {
            let ns = now.saturating_sub(self.started);
            self.spent = self.spent.wrapping_add(ns);
            sink(self.current, ns, false);
            self.current = NONE;
        }
    }

    fn start(&mut self, row: u16, now: u64, sink: &mut dyn FnMut(u16, u64, bool)) {
        self.current = row;
        self.started = now;
        sink(row, 0, true);
    }

    /// A place entered: what ran stops, the place runs until [`Zones::leave`].
    fn enter(&mut self, row: u16, now: u64, sink: &mut dyn FnMut(u16, u64, bool)) {
        if self.overflow > 0 || self.depth as usize >= MAX_DEPTH {
            self.overflow += 1;
            return;
        }
        let was = self.current;
        self.close(now, sink);
        self.outer[self.depth as usize] = was;
        self.depth += 1;
        self.start(row, now, sink);
    }

    /// The next stage of the place open now.
    fn to(&mut self, row: u16, now: u64, sink: &mut dyn FnMut(u16, u64, bool)) {
        if self.depth == 0 || self.overflow > 0 {
            return;
        }
        self.close(now, sink);
        self.start(row, now, sink);
    }

    /// The place open now ends; what it interrupted goes on.
    fn leave(&mut self, now: u64, sink: &mut dyn FnMut(u16, u64, bool)) {
        if self.overflow > 0 {
            self.overflow -= 1;
            return;
        }
        if self.depth == 0 {
            return;
        }
        self.close(now, sink);
        self.depth -= 1;
        let resume = self.outer[self.depth as usize];
        if resume != NONE {
            self.current = resume;
            self.started = now;
        }
    }
}

// ------------------------------------------------------------ the counting

/// A thread's counts since its last flush.
struct Local {
    /// Calls of each row on this thread, never reset: the sampling sequence.
    seq: [u32; ROWS],
    /// `seq` at the last flush.
    flushed: [u32; ROWS],
    sampled: [u32; ROWS],
    ns: [u64; ROWS],
    pending: u32,
    slot: u8,
    zones: Zones,
    /// The stage clock of the sampled parent call running ([`stage`]): its
    /// place in [`PARENTS`] ([`NO_PARENT`]: none), its row, the stage
    /// running, since when, the thread's time in places then, the marks
    /// taken and the stages entered (bits).
    stage_parent: u8,
    stage_row: u16,
    stage_cur: u8,
    stage_at: Option<Instant>,
    stage_spent: u64,
    stage_marks: u32,
    stage_seen: u32,
    stage_ns: [[u64; STAGES]; PARENT_COUNT],
    stage_hits: [[u64; STAGES]; PARENT_COUNT],
    events: [u64; EVENTS],
}

const NO_SLOT: u8 = u8::MAX;

impl Local {
    const fn new() -> Self {
        Local {
            seq: [0; ROWS],
            flushed: [0; ROWS],
            sampled: [0; ROWS],
            ns: [0; ROWS],
            pending: 0,
            slot: NO_SLOT,
            zones: Zones::new(),
            stage_parent: NO_PARENT,
            stage_row: 0,
            stage_cur: 0,
            stage_at: None,
            stage_spent: 0,
            stage_marks: 0,
            stage_seen: 0,
            stage_ns: [[0; STAGES]; PARENT_COUNT],
            stage_hits: [[0; STAGES]; PARENT_COUNT],
            events: [0; EVENTS],
        }
    }

    /// The running stage's segment up to `now` given to it.
    fn close_stage(&mut self, now: Instant) {
        let Some(at) = self.stage_at else { return };
        let raw = now.saturating_duration_since(at).as_nanos() as u64;
        let nested = self.zones.spent.wrapping_sub(self.stage_spent);
        let net = net_ns(raw, nested, EMPTY_PAIR_NS.load(Relaxed) / 2);
        let (p, s) = (usize::from(self.stage_parent), usize::from(self.stage_cur));
        self.stage_ns[p][s] = self.stage_ns[p][s].saturating_add(net);
        self.stage_at = Some(now);
        self.stage_spent = self.zones.spent;
    }

    fn slot(&mut self) -> usize {
        if self.slot == NO_SLOT {
            let s = THREAD_COUNT.fetch_add(1, Relaxed).min(MAX_THREADS - 1);
            if s < MAX_THREADS - 1 {
                // SAFETY: a plain query.
                THREAD_TID[s].store(
                    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
                    Relaxed,
                );
            }
            self.slot = s as u8;
        }
        usize::from(self.slot)
    }

    /// This thread's title counts into the shared totals.
    fn flush(&mut self) {
        let slot = self.slot();
        let (mut calls_sum, mut title_ns) = (0u64, 0u64);
        for i in 0..ROWS {
            let calls = self.seq[i].wrapping_sub(self.flushed[i]);
            if calls == 0 && self.sampled[i] == 0 {
                continue;
            }
            self.flushed[i] = self.seq[i];
            let (sampled, ns) = (
                std::mem::take(&mut self.sampled[i]),
                std::mem::take(&mut self.ns[i]),
            );
            if KINDS[i] == Kind::Hidden {
                continue;
            }
            CALLS[i].fetch_add(u64::from(calls), Relaxed);
            SAMPLED[i].fetch_add(u64::from(sampled), Relaxed);
            NS[i].fetch_add(ns, Relaxed);
            calls_sum += u64::from(calls);
            title_ns += ns.saturating_mul(u64::from(STRIDE));
            if i == Row::ListClose as usize {
                THREAD_LISTS[slot].fetch_add(u64::from(calls), Relaxed);
            }
        }
        self.pending = 0;
        THREAD_CALLS[slot].fetch_add(calls_sum, Relaxed);
        THREAD_TITLE_NS[slot].fetch_add(title_ns, Relaxed);
        for p in 0..PARENT_COUNT {
            for s in 0..STAGES {
                let ns = std::mem::take(&mut self.stage_ns[p][s]);
                if ns > 0 {
                    STAGE_NS[p][s].fetch_add(ns, Relaxed);
                }
                let hits = std::mem::take(&mut self.stage_hits[p][s]);
                if hits > 0 {
                    STAGE_HITS[p][s].fetch_add(hits, Relaxed);
                }
            }
        }
        for (total, mine) in EVENT_COUNTS.iter().zip(self.events.iter_mut()) {
            let n = std::mem::take(mine);
            if n > 0 {
                total.fetch_add(n, Relaxed);
            }
        }
    }
}

thread_local! {
    /// No `Drop`, so a const thread-local with no registration: each access
    /// is the thread's TLS slot.
    static LOCAL: UnsafeCell<Local> = const { UnsafeCell::new(Local::new()) };
}

/// `f` on this thread's counts. The one way in: nothing `f` is given here
/// (the counts, [`Local::flush`], [`record`]) comes back to [`LOCAL`], so
/// the `&mut` is the only one alive.
#[inline(always)]
fn with_local<R>(f: impl FnOnce(&mut Local) -> R) -> R {
    // SAFETY: one thread's own cell, no re-entry (above).
    LOCAL.with(|l| f(unsafe { &mut *l.get() }))
}

static CALLS: [AtomicU64; ROWS] = [const { AtomicU64::new(0) }; ROWS];
static SAMPLED: [AtomicU64; ROWS] = [const { AtomicU64::new(0) }; ROWS];
static NS: [AtomicU64; ROWS] = [const { AtomicU64::new(0) }; ROWS];
static THREAD_COUNT: AtomicUsize = AtomicUsize::new(0);
static THREAD_TID: [AtomicU32; MAX_THREADS] = [const { AtomicU32::new(0) }; MAX_THREADS];
static THREAD_CALLS: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];
static THREAD_LISTS: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];
static THREAD_TITLE_NS: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];
static THREAD_LARP_NS: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];
/// The title's lists submitted (`queue.ExecuteCommandLists`' counts).
static TITLE_LISTS: AtomicU64 = AtomicU64::new(0);
/// Per parent row and stage: the sampled calls' net ns, and the sampled
/// calls that entered the stage.
static STAGE_NS: [[AtomicU64; STAGES]; PARENT_COUNT] =
    [const { [const { AtomicU64::new(0) }; STAGES] }; PARENT_COUNT];
static STAGE_HITS: [[AtomicU64; STAGES]; PARENT_COUNT] =
    [const { [const { AtomicU64::new(0) }; STAGES] }; PARENT_COUNT];
static EVENT_COUNTS: [AtomicU64; EVENTS] = [const { AtomicU64::new(0) }; EVENTS];

/// A title method's guard: times its call when it is sampled.
#[must_use]
pub(crate) struct Guard(Option<Timed>);

struct Timed {
    row: u16,
    spent_at: u64,
    started: Instant,
}

/// At a title method's entry: counts it, and times it 1 call in [`STRIDE`]
/// (per thread and method) until the guard goes. Off: one relaxed load.
#[inline(always)]
pub(crate) fn call(row: Row) -> Guard {
    if !on() {
        return Guard(None);
    }
    counted(row as u16)
}

/// The count, inlined at each method (its row a constant there); the
/// timed call and the flush out of line.
#[inline(always)]
fn counted(row: u16) -> Guard {
    with_local(|l| {
        // Inside larp's own places: larp's call, its time is the place's.
        if l.zones.depth != 0 || l.zones.overflow != 0 {
            return Guard(None);
        }
        let i = usize::from(row);
        let seq = l.seq[i].wrapping_add(1);
        l.seq[i] = seq;
        l.pending += 1;
        if is_sampled(seq, STRIDE) || l.pending >= FLUSH_EVERY {
            return counted_slow(l, row, seq);
        }
        Guard(None)
    })
}

#[cold]
#[inline(never)]
fn counted_slow(l: &mut Local, row: u16, seq: u32) -> Guard {
    if l.pending >= FLUSH_EVERY {
        l.flush();
    }
    if !is_sampled(seq, STRIDE) {
        return Guard(None);
    }
    let spent_at = l.zones.spent;
    let started = Instant::now();
    let parent = parent_of(row);
    if parent != NO_PARENT && l.stage_parent == NO_PARENT {
        // The stage clock runs with this call: its first stage is the entry.
        l.stage_parent = parent;
        l.stage_row = row;
        l.stage_cur = Stage::Entry as u8;
        l.stage_at = Some(started);
        l.stage_spent = spent_at;
        l.stage_marks = 0;
        l.stage_seen = 1 << Stage::Entry as u32;
    }
    Guard(Some(Timed {
        row,
        spent_at,
        started,
    }))
}

impl Drop for Guard {
    #[inline(always)]
    fn drop(&mut self) {
        if let Some(t) = self.0.take() {
            finish(t);
        }
    }
}

#[inline(never)]
fn finish(t: Timed) {
    let end = Instant::now();
    let raw = end.saturating_duration_since(t.started).as_nanos() as u64;
    with_local(|l| {
        let mut raw = raw;
        if l.stage_parent != NO_PARENT && l.stage_row == t.row {
            l.close_stage(end);
            // The marks' own clock reads are not the call's.
            raw = raw.saturating_sub(u64::from(l.stage_marks) * EMPTY_PAIR_NS.load(Relaxed) / 2);
            let p = usize::from(l.stage_parent);
            let mut seen = l.stage_seen;
            while seen != 0 {
                l.stage_hits[p][seen.trailing_zeros() as usize] += 1;
                seen &= seen - 1;
            }
            l.stage_parent = NO_PARENT;
            l.stage_at = None;
        }
        let nested = l.zones.spent.wrapping_sub(t.spent_at);
        let net = net_ns(raw, nested, EMPTY_PAIR_NS.load(Relaxed));
        let i = usize::from(t.row);
        l.sampled[i] += 1;
        l.ns[i] = l.ns[i].saturating_add(net);
    });
}

/// Inside a sampled draw, dispatch or indirect execution, from here on the
/// time is stage `s`'s (until the next mark or the call's end). Elsewhere
/// (an unsampled call, larp's own places): nothing. Off: one relaxed load.
#[inline(always)]
pub(crate) fn stage(s: Stage) {
    if on() {
        stage_on(s);
    }
}

#[inline(never)]
fn stage_on(s: Stage) {
    with_local(|l| {
        if l.stage_parent == NO_PARENT || l.zones.depth != 0 || l.zones.overflow != 0 {
            return;
        }
        let now = Instant::now();
        l.close_stage(now);
        l.stage_cur = s as u8;
        l.stage_seen |= 1 << s as u32;
        l.stage_marks += 1;
    });
}

/// `n` more of pre-draw count `e`, on this thread. Off: one relaxed load.
#[inline(always)]
pub(crate) fn event(e: Event, n: u64) {
    if on() {
        with_local(|l| l.events[e as usize] += n);
    }
}

/// A larp place's guard (`crate::submitzones`): the place runs until it goes.
#[must_use]
pub(crate) struct Place(bool);

fn record(slot: usize, row: u16, ns: u64, counted: bool) {
    let i = usize::from(row);
    if counted {
        CALLS[i].fetch_add(1, Relaxed);
    }
    if ns > 0 {
        let net = ns.saturating_sub(EMPTY_PAIR_NS.load(Relaxed) / 2);
        NS[i].fetch_add(net, Relaxed);
        if KINDS[i] != Kind::Hidden {
            THREAD_LARP_NS[slot].fetch_add(net, Relaxed);
        }
    }
}

/// `f` on this thread's places, its segments recorded.
fn zones(f: impl FnOnce(&mut Zones, &mut dyn FnMut(u16, u64, bool))) {
    with_local(|l| {
        let slot = l.slot();
        let mut sink = |row, ns, counted| record(slot, row, ns, counted);
        f(&mut l.zones, &mut sink);
    });
}

/// A place entered (a queue call, a stage that is a place, a wait, a host
/// call): what ran on the thread stops until the guard goes.
#[inline]
pub(crate) fn enter(row: Row) -> Place {
    if !on() {
        return Place(false);
    }
    let now = now_ns();
    zones(|z, sink| z.enter(row as u16, now, sink));
    Place(true)
}

/// The next stage of the place open now (`crate::submitzones::to`).
#[inline]
pub(crate) fn to(row: Row) {
    if !on() {
        return;
    }
    let now = now_ns();
    zones(|z, sink| z.to(row as u16, now, sink));
}

impl Drop for Place {
    fn drop(&mut self) {
        if self.0 {
            let now = now_ns();
            zones(|z, sink| z.leave(now, sink));
        }
    }
}

/// The title's `ExecuteCommandLists` of `count` lists.
#[inline]
pub(crate) fn submitted(count: u32) {
    if on() {
        TITLE_LISTS.fetch_add(u64::from(count), Relaxed);
    }
}

// --------------------------------------------------------------- the window

struct WindowState {
    started: Option<Instant>,
    frames: u64,
}

static WINDOW: Mutex<WindowState> = Mutex::new(WindowState {
    started: None,
    frames: 0,
});

/// At each presented frame (`Meter::frame_at`): every ~5 s, the block.
pub(crate) fn frame() {
    if !on() {
        return;
    }
    let now = Instant::now();
    let closed = {
        let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        w.frames += 1;
        let begun = w.started;
        match begun {
            None => {
                // The first window starts here: what came before is dropped.
                w.started = Some(now);
                w.frames = 0;
                drop(w);
                let _ = take();
                None
            }
            Some(started) if now.duration_since(started).as_secs_f64() >= WINDOW_SECS => {
                let frames = std::mem::take(&mut w.frames);
                w.started = Some(now);
                Some(Window {
                    secs: now.duration_since(started).as_secs_f64(),
                    frames,
                })
            }
            Some(_) => None,
        }
    };
    let Some(window) = closed else {
        return;
    };
    let present_slot = with_local(|l| {
        l.flush();
        l.slot()
    });
    for line in report(window, present_slot) {
        tracing::info!("{line}");
    }
    WINDOWS.fetch_add(1, Relaxed);
}

/// Windows closed so far: the one running is odd or even
/// (`crate::predraw`'s A/B, `LARP_PD_AB`).
static WINDOWS: AtomicU64 = AtomicU64::new(0);

/// Whether the ranking's window running now is an odd one (always false
/// with the ranking off: no window closes).
#[inline(always)]
pub(crate) fn window_odd() -> bool {
    WINDOWS.load(Relaxed) & 1 == 1
}

/// What the window counted, taken (set to 0).
struct Taken {
    rows: Vec<(u64, u64, u64)>,
    threads: Vec<(u32, u64, u64, u64, u64)>,
    lists: u64,
    /// Per parent row and stage: net ns and calls that entered it.
    stages: Vec<([u64; STAGES], [u64; STAGES])>,
    events: [u64; EVENTS],
}

fn take() -> Taken {
    let rows = (0..ROWS)
        .map(|i| {
            (
                CALLS[i].swap(0, Relaxed),
                SAMPLED[i].swap(0, Relaxed),
                NS[i].swap(0, Relaxed),
            )
        })
        .collect();
    let threads = (0..THREAD_COUNT.load(Relaxed).min(MAX_THREADS))
        .map(|s| {
            (
                THREAD_TID[s].load(Relaxed),
                THREAD_CALLS[s].swap(0, Relaxed),
                THREAD_LISTS[s].swap(0, Relaxed),
                THREAD_TITLE_NS[s].swap(0, Relaxed),
                THREAD_LARP_NS[s].swap(0, Relaxed),
            )
        })
        .collect();
    let stages = (0..PARENT_COUNT)
        .map(|p| {
            (
                std::array::from_fn(|s| STAGE_NS[p][s].swap(0, Relaxed)),
                std::array::from_fn(|s| STAGE_HITS[p][s].swap(0, Relaxed)),
            )
        })
        .collect();
    Taken {
        rows,
        threads,
        lists: TITLE_LISTS.swap(0, Relaxed),
        stages,
        events: std::array::from_fn(|e| EVENT_COUNTS[e].swap(0, Relaxed)),
    }
}

/// The block of a closed window.
fn report(w: Window, present_slot: usize) -> Vec<String> {
    let t = take();
    let rows: Vec<Ranked> = t
        .rows
        .iter()
        .enumerate()
        .map(|(i, &(calls, sampled, ns))| Ranked {
            name: NAMES[i],
            kind: KINDS[i],
            calls,
            ns: if KINDS[i] == Kind::Title {
                scale(ns, sampled, calls)
            } else {
                ns as f64
            },
        })
        .collect();
    let threads: Vec<ThreadRow> = t
        .threads
        .iter()
        .enumerate()
        .map(|(s, &(tid, calls, lists, title_ns, larp_ns))| ThreadRow {
            tid: if s == MAX_THREADS - 1 { 0 } else { tid },
            calls,
            lists,
            title_ns: title_ns as f64,
            larp_ns: larp_ns as f64,
            presents: s == present_slot,
        })
        .collect();
    let present_ns = threads
        .iter()
        .find(|t| t.presents)
        .map(|t| t.title_ns + t.larp_ns);
    let count = |row: Row| t.rows[row as usize].0;
    let closes = count(Row::ListClose);
    let title_submits = count(Row::QueueExecuteCommandLists);
    let host_submits = count(Row::SubmitLock);
    let title_calls: u64 = rows
        .iter()
        .filter(|r| r.kind == Kind::Title)
        .map(|r| r.calls)
        .sum();
    let places: u64 = rows
        .iter()
        .filter(|r| matches!(r.kind, Kind::Queue | Kind::Stage | Kind::Wait))
        .map(|r| r.calls)
        .sum();
    let own_ns = title_calls as f64 * GUARD_CENTI_NS.load(Relaxed) as f64 / 100.0
        + places as f64 * ZONE_CENTI_NS.load(Relaxed) as f64 / 100.0;
    let threads = threads_line(w, &threads, closes, title_submits, t.lists, host_submits);
    let parents: Vec<ParentStages> = PARENTS
        .iter()
        .zip(&t.stages)
        .map(|(&row, &(ns, hits))| {
            let (calls, sampled, title) = t.rows[row as usize];
            ParentStages {
                name: NAMES[row as usize],
                calls,
                sampled,
                title_ns: scale(title, sampled, calls),
                ns,
                hits,
            }
        })
        .collect();
    let mut lines = block(
        w,
        rows,
        EMPTY_PAIR_NS.load(Relaxed),
        own_ns,
        present_ns,
        threads,
    );
    lines.extend(stage_lines(w, &parents));
    lines.push(events_line(w, &t.events));
    lines.extend(crate::predraw::line());
    lines.extend(crate::nativetables::line());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_is_exactly_one() {
        assert!(!switch_is_on(None));
        assert!(!switch_is_on(Some(OsStr::new(""))));
        assert!(!switch_is_on(Some(OsStr::new("0"))));
        assert!(!switch_is_on(Some(OsStr::new("true"))));
        assert!(switch_is_on(Some(OsStr::new("1"))));
        assert!(switch_is_on(Some(OsStr::new(" 1 "))));
        assert_eq!(SWITCH, "LARP_CMD_RANK");
    }

    #[test]
    fn names_are_unique_and_stable() {
        let mut seen = std::collections::HashSet::new();
        for name in NAMES {
            assert!(seen.insert(name), "{name} twice");
        }
        assert_eq!(
            NAMES[Row::ListDrawIndexedInstanced as usize],
            "list.DrawIndexedInstanced"
        );
        assert_eq!(
            NAMES[Row::QueueExecuteCommandLists as usize],
            "queue.ExecuteCommandLists"
        );
        assert_eq!(
            NAMES[Row::SubmitSteps as usize],
            "larp submit: steps (copies, refreshes, fills)"
        );
        assert_eq!(KINDS[Row::ListClose as usize], Kind::Title);
        assert_eq!(KINDS[Row::QueuePresentX as usize], Kind::Queue);
        assert_eq!(KINDS[Row::HostCall as usize], Kind::Wait);
    }

    #[test]
    fn sampling_takes_the_first_then_one_in_stride() {
        let timed: Vec<u32> = (1..=200).filter(|&s| is_sampled(s, 64)).collect();
        assert_eq!(timed, [1, 65, 129, 193]);
        assert!((1..10).all(|s| is_sampled(s, 1)));
        // A wrapped sequence stays 1 in 64 (2^32 is a multiple of 64).
        assert!(is_sampled(u32::MAX.wrapping_add(2), 64));
        // 64 000 calls: 1000 samples.
        assert_eq!(
            (1..=64_000).filter(|&s| is_sampled(s, STRIDE)).count(),
            1000
        );
    }

    #[test]
    fn scale_up_from_samples() {
        // 1000 samples of 2 µs each for 64 000 calls: 128 ms.
        assert_eq!(scale(2_000_000, 1000, 64_000), 128_000_000.0);
        assert_eq!(scale(5, 0, 100), 0.0);
        assert_eq!(scale(0, 3, 100), 0.0);
        // One sample of a method called 10 times stands for all 10.
        assert_eq!(scale(700, 1, 10), 7000.0);
    }

    #[test]
    fn net_of_the_empty_pair_and_nested_places() {
        assert_eq!(net_ns(1_000, 0, 25), 975);
        assert_eq!(net_ns(1_000, 400, 25), 575);
        assert_eq!(net_ns(20, 0, 25), 0);
        assert_eq!(net_ns(100, 200, 25), 0);
        let empty = calibrate_empty_pair(256);
        assert!(empty < 10_000, "an empty pair of {empty} ns");
    }

    #[test]
    fn window_math() {
        let w = Window {
            secs: 5.0,
            frames: 200,
        };
        assert!((w.fps() - 40.0).abs() < 1e-9);
        assert!((w.frame_ms() - 25.0).abs() < 1e-9);
        assert!((w.per_frame(1000.0) - 5.0).abs() < 1e-9);
        // 2e9 ns in the window: 10 ms a frame.
        assert!((w.ms_per_frame(2e9) - 10.0).abs() < 1e-9);
        let empty = Window {
            secs: 0.0,
            frames: 0,
        };
        assert_eq!(empty.fps(), 0.0);
        assert_eq!(empty.per_frame(3.0), 3.0);
    }

    fn row(name: &'static str, kind: Kind, calls: u64, ns: f64) -> Ranked {
        Ranked {
            name,
            kind,
            calls,
            ns,
        }
    }

    #[test]
    fn ranking_sorts_by_time_then_calls_then_name() {
        let mut rows = vec![
            row("b", Kind::Title, 10, 5.0),
            row("a", Kind::Title, 10, 5.0),
            row("c", Kind::Stage, 1, 9.0),
            row("d", Kind::Title, 99, 5.0),
            row("e", Kind::Title, 0, 0.0),
        ];
        rank(&mut rows);
        let names: Vec<&str> = rows.iter().map(|r| r.name).collect();
        assert_eq!(names, ["c", "d", "a", "b", "e"]);
    }

    #[test]
    fn row_line_format() {
        let w = Window {
            secs: 5.0,
            frames: 200,
        };
        // 2000 calls/frame, 4 ms/frame: 2 µs/call, 16% of 25 ms.
        let r = row(
            "list.DrawIndexedInstanced",
            Kind::Title,
            400_000,
            800_000_000.0,
        );
        let line = row_line(1, &r, w);
        assert!(
            line.starts_with("command ranking  1. list.DrawIndexedInstanced "),
            "{line}"
        );
        for part in [
            "2000.0 calls/frame",
            " 4.000 ms/frame",
            " 2.00 µs/call",
            " 16.0% of the frame",
        ] {
            assert!(line.contains(part), "{part} in {line}");
        }
        // Columns line up whatever the name and rank.
        let other = row_line(12, &row("larp host D3D12 call", Kind::Wait, 2, 3.0), w);
        assert_eq!(
            line.find("calls/frame"),
            other.find("calls/frame"),
            "{line}\n{other}"
        );
        assert_eq!(
            line.find("ms/frame"),
            other.find("ms/frame"),
            "{line}\n{other}"
        );
    }

    #[test]
    fn block_lines() {
        let w = Window {
            secs: 5.0,
            frames: 200,
        };
        let mut rows: Vec<Ranked> = (0..30)
            .map(|i| row(NAMES[i], KINDS[i], 1000 + i as u64, (i as f64 + 1.0) * 2e6))
            .collect();
        rows.push(row(
            "larp submit: steps (copies, refreshes, fills)",
            Kind::Stage,
            600,
            1e9,
        ));
        rows.push(row("calibration: zone", Kind::Hidden, 1, 1e12));
        let lines = block(
            w,
            rows,
            25,
            2e6,
            Some(3e9),
            "command ranking threads: x".to_owned(),
        );
        assert!(lines[0].starts_with("command ranking (LARP_CMD_RANK=1, last ~5 s, per frame): 5.0 s, 200 frames, 40.0 fps, 25.00 ms/frame"), "{}", lines[0]);
        assert!(
            lines[0].ends_with("own cost ~0.010 ms/frame (0.04%)"),
            "{}",
            lines[0]
        );
        // The head, 20 rows, the sum, the threads, the calls.
        assert_eq!(lines.len(), 1 + TOP + 3);
        assert!(
            lines[1].contains("1. larp submit: steps (copies, refreshes, fills)"),
            "{}",
            lines[1]
        );
        assert!(lines[1].contains("5.000 ms/frame"), "{}", lines[1]);
        assert!(
            lines[2].contains(" 2. ") && lines[2].contains(NAMES[29]),
            "{}",
            lines[2]
        );
        let sum = &lines[1 + TOP];
        // Title rows 930e6 ns in all (/ 200 frames = 4.65 ms) + the stage's 5 ms.
        assert!(
            sum.starts_with("command ranking sum: measured 9.65 ms/frame"),
            "{sum}"
        );
        assert!(
            sum.contains("title list, allocator and fence methods 4.65"),
            "{sum}"
        );
        assert!(sum.contains("larp stages 5.00"), "{sum}");
        assert!(
            sum.contains("vs 25.00 ms/frame of wall time (38.6%"),
            "{sum}"
        );
        assert!(sum.ends_with("the presenting thread alone: 15.00 ms/frame measured, 10.00 ms/frame not covered there"), "{sum}");
        assert_eq!(lines[2 + TOP], "command ranking threads: x");
        assert!(
            lines[3 + TOP].starts_with("command ranking calls/frame (every row with calls): "),
            "{}",
            lines[3 + TOP]
        );
        assert!(!lines.iter().any(|l| l.contains("calibration")));
    }

    #[test]
    fn threads_line_format() {
        let w = Window {
            secs: 5.0,
            frames: 100,
        };
        let threads = [
            ThreadRow {
                tid: 7,
                calls: 50_000,
                lists: 3_000,
                title_ns: 2e8,
                larp_ns: 0.0,
                presents: false,
            },
            ThreadRow {
                tid: 9,
                calls: 100,
                lists: 0,
                title_ns: 0.0,
                larp_ns: 5e8,
                presents: true,
            },
            ThreadRow {
                tid: 11,
                calls: 0,
                lists: 0,
                title_ns: 0.0,
                larp_ns: 0.0,
                presents: false,
            },
        ];
        let line = threads_line(w, &threads, 7_100, 150, 7_100, 150);
        assert_eq!(
            line,
            "command ranking threads: 2 threads with calls, 1 recording lists; lists closed 71.0/frame; title \
             submissions (queue.ExecuteCommandLists) 1.50/frame with 47.3 lists each (71.0 lists/frame); larp host \
             submissions (Host::submit) 1.50/frame; per thread: [tid 9 (presents): 0.0 lists/f, 1 calls/f, 5.00 ms/f \
             (title calls 0.00, larp 5.00); tid 7: 30.0 lists/f, 500 calls/f, 2.00 ms/f (title calls 2.00, larp 0.00)]"
        );
    }

    /// Sinks a [`Zones`]' segments into `(row, ns, counted)` triples.
    fn run(steps: &[(&str, u16, u64)]) -> (Vec<(u16, u64, bool)>, Zones) {
        let mut z = Zones::new();
        let mut out = Vec::new();
        for &(what, row, now) in steps {
            let mut sink = |r: u16, ns: u64, c: bool| out.push((r, ns, c));
            match what {
                "enter" => z.enter(row, now, &mut sink),
                "to" => z.to(row, now, &mut sink),
                _ => z.leave(now, &mut sink),
            }
        }
        (out, z)
    }

    #[test]
    fn places_are_exclusive_and_resume() {
        // The title's ExecuteCommandLists (1) from 0 to 100; the submission (2)
        // from 10, its stage 3 from 30; a host call (4) from 40 to 45;
        // submission ends at 60; the queue call goes on until 100.
        let (out, z) = run(&[
            ("enter", 1, 0),
            ("enter", 2, 10),
            ("to", 3, 30),
            ("enter", 4, 40),
            ("leave", 0, 45),
            ("leave", 0, 60),
            ("leave", 0, 100),
        ]);
        let mut ns = std::collections::BTreeMap::<u16, u64>::new();
        let mut calls = std::collections::BTreeMap::<u16, u64>::new();
        for &(r, n, c) in &out {
            *ns.entry(r).or_default() += n;
            *calls.entry(r).or_default() += u64::from(c);
        }
        assert_eq!(ns[&1], 10 + 40, "the queue call outside the submission");
        assert_eq!(ns[&2], 20, "the submission's first stage");
        assert_eq!(ns[&3], 10 + 15, "stage 3, around the host call");
        assert_eq!(ns[&4], 5, "the host call");
        assert_eq!(
            calls.values().sum::<u64>(),
            4,
            "one call each, resumes not counted"
        );
        assert_eq!(
            ns.values().sum::<u64>(),
            100,
            "the segments cover the time once"
        );
        assert_eq!(z.spent, 100);
        assert_eq!(z.depth, 0);
        assert_eq!(z.current, NONE);
    }

    #[test]
    fn a_stage_with_no_place_open_is_ignored_and_depth_is_bounded() {
        let (out, z) = run(&[("to", 3, 5), ("leave", 0, 9)]);
        assert!(out.is_empty());
        assert_eq!(z.depth, 0);
        let mut steps: Vec<(&str, u16, u64)> = (0..MAX_DEPTH as u64 + 3)
            .map(|i| ("enter", i as u16, i))
            .collect();
        steps.extend((0..MAX_DEPTH as u64 + 3).map(|i| ("leave", 0, 100 + i)));
        let (out, z) = run(&steps);
        assert_eq!(z.depth, 0);
        assert_eq!(z.overflow, 0);
        assert_eq!(out.iter().filter(|o| o.2).count(), MAX_DEPTH);
    }

    #[test]
    fn stage_names_are_unique_and_parents_are_draw_rows() {
        let mut seen = std::collections::HashSet::new();
        for name in STAGE_NAMES {
            assert!(name.starts_with("draw stage: "), "{name}");
            assert!(seen.insert(name), "{name} twice");
        }
        for name in EVENT_NAMES {
            assert!(seen.insert(name), "{name} twice");
        }
        assert_eq!(parent_of(Row::ListExecuteIndirect as u16), 4);
        assert_eq!(parent_of(Row::ListDrawInstanced as u16), 0);
        assert_eq!(parent_of(Row::ListSetPipelineState as u16), NO_PARENT);
        assert!(PARENTS.iter().all(|&r| KINDS[r as usize] == Kind::Title));
    }

    fn parent(name: &'static str, calls: u64, sampled: u64, title_ns: f64, stages: &[(Stage, u64, u64)]) -> ParentStages {
        let mut p = ParentStages {
            name,
            calls,
            sampled,
            title_ns,
            ns: [0; STAGES],
            hits: [0; STAGES],
        };
        for &(s, ns, hits) in stages {
            p.ns[s as usize] = ns;
            p.hits[s as usize] = hits;
        }
        p
    }

    #[test]
    fn stage_lines_scale_like_the_parent() {
        let w = Window {
            secs: 5.0,
            frames: 100,
        };
        // 64 000 indirect executions in the window (640 a frame), 1000
        // sampled: 10 µs a call measured, 6 of them in built tables (all
        // calls), 3 in the host call, 1 outside the stages.
        let ei = parent(
            "list.ExecuteIndirect",
            64_000,
            1_000,
            640e6,
            &[(Stage::TablesBuild, 6_000_000, 1_000), (Stage::HostCall, 3_000_000, 1_000)],
        );
        // Draws: 6 400 (64 a frame), 100 sampled, 5 µs in built tables in half.
        let draws = parent(
            "list.DrawIndexedInstanced",
            6_400,
            100,
            6_400.0 * 5e3,
            &[(Stage::TablesBuild, 500_000, 50)],
        );
        let none = parent("list.Dispatch", 0, 0, 0.0, &[]);
        let lines = stage_lines(w, &[ei, draws, none]);
        assert_eq!(lines.len(), 2 + 2, "{lines:#?}");
        assert!(lines[0].starts_with("command ranking draw stages of list.ExecuteIndirect: 640.0 calls/frame, 10.00 µs/call measured (1000 sampled); stages 9.00 µs/call, outside them 1.00: tables built (entries taken) 6.00 µs (100%), host D3D12 call 3.00 µs (100%)"), "{}", lines[0]);
        assert!(lines[1].contains("list.DrawIndexedInstanced: 64.0 calls/frame, 5.00 µs/call"), "{}", lines[1]);
        assert!(lines[1].contains("tables built (entries taken) 5.00 µs (50%)"), "{}", lines[1]);
        // Built tables: 640 × 6 µs + 64 × 5 µs = 4.16 ms a frame, over 704
        // calls a frame 5.91 µs, entered by (640 + 32) / 704 = 95%.
        assert!(lines[2].starts_with("command ranking draw stage: tables built (entries taken)"), "{}", lines[2]);
        assert!(lines[2].contains("   4.160 ms/frame"), "{}", lines[2]);
        assert!(lines[2].contains("5.91 µs per draw/dispatch call, entered by 95% of them"), "{}", lines[2]);
        assert!(lines[3].contains("draw stage: host D3D12 call") && lines[3].contains("1.920 ms/frame"), "{}", lines[3]);
    }

    #[test]
    fn events_line_shares() {
        let w = Window {
            secs: 1.0,
            frames: 10,
        };
        let mut counts = [0u64; EVENTS];
        counts[Event::Binds as usize] = 1000;
        counts[Event::BindsClean as usize] = 250;
        counts[Event::MemoFinds as usize] = 400;
        counts[Event::MemoHits as usize] = 100;
        counts[Event::RootArgs as usize] = 30;
        counts[Event::RootArgsSame as usize] = 70;
        let line = events_line(w, &counts);
        assert!(line.starts_with("command ranking pre-draw counts/frame: binds 100.0, binds with no title set call"), "{line}");
        assert!(line.contains("clean binds 25.0%"), "{line}");
        assert!(line.contains("memo hits 25.0%"), "{line}");
        assert!(line.contains("root arguments the list had 70.0%"), "{line}");
        assert!(line.contains("constant blocks the list had 0.0%"), "{line}");
    }

    /// The stage clock: a sampled parent call's marks split its time, a mark
    /// outside one does nothing, and the call's own sample stays whole.
    #[test]
    fn the_stage_clock_splits_a_sampled_call() {
        STATE.store(ON, Relaxed);
        let spin = |ns: u64| {
            let t = Instant::now();
            while (t.elapsed().as_nanos() as u64) < ns {
                std::hint::spin_loop();
            }
        };
        std::thread::spawn(move || {
            // Not sampled, nothing running: ignored.
            stage(Stage::Inputs);
            with_local(|l| assert_eq!(l.stage_parent, NO_PARENT));
            // The first call of a method is sampled.
            let guard = counted(Row::ListExecuteIndirect as u16);
            with_local(|l| assert_eq!(l.stage_parent, 4));
            spin(200_000);
            stage(Stage::TablesBuild);
            spin(400_000);
            stage(Stage::HostCall);
            spin(100_000);
            drop(guard);
            with_local(|l| {
                assert_eq!(l.stage_parent, NO_PARENT);
                let ns = l.stage_ns[4];
                let ms = |s: Stage| ns[s as usize] as f64 / 1e6;
                assert!((0.2..20.0).contains(&ms(Stage::Entry)), "{}", ms(Stage::Entry));
                assert!((0.4..20.0).contains(&ms(Stage::TablesBuild)), "{}", ms(Stage::TablesBuild));
                assert!((0.1..20.0).contains(&ms(Stage::HostCall)), "{}", ms(Stage::HostCall));
                assert_eq!(ns[Stage::Inputs as usize], 0);
                let hits = l.stage_hits[4];
                assert_eq!((hits[Stage::Entry as usize], hits[Stage::TablesBuild as usize], hits[Stage::Inputs as usize]), (1, 1, 0));
                let i = Row::ListExecuteIndirect as usize;
                assert_eq!(l.sampled[i], 1);
                let whole = l.ns[i] as f64 / 1e6;
                let staged: f64 = ns.iter().map(|&n| n as f64 / 1e6).sum();
                assert!((0.7..60.0).contains(&whole), "{whole}");
                // The stages cover the call (but for the clock reads).
                assert!((whole - staged).abs() < 0.05, "{whole} vs {staged}");
            });
            // The next 63 calls are not sampled: no clock.
            let guard = counted(Row::ListExecuteIndirect as u16);
            stage(Stage::TablesBuild);
            with_local(|l| assert_eq!(l.stage_parent, NO_PARENT));
            drop(guard);
            event(Event::Binds, 3);
            with_local(|l| assert_eq!(l.events[Event::Binds as usize], 3));
        })
        .join()
        .unwrap();
    }

    /// The overhead check: with the switch on, a title call's guard (its
    /// count, its 1-in-64 timing, its flushes) costs a few ns. The figure is
    /// printed (`--nocapture`); the bound is loose for a loaded machine.
    #[test]
    fn the_guard_is_cheap() {
        STATE.store(ON, Relaxed);
        EMPTY_PAIR_NS.store(calibrate_empty_pair(1024), Relaxed);
        let calls = 1u32 << 20;
        let started = Instant::now();
        for _ in 0..calls {
            drop(std::hint::black_box(counted(Row::CalibrationTitle as u16)));
        }
        let per_call = started.elapsed().as_nanos() as f64 / f64::from(calls);
        let (guard, zone) = calibrate_own_cost();
        // A street frame: ~60 000 title calls and ~400 places, 26 ms.
        let frame_ms = (60_000.0 * per_call + 400.0 * zone) / 1e6;
        println!(
            "command ranking overhead: {per_call:.1} ns a title call ({guard:.1} ns calibrated), {zone:.1} ns a place; \
             a frame of 60 000 calls and 400 places: {frame_ms:.3} ms = {:.2}% of 26 ms",
            frame_ms * 100.0 / 26.0
        );
        assert!(per_call < 60.0, "{per_call} ns a call");
    }
}
