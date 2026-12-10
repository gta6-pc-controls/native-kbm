//! Ablation switches (all off by default): what a part of the title's frame
//! weighs, by turning it off in code and measuring the frame without it.
//!
//! The parts are the title's render phases (`frame_render_phase_invoke`,
//! detoured in the app's hooks with this module's [`enter`]):
//!
//! - `LARP_SKIP_PHASES=<ids>`: those phases are not called at all. The
//!   invoke is a tail call `fn(record+0x10, record+0x18)` whose result both
//!   of its callers (the serial runner title+0x43C38A0 and the recording
//!   workers' task title+0x43C4370) ignore, and the bookkeeping around a
//!   phase (the thread's context, the record's release) is theirs, before
//!   and after the invoke; so not calling is what the caller can take. What
//!   the phase function does besides recording is not known phase by
//!   phase; the structural ones ([`CALL_REFUSED`]) are never skipped as a
//!   call, only their card work ([`Skip::Gpu`]).
//! - `LARP_SKIP_PHASES_GPU=<ids>`: those phases run, and the draws, mesh
//!   dispatches, dispatches and indirect executions the title records on
//!   the phase's thread while it runs are dropped ([`dropping`]); barriers,
//!   copies, clears, queries, fences and signals stay. The layer's own work
//!   the title asks for by other calls (DLSS, the ray-tracing structure
//!   builds) stays too.
//! - `LARP_SKIP_CYCLE=1` (or `call`): a tour in one run. Once the game has
//!   been in play for `LARP_SKIP_CYCLE_WAIT` seconds (30), every
//!   `LARP_SKIP_CYCLE_SECS` seconds (15) the next window of [`schedule`]:
//!   baseline, candidate 1, baseline, candidate 2, ..., baseline; each
//!   candidate's card work dropped (`1`) or its call skipped (`call`).
//!   `LARP_SKIP_CYCLE_LIST=<ids>` chooses the candidates (default
//!   [`DEFAULT_CYCLE`]); `a+b+c` is one candidate of several phases.
//!
//! Each switch is logged ("ablation: skipping phase N: name from here",
//! "ablation: baseline (nothing skipped) from here"), and the host's frame
//! line and the GPU ranking's block carry [`tag`], so
//! `RE/desempenho/ablacao.py` gives each candidate's weight against its
//! neighbouring baselines.
//!
//! Off, a draw pays one relaxed load ([`dropping`]) and a phase one more
//! ([`enter`]).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Phase numbers are below this (the record's number is 32 bits; the
/// build's table names up to 84).
pub const PHASES: u32 = 256;

/// Phases whose call is never skipped, only their card work: they open or
/// close what other phases record into (the frame's preamble, the g-buffer
/// pass around its parts, the meshlet flush, the begin and end of the
/// frame's draws).
pub const CALL_REFUSED: &[u32] = &[32, 35, 45, 62, 64];

/// The cycle's default candidates: the 15 phases with the most card time
/// per frame on the street, mean of the GPU ranking's in-world blocks of
/// tmp/play-gpu-rank-1.log and tmp/play-reflex-ab-1.log (10/12/2026):
/// 1 lighting 6.5 ms, 67 2.4, 15 post effects 1.4, 11 water 1.3, 76 trees
/// 0.9, 36 0.6, 78 0.6, 25 cascade 2 0.35, 14 0.3, 17 water surface 0.28,
/// 58 0.28, 71 0.23, 65 depth prepass 0.18, 74 decals 0.18, 73 cutout 0.18.
pub const DEFAULT_CYCLE: &str = "1,67,15,11,76,36,78,25,14,17,58,71,65,74,73";

/// How a phase is turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// Not called.
    Call,
    /// Called; its draws, dispatches and indirect executions dropped.
    Gpu,
}

/// A set of phase numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Set([u64; 4]);

