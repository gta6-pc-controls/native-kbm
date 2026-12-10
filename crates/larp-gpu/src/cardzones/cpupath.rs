//! The CPU's path through a frame, with the GPU ranking on
//! (`LARP_GPU_RANK`): when the title's three frame threads reach the
//! places the layer already hooks, and how long each stretch between them
//! takes, so the ranking's block can say which thread holds the frame.
//!
//! - The update thread: the in-game tick (`hooks::ingame_ticking`, via
//!   `crate::reflex::tick_begin`/`tick_end`), and inside it the frame
//!   heaps' flip (`crate::reflex::frame_built`), which waits for the render
//!   thread to finish the frame before. Before the tick, Reflex's sleep.
//! - The render thread: the post of a frame's token item to the submit
//!   thread as it begins a frame (`crate::reflex::frame_posted`), and its
//!   call that records the parallel render phases on the recording threads
//!   and waits for them (`subrender::run_phases`, [`Ev::PhasesBegin`]).
//! - The submit thread: the title's `ExecuteCommandLists` calls and its
//!   present (`crate::queue`).
//!
//! Each stretch ([`Kind`]) is the time between two such places, on one
//! thread or across two; every one is kept for the block as a sample in
//! microseconds. Off, each place costs one relaxed load.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// A place the CPU path is told about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
    TickBegin,
    TickEnd,
    Flip,
    Posted,
    PhasesBegin,
    PhasesEnd,
    TitleSubmit,
    PresentBegin,
    PresentEnd,
}

/// The stretches measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    /// Update thread: from a tick's start to the next one's.
    TickCycle,
    /// Update thread: a whole tick.
    Tick,
    /// Update thread: a tick's start to its flip (the wait for the render
    /// thread is in it).
    TickToFlip,
    /// Update thread: the flip to the tick's end.
    FlipToTickEnd,
    /// Update thread: a tick's end to the next one's start (Reflex's sleep
    /// and whatever else the thread does).
    BetweenTicks,
    /// Render thread: from one frame's post to the next one's.
    PostCycle,
    /// Render thread: a frame's post to its render phases' start.
    PostToPhases,
    /// Render thread: the render phases, recorded on the recording threads
    /// and waited for.
    Phases,
    /// Render thread: the phases' end to the next frame's post.
    PhasesToPost,
    /// Submit thread: a frame's post to the title's first
    /// `ExecuteCommandLists` after it.
    PostToFirstSubmit,
    /// Submit thread: the frame's last `ExecuteCommandLists` before its
    /// present to the present.
    LastSubmitToPresent,
    /// Submit thread: the present call.
    Present,
    /// A frame's post to its present's start.
    PostToPresent,
}

pub(crate) const KINDS: usize = 13;

pub(crate) const NAMES: [&str; KINDS] = [
    "update: tick to tick",
    "update: the tick",
    "update: tick start to the heaps' flip (waits for the render thread)",
    "update: flip to tick end",
    "update: between ticks (Reflex sleep, the rest)",
    "render: post to post",
    "render: post to the render phases",
    "render: the render phases (recorded on the recording threads, waited for)",
    "render: phases end to the next post",
    "submit: post to the first ExecuteCommandLists",
    "submit: the last ExecuteCommandLists to the present",
    "submit: the present call",
    "post to present",
];

/// When the process's clock started, for the places' times.
fn now_ns() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Times of the last place of each cross-thread kind (0: none).
static LAST_TICK_BEGIN: AtomicU64 = AtomicU64::new(0);
static LAST_TICK_END: AtomicU64 = AtomicU64::new(0);
static LAST_POST: AtomicU64 = AtomicU64::new(0);
static LAST_PHASES_END: AtomicU64 = AtomicU64::new(0);
static LAST_SUBMIT: AtomicU64 = AtomicU64::new(0);
/// The post a first submit was measured from (so only the first is).
static FIRST_SUBMIT_OF: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static TICK_BEGIN: Cell<u64> = const { Cell::new(0) };
    static PHASES_BEGIN: Cell<u64> = const { Cell::new(0) };
    static PRESENT_BEGIN: Cell<u64> = const { Cell::new(0) };
}

/// The samples since the last block, µs, per [`Kind`].
static SAMPLES: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());

fn add(kind: Kind, from: u64, to: u64) {
    if from == 0 || to < from {
        return;
    }
    let us = ((to - from) / 1000).min(u64::from(u32::MAX)) as u32;
    let mut s = SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
    if s.is_empty() {
        s.resize(KINDS, Vec::new());
    }
    s[kind as usize].push(us);
}