impl Set {
    pub fn of(ids: &[u32]) -> Self {
        let mut s = Self::default();
        for &id in ids {
            s.insert(id);
        }
        s
    }
    pub fn insert(&mut self, id: u32) {
        if id < PHASES {
            self.0[(id / 64) as usize] |= 1 << (id % 64);
        }
    }
    pub fn has(&self, id: u32) -> bool {
        id < PHASES && self.0[(id / 64) as usize] & (1 << (id % 64)) != 0
    }
    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }
    fn union(self, o: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] | o.0[i]))
    }
}

/// A set kept in atomics, read by any thread.
struct AtomicSet([AtomicU64; 4]);

impl AtomicSet {
    const fn new() -> Self {
        Self([AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)])
    }
    fn store(&self, s: Set) {
        for (a, w) in self.0.iter().zip(s.0) {
            a.store(w, Relaxed);
        }
    }
    #[inline]
    fn has(&self, id: u32) -> bool {
        id < PHASES && self.0[(id / 64) as usize].load(Relaxed) & (1 << (id % 64)) != 0
    }
}

/// A list of candidates: each a group of phase numbers (`a+b` is one).
/// Tokens are split at commas, semicolons and blanks; a number not below
/// [`PHASES`] or not a number is left out (and named in the second list).
pub fn parse_list(text: &str) -> (Vec<Vec<u32>>, Vec<String>) {
    let mut groups = Vec::new();
    let mut bad = Vec::new();
    for token in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|t| !t.is_empty()) {
        let mut group = Vec::new();
        for part in token.split('+').filter(|p| !p.is_empty()) {
            match part.trim().parse::<u32>() {
                Ok(id) if id < PHASES => {
                    if !group.contains(&id) {
                        group.push(id);
                    }
                }
                _ => bad.push(part.to_owned()),
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }
    (groups, bad)
}

/// The cycle's windows for `candidates` candidates: `None` a baseline,
/// `Some(i)` candidate `i`; a baseline before, between and after them.
pub fn schedule(candidates: usize) -> Vec<Option<usize>> {
    let mut windows = vec![None];
    for i in 0..candidates {
        windows.push(Some(i));
        windows.push(None);
    }
    windows
}

/// Any phase switch configured: the phase hook is placed and [`enter`]
/// looks at the sets.
static ON: AtomicBool = AtomicBool::new(false);
/// Some phase's card work may be dropped now: [`dropping`] reads its
/// thread's flag.
static DROP_ON: AtomicBool = AtomicBool::new(false);
/// The phases now skipped as a call, and those whose card work is dropped.
static CALLS: AtomicSet = AtomicSet::new();
static GPU: AtomicSet = AtomicSet::new();
/// The static sets (`LARP_SKIP_PHASES`, `LARP_SKIP_PHASES_GPU`).
static STATIC: OnceLock<(Set, Set)> = OnceLock::new();
/// Since the last switch: calls of a phase now off, calls skipped, title
/// draws, dispatches and indirect executions dropped.
static SEEN: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// What is off now, for [`tag`]: the window's text and when it began.
static NOW: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// The build's names of the phases.
static NAMES: OnceLock<&'static [(u32, &'static str)]> = OnceLock::new();

thread_local! {
    /// The title's phase on this thread has its card work dropped.
    static DROP: Cell<bool> = const { Cell::new(false) };
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// "phase 22: cascade shadows", or "phase 67".
pub fn phase_name(id: u32) -> String {
    match NAMES.get().and_then(|n| n.iter().find(|(i, _)| *i == id)) {
        Some((_, name)) => format!("phase {id}: {name}"),
        None => format!("phase {id}"),
    }
}

fn group_name(ids: &[u32]) -> String {
    ids.iter().map(|&id| phase_name(id)).collect::<Vec<_>>().join(" + ")
}

fn ids_text(set: &Set) -> String {
    (0..PHASES).filter(|&i| set.has(i)).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// Reads the switches; with any phase switch set, says what is off and
/// starts the cycle's thread. `names`: the build's phase names. Call once,
/// before the title runs; true if the phase hook is wanted.
pub fn init(names: &'static [(u32, &'static str)]) -> bool {
    let _ = NAMES.set(names);
    let read = |name: &str| -> Vec<u32> {
        let Some(text) = env(name) else { return Vec::new() };
        let (groups, bad) = parse_list(&text);
        if !bad.is_empty() {
            tracing::warn!("ablation: {name}: not phase numbers, left out: {}", bad.join(", "));
        }
        groups.into_iter().flatten().collect()
    };
    let mut calls = Vec::new();
    let mut gpu = read("LARP_SKIP_PHASES_GPU");
    for id in read("LARP_SKIP_PHASES") {
        if CALL_REFUSED.contains(&id) {
            tracing::warn!(
                "ablation: LARP_SKIP_PHASES: {} opens or closes what other phases record into; its call runs and only its \
                 card work is dropped",
                phase_name(id)
            );
            gpu.push(id);
        } else {
            calls.push(id);
        }
    }
    let (calls, gpu) = (Set::of(&calls), Set::of(&gpu));
    let _ = STATIC.set((calls, gpu));
    let cycle = env("LARP_SKIP_CYCLE").filter(|v| v != "0");
    if calls.is_empty() && gpu.is_empty() && cycle.is_none() {
        return false;
    }
    if !calls.is_empty() {
        tracing::warn!(
            "ablation: LARP_SKIP_PHASES: phases {} are not called (what each does besides recording is not known phase by \
             phase: a wrong image is expected, a hang or a crash is possible; LARP_SKIP_PHASES_GPU drops only their card \
             work)",
            ids_text(&calls)
        );
    }
    if !gpu.is_empty() {
        tracing::info!("ablation: LARP_SKIP_PHASES_GPU: the draws, dispatches and indirect executions of phases {} are dropped", ids_text(&gpu));
    }
    ON.store(true, Relaxed);
    apply(Set::default(), Set::default());
    let mut statics = Vec::new();
    if !calls.is_empty() {
        statics.push(format!("{} (call)", ids_text(&calls)));
    }
    if !gpu.is_empty() {
        statics.push(format!("{} (gpu)", ids_text(&gpu)));
    }
    set_now(Some(if statics.is_empty() {
        "cycle not begun".to_owned()
    } else {
        format!("static, skipping phases {}", statics.join(" and "))
    }));
    if let Some(mode) = cycle {
        let skip = if mode.eq_ignore_ascii_case("call") { Skip::Call } else { Skip::Gpu };
        let text = env("LARP_SKIP_CYCLE_LIST").unwrap_or_else(|| DEFAULT_CYCLE.to_owned());
        let (groups, bad) = parse_list(&text);
        if !bad.is_empty() {
            tracing::warn!("ablation: LARP_SKIP_CYCLE_LIST: not phase numbers, left out: {}", bad.join(", "));
        }
        let secs = env("LARP_SKIP_CYCLE_SECS").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 2.0).unwrap_or(15.0);
        let wait = env("LARP_SKIP_CYCLE_WAIT").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 0.0).unwrap_or(30.0);
        if groups.is_empty() {
            tracing::warn!("ablation: LARP_SKIP_CYCLE: no candidates, no cycle");
        } else if let Err(e) = std::thread::Builder::new()
            .name("larp ablation cycle".into())
            .spawn(move || cycle_run(groups, skip, Duration::from_secs_f64(secs), Duration::from_secs_f64(wait)))
        {
            tracing::warn!("ablation: the cycle's thread was not made: {e}");
        }
    }
    true
}

/// The sets now: the static ones and the cycle's window.
fn apply(cycle_calls: Set, cycle_gpu: Set) {
    let (calls, gpu) = STATIC.get().copied().unwrap_or_default();
    let (calls, gpu) = (calls.union(cycle_calls), gpu.union(cycle_gpu));
    CALLS.store(calls);
    GPU.store(gpu);
    DROP_ON.store(!gpu.is_empty(), Relaxed);
}