/// The place `ev` was reached on this thread now.
pub(crate) fn at(ev: Ev) {
    let t = now_ns();
    if ev == Ev::PhasesBegin {
        RENDER_THREAD.set(true);
    }
    match ev {
        Ev::TickBegin => {
            add(Kind::TickCycle, LAST_TICK_BEGIN.swap(t, Ordering::Relaxed), t);
            add(Kind::BetweenTicks, LAST_TICK_END.load(Ordering::Relaxed), t);
            TICK_BEGIN.set(t);
        }
        Ev::TickEnd => {
            add(Kind::Tick, TICK_BEGIN.get(), t);
            LAST_TICK_END.store(t, Ordering::Relaxed);
            FLIP.with(|f| {
                add(Kind::FlipToTickEnd, f.get(), t);
                f.set(0);
            });
        }
        Ev::Flip => {
            add(Kind::TickToFlip, TICK_BEGIN.get(), t);
            FLIP.with(|f| f.set(t));
        }
        Ev::Posted => {
            let before = LAST_POST.swap(t, Ordering::Relaxed);
            add(Kind::PostCycle, before, t);
            add(Kind::PhasesToPost, LAST_PHASES_END.swap(0, Ordering::Relaxed), t);
        }
        Ev::PhasesBegin => {
            add(Kind::PostToPhases, LAST_POST.load(Ordering::Relaxed), t);
            PHASES_BEGIN.set(t);
        }
        Ev::PhasesEnd => {
            add(Kind::Phases, PHASES_BEGIN.get(), t);
            LAST_PHASES_END.store(t, Ordering::Relaxed);
        }
        Ev::TitleSubmit => {
            let post = LAST_POST.load(Ordering::Relaxed);
            if post != 0 && FIRST_SUBMIT_OF.swap(post, Ordering::Relaxed) != post {
                add(Kind::PostToFirstSubmit, post, t);
            }
            LAST_SUBMIT.store(t, Ordering::Relaxed);
        }
        Ev::PresentBegin => {
            add(Kind::LastSubmitToPresent, LAST_SUBMIT.load(Ordering::Relaxed), t);
            add(Kind::PostToPresent, LAST_POST.load(Ordering::Relaxed), t);
            PRESENT_BEGIN.set(t);
        }
        Ev::PresentEnd => add(Kind::Present, PRESENT_BEGIN.get(), t),
    }
}

thread_local! {
    static FLIP: Cell<u64> = const { Cell::new(0) };
    /// This thread calls the render phases' runner: the render thread.
    static RENDER_THREAD: Cell<bool> = const { Cell::new(false) };
    /// The render phases open on this thread: when each began and the time
    /// of the phases inside it so far, ns.
    static OPEN_PHASES: std::cell::RefCell<Vec<(u64, u64)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// This thread's number among those that ran phases ([`THREAD_BUSY`]).
    static THREAD_SLOT: Cell<u32> = const { Cell::new(u32::MAX) };
}

/// A render phase's CPU time since the last block, on the render thread
/// (run in order by the runner) or on the recording threads (in
/// parallel): its own ns (the phases inside it apart), its calls and its
/// longest call's own ns.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PhaseCpu {
    pub(crate) own_ns: u64,
    pub(crate) calls: u64,
    pub(crate) longest_ns: u64,
}

/// [`PhaseCpu`] by phase name and by whether the render thread ran it.
static PHASE_CPU: Mutex<Vec<(&'static str, bool, PhaseCpu)>> = Mutex::new(Vec::new());

/// Per thread that ran phases, by its number: whether it is the render
/// thread, and the ns its outermost phases took since the last block.
static THREAD_BUSY: Mutex<Vec<(bool, u64)>> = Mutex::new(Vec::new());

/// A render phase begins on this thread (`hooks::phase_invoke`).
pub(crate) fn phase_enter() {
    let t = now_ns();
    OPEN_PHASES.with_borrow_mut(|open| open.push((t, 0)));
}

/// The phase [`phase_enter`] opened last on this thread, named `name`,
/// ends: its own time to its name, its whole time to the phase around it
/// (as time inside), or, outermost, to the thread's busy time.
pub(crate) fn phase_exit(name: Option<&'static str>) {
    let t = now_ns();
    let Some((began, inside)) = OPEN_PHASES.with_borrow_mut(|open| open.pop()) else {
        return;
    };
    let whole = t.saturating_sub(began);
    let own = whole.saturating_sub(inside);
    let outermost = OPEN_PHASES.with_borrow_mut(|open| match open.last_mut() {
        Some(parent) => {
            parent.1 += whole;
            false
        }
        None => true,
    });
    let render = RENDER_THREAD.get();
    add_phase(&mut PHASE_CPU.lock().unwrap_or_else(|e| e.into_inner()), name.unwrap_or("phase (no name)"), render, own);
    if outermost {
        let slot = THREAD_SLOT.get();
        let mut busy = THREAD_BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let slot = if slot == u32::MAX {
            busy.push((render, 0));
            let s = (busy.len() - 1) as u32;
            THREAD_SLOT.set(s);
            s
        } else {
            slot
        };
        if let Some(b) = busy.get_mut(slot as usize) {
            *b = (b.0 || render, b.1 + whole);
        }
    }
}

fn add_phase(table: &mut Vec<(&'static str, bool, PhaseCpu)>, name: &'static str, render: bool, own: u64) {
    let at = match table.iter().position(|(n, r, _)| std::ptr::eq(*n, name) && *r == render) {
        Some(at) => at,
        None => {
            table.push((name, render, PhaseCpu::default()));
            table.len() - 1
        }
    };
    let p = &mut table[at].2;
    p.own_ns += own;
    p.calls += 1;
    p.longest_ns = p.longest_ns.max(own);
}

/// The phases' rows for the block: by name (one text, both sides), the
/// render thread's and the recording threads' own ms a frame, calls a
/// frame and the longest call in ms, heaviest first.
pub(crate) fn phase_rows(table: &[(&'static str, bool, PhaseCpu)], frames: f64) -> Vec<(String, f64, f64, f64, f64)> {
    let mut by: Vec<(String, f64, f64, f64, f64)> = Vec::new();
    let f = frames.max(1.0);
    for (name, render, p) in table {
        let at = match by.iter().position(|r| r.0 == *name) {
            Some(at) => at,
            None => {
                by.push(((*name).to_owned(), 0.0, 0.0, 0.0, 0.0));
                by.len() - 1
            }
        };
        let row = &mut by[at];
        let ms = p.own_ns as f64 / 1e6 / f;
        if *render {
            row.1 += ms;
        } else {
            row.2 += ms;
        }
        row.3 += p.calls as f64 / f;
        row.4 = row.4.max(p.longest_ns as f64 / 1e6);
    }
    by.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
    by
}

/// One kind's samples summed up: how many a frame, the median and the
/// 90th percentile in ms, and ms a frame in all.
#[derive(Debug, PartialEq)]
pub(crate) struct Summary {
    pub(crate) per_frame: f64,
    pub(crate) median: f64,
    pub(crate) p90: f64,
    pub(crate) ms_frame: f64,
}

pub(crate) fn summary(samples: &mut [u32], frames: f64) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    let at = |q: f64| f64::from(samples[((samples.len() - 1) as f64 * q).round() as usize]) / 1e3;
    let sum: f64 = samples.iter().map(|&s| f64::from(s)).sum::<f64>() / 1e3;
    let frames = frames.max(1.0);
    Some(Summary { per_frame: samples.len() as f64 / frames, median: at(0.5), p90: at(0.9), ms_frame: sum / frames })
}

/// The block's line: each kind with samples, over `frames` frames; then
/// the render phases' CPU time.
pub(crate) fn report(frames: f64) {
    let mut taken = std::mem::take(&mut *SAMPLES.lock().unwrap_or_else(|e| e.into_inner()));
    let phases = std::mem::take(&mut *PHASE_CPU.lock().unwrap_or_else(|e| e.into_inner()));
    let busy: Vec<(bool, u64)> = {
        let mut b = THREAD_BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let now = b.clone();
        for t in b.iter_mut() {
            t.1 = 0;
        }
        now
    };
    phases_report(&phases, &busy, &taken, frames);
    if taken.is_empty() {
        return;
    }
    let parts: Vec<String> = taken
        .iter_mut()
        .enumerate()
        .filter_map(|(k, s)| {
            summary(s, frames).map(|m| {
                format!("{} {:.2} median, {:.2} p90 ({:.1} a frame, {:.2} ms a frame)", NAMES[k], m.median, m.p90, m.per_frame, m.ms_frame)
            })
        })
        .collect();
    tracing::info!("gpu ranking cpu path (ms; the title's update, render and submit threads): {}", parts.join("; "));
}

/// The phases' line: the render thread's time in the runner and in its
/// own phases (the rest it waits for the recording threads), the recording
/// threads' time in phases (busiest, mean, least), and the heaviest
/// phases.
fn phases_report(phases: &[(&'static str, bool, PhaseCpu)], busy: &[(bool, u64)], samples: &[Vec<u32>], frames: f64) {
    if phases.is_empty() {
        return;
    }
    let f = frames.max(1.0);
    let runner: f64 = samples
        .get(Kind::Phases as usize)
        .map_or(0.0, |s| s.iter().map(|&us| f64::from(us)).sum::<f64>() / 1e3 / f);
    let render_busy: f64 = busy.iter().filter(|b| b.0).map(|b| b.1 as f64 / 1e6 / f).sum();
    let mut workers: Vec<f64> = busy.iter().filter(|b| !b.0 && b.1 > 0).map(|b| b.1 as f64 / 1e6 / f).collect();
    workers.sort_by(|a, b| b.total_cmp(a));
    let mean = if workers.is_empty() { 0.0 } else { workers.iter().sum::<f64>() / workers.len() as f64 };
    let rows = phase_rows(phases, frames);
    let top: Vec<String> = rows
        .iter()
        .take(25)
        .map(|(name, r, w, calls, longest)| {
            format!("{name}: render thread {r:.2}, recording threads {w:.2} ({calls:.1} calls, the longest {longest:.2})")
        })
        .collect();
    tracing::info!(
        "gpu ranking cpu phases (ms a frame, each phase's own time, the phases inside it apart): the render thread {:.2} in \
         the runner, {:.2} of it in phases it runs itself (the rest it waits for the recording threads); recording \
         threads {} in phases: the busiest {:.2}, mean {:.2}, the least {:.2} (each: {}); heaviest: {}",
        runner,
        render_busy,
        workers.len(),
        workers.first().copied().unwrap_or(0.0),
        mean,
        workers.last().copied().unwrap_or(0.0),
        workers.iter().map(|w| format!("{w:.2}")).collect::<Vec<_>>().join(" "),
        top.join("; "),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phases_own_time_leaves_the_phases_inside_it_out() {
        // On a fresh thread: an outer phase of 10 ms around an inner of 4.
        std::thread::spawn(|| {
            let outer: &'static str = Box::leak("test: outer".to_owned().into_boxed_str());
            let inner: &'static str = Box::leak("test: inner".to_owned().into_boxed_str());
            OPEN_PHASES.with_borrow_mut(|open| open.push((1_000_000, 0)));
            OPEN_PHASES.with_borrow_mut(|open| open.push((3_000_000, 0)));
            // The inner ends at 7 ms: 4 ms.
            let (began, inside) = OPEN_PHASES.with_borrow_mut(|open| open.pop()).unwrap();
            assert_eq!((began, inside), (3_000_000, 0));
            OPEN_PHASES.with_borrow_mut(|open| open.last_mut().unwrap().1 += 4_000_000);
            let mut table = Vec::new();
            add_phase(&mut table, inner, false, 4_000_000);
            // The outer ends at 11 ms: 10 ms whole, 6 ms its own.
            let (_, inside) = OPEN_PHASES.with_borrow_mut(|open| open.pop()).unwrap();
            add_phase(&mut table, outer, false, 10_000_000 - inside);
            let rows = phase_rows(&table, 2.0);
            assert_eq!(rows[0].0, "test: outer");
            assert_eq!((rows[0].2, rows[1].2), (3.0, 2.0));
            assert_eq!((rows[0].3, rows[0].4), (0.5, 6.0));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn one_phase_on_both_sides_is_one_row() {
        let name: &'static str = Box::leak("test: both".to_owned().into_boxed_str());
        let mut table = Vec::new();
        add_phase(&mut table, name, true, 2_000_000);
        add_phase(&mut table, name, false, 6_000_000);
        add_phase(&mut table, name, false, 2_000_000);
        let rows = phase_rows(&table, 1.0);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].1, rows[0].2, rows[0].3, rows[0].4), (2.0, 8.0, 3.0, 6.0));
    }

    #[test]
    fn a_summary_is_per_frame_with_median_and_p90() {
        let mut s: Vec<u32> = (1..=10).map(|k| k * 1000).collect();
        let m = summary(&mut s, 5.0).unwrap();
        assert_eq!(m.per_frame, 2.0);
        assert_eq!(m.median, 6.0); // index round(4.5) = 5 (even rounding away: 4.5 -> 5)
        assert_eq!(m.p90, 9.0);
        assert_eq!(m.ms_frame, 11.0);
        assert!(summary(&mut [], 1.0).is_none());
    }
}