fn set_now(text: Option<String>) {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = text.map(|t| (t, Instant::now()));
}

/// The counts since the last switch, and zero them.
fn take_counts() -> (u64, u64, u64) {
    (SEEN.swap(0, Relaxed), SKIPPED.swap(0, Relaxed), DROPPED.swap(0, Relaxed))
}

fn cycle_run(groups: Vec<Vec<u32>>, skip: Skip, window: Duration, wait: Duration) {
    let windows = schedule(groups.len());
    let how = match skip {
        Skip::Call => "call",
        Skip::Gpu => "gpu",
    };
    tracing::info!(
        "ablation: cycle (LARP_SKIP_CYCLE, {how}): {} candidates, {} windows of {:.0} s (~{:.1} min), from {:.0} s after the \
         game is in play; candidates: {}",
        groups.len(),
        windows.len(),
        window.as_secs_f64(),
        windows.len() as f64 * window.as_secs_f64() / 60.0,
        wait.as_secs_f64(),
        groups.iter().map(|g| group_name(g)).collect::<Vec<_>>().join("; ")
    );
    // In play for `wait` without a break.
    let mut since: Option<Instant> = None;
    loop {
        if crate::frame_reset::in_play() {
            let at = *since.get_or_insert_with(Instant::now);
            if at.elapsed() >= wait {
                break;
            }
        } else {
            since = None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let count = windows.len();
    for (k, w) in windows.into_iter().enumerate() {
        let (seen, skipped, dropped) = take_counts();
        if k > 0 {
            tracing::info!(
                "ablation: window {k} ended: {seen} calls of the phases off, {skipped} skipped, {dropped} draws, dispatches \
                 and indirect executions dropped"
            );
        }
        let n = k + 1;
        match w {
            None => {
                apply(Set::default(), Set::default());
                set_now(Some(format!("window {n}, baseline")));
                tracing::info!("ablation: baseline (nothing skipped) from here (window {n} of {count})");
            }
            Some(i) => {
                let group = &groups[i];
                let (calls, gpu) = match skip {
                    Skip::Gpu => (Set::default(), Set::of(group)),
                    Skip::Call => {
                        let (refused, called): (Vec<u32>, Vec<u32>) = group.iter().partition(|id| CALL_REFUSED.contains(id));
                        for &id in &refused {
                            tracing::warn!("ablation: {} is not skipped as a call; only its card work is dropped", phase_name(id));
                        }
                        (Set::of(&called), Set::of(&refused))
                    }
                };
                apply(calls, gpu);
                let plural = if group.len() > 1 { "phases" } else { "phase" };
                // "22: cascade shadows", "23: cascade shadows 0 + 24: cascade shadows 1".
                let shown = group
                    .iter()
                    .map(|&id| phase_name(id).trim_start_matches("phase ").to_owned())
                    .collect::<Vec<_>>()
                    .join(" + ");
                set_now(Some(format!("window {n}, skipping {plural} {shown} ({how})")));
                tracing::info!("ablation: skipping {plural} {shown} from here (window {n} of {count}, {how})");
            }
        }
        std::thread::sleep(window);
    }
    let (seen, skipped, dropped) = take_counts();
    tracing::info!(
        "ablation: window {count} ended: {seen} calls of the phases off, {skipped} skipped, {dropped} draws, dispatches and \
         indirect executions dropped"
    );
    apply(Set::default(), Set::default());
    set_now(Some("cycle done, baseline".to_owned()));
    tracing::info!("ablation: cycle done; baseline (nothing skipped) from here");
}

/// For the frame line and the GPU ranking's block: "" with no switch set,
/// else "; ablation: <window>, <seconds> s in" (seconds since its switch:
/// a block of the last s seconds is all of one window when s is less).
pub fn tag() -> String {
    if !ON.load(Relaxed) {
        return String::new();
    }
    match &*NOW.lock().unwrap_or_else(|e| e.into_inner()) {
        Some((text, at)) => format!("; ablation: {text}, {:.1} s in", at.elapsed().as_secs_f64()),
        None => String::new(),
    }
}

/// What the phase hook keeps while a phase runs: this thread's drop flag
/// before it, put back at the end.
#[must_use]
pub struct Entered(Option<bool>);

impl Drop for Entered {
    fn drop(&mut self) {
        if let Some(before) = self.0 {
            DROP.set(before);
        }
    }
}

/// At the title's call of phase `id`: `None` to not call it, else what
/// to keep until it returns (its card work is dropped meanwhile if the
/// phase, or the phase around it on this thread, is off).
#[inline]
pub fn enter(id: u32) -> Option<Entered> {
    if !ON.load(Relaxed) {
        return Some(Entered(None));
    }
    if CALLS.has(id) {
        SEEN.fetch_add(1, Relaxed);
        SKIPPED.fetch_add(1, Relaxed);
        return None;
    }
    let off = GPU.has(id);
    if off {
        SEEN.fetch_add(1, Relaxed);
    }
    let before = DROP.get();
    DROP.set(before || off);
    Some(Entered(Some(before)))
}

/// Whether a draw, dispatch or indirect execution the title records now on
/// this thread is dropped (counted).
#[inline]
pub(crate) fn dropping() -> bool {
    if !DROP_ON.load(Relaxed) {
        return false;
    }
    let drop = DROP.get();
    if drop {
        DROPPED.fetch_add(1, Relaxed);
    }
    drop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let (g, bad) = parse_list("1, 22;35 23+24+25+26 ,,");
        assert_eq!(g, vec![vec![1], vec![22], vec![35], vec![23, 24, 25, 26]]);
        assert!(bad.is_empty());
        let (g, bad) = parse_list("7,x,300,9+9+y");
        assert_eq!(g, vec![vec![7], vec![9]]);
        assert_eq!(bad, vec!["x", "300", "y"]);
        assert!(parse_list("").0.is_empty());
        let (g, _) = parse_list(DEFAULT_CYCLE);
        assert_eq!(g.len(), 15);
        assert!(g.iter().all(|g| g.len() == 1));
    }

    #[test]
    fn sets() {
        let s = Set::of(&[0, 63, 64, 255, 256]);
        assert!(s.has(0) && s.has(63) && s.has(64) && s.has(255));
        assert!(!s.has(1) && !s.has(256) && !s.has(1000));
        assert!(Set::default().is_empty());
        assert_eq!(Set::of(&[1]).union(Set::of(&[2])), Set::of(&[1, 2]));
    }

    #[test]
    fn windows() {
        assert_eq!(schedule(0), vec![None]);
        assert_eq!(schedule(3), vec![None, Some(0), None, Some(1), None, Some(2), None]);
        let w = schedule(15);
        assert_eq!(w.len(), 31);
        // Every candidate between two baselines.
        for (k, x) in w.iter().enumerate() {
            if x.is_some() {
                assert!(w[k - 1].is_none() && w[k + 1].is_none());
            }
        }
    }

    #[test]
    fn off_costs_nothing_and_drops_nothing() {
        // No switch set in the test run: every phase runs, nothing dropped.
        assert!(enter(1).is_some());
        assert!(!dropping());
        assert_eq!(tag(), "");
    }

    #[test]
    fn nesting_keeps_the_outer_drop() {
        GPU.store(Set::of(&[5]));
        // As `enter` does with the switches on, without touching `ON`
        // (other tests read it).
        let enter_on = |id: u32| {
            let before = DROP.get();
            DROP.set(before || GPU.has(id));
            Entered(Some(before))
        };
        {
            let _outer = enter_on(5);
            assert!(DROP.get());
            {
                let _inner = enter_on(6);
                assert!(DROP.get());
            }
            assert!(DROP.get());
        }
        assert!(!DROP.get());
        {
            let _other = enter_on(6);
            assert!(!DROP.get());
        }
        GPU.store(Set::default());
    }
}
