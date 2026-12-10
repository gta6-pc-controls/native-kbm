//! The GPU ranking (`LARP_GPU_RANK=1`, off by default): where the card's
//! time goes in a frame, by the title's named passes, so the costliest one
//! can be compared with the same pass in RDR2 PC and taken to its way.
//!
//! The title records no PIX events or markers (the command ranking counts
//! none of `list.BeginEvent`, `SetMarker`, `InsertGpuMarkerX` in the
//! city). Its passes are its render phases instead: each is recorded inside
//! `frame_render_phase_invoke(phase)` on the thread that records it, and the
//! hook there (`apps/larp` `hooks::render_phases`, placed with the ranking
//! on) names the scope of everything recorded meanwhile ([`super::title_phase`]:
//! `phase 35: g-buffer`; a phase inside another is `outer > inner`). The
//! names are the hooks table's (`larp_game` `RenderPhases::names`), the
//! number is the title's: both stable.
//!
//! Timestamps (the machinery of the card's zones, `super`): each host list
//! takes one at its start and close, one where the title's render phase on
//! the recording thread changes, and one where the kind of work changes
//! (draws into another set of targets, dispatches of another program, the
//! layer's own work; [`super::mark`], [`super::phase_edge`]). Each list has
//! its own query heap and mapped read-back buffer; its close resolves them
//! into the buffer, and they are read when the list's flight lands (the
//! thread that lands flights, after the fence says the list ran). Nothing
//! waits for them and nothing is read twice: a host list is opened again
//! only after its submission finished, which is after its landing. So
//! there is no ring to wrap.
//!
//! Each stretch between two timestamps goes to the scope (render phase
//! path) of the mark that began it, with the title calls of each kind
//! ([`super::Work`]) recorded in it, counted as each call returns. A
//! phase's own time is its stretches outside the phases inside it; its time
//! with them adds theirs ([`rows`]). Work under no phase is ranked by what
//! it is (the mark's name: the layer's own work, a list's start, a set of
//! targets, a program).
//!
//! Every ~5 s (with the frame line), one block ([`report`]): the busy and
//! idle time of the card a frame (both queues' lists put on one time line
//! by each queue's clock calibration), the gaps on the graphics queue by
//! how the next list came to it (a submission not yet sent: the card waits
//! for the CPU), coverage and the ranking's own cost, then the top
//! [`TOP`] scopes.

use super::{Gaps, Mark, PATH_SEPARATOR, PROBE_EVERY, READ_BACKS, SENT_LATE_MS, Sum, WORK, WORK_NAMES, between};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Rows in the ranking.
pub(super) const TOP: usize = 25;

/// The ranking's own counts ([`RANK_OWN`]): timestamps taken, ns the
/// recording threads spent taking them (marks and closes), lists closed
/// with timestamps, lists landed, ns the landing thread spent summing.
pub(super) const OWN_STAMPS: usize = 0;
pub(super) const OWN_RECORD_NS: usize = 1;
pub(super) const OWN_CLOSED: usize = 2;
pub(super) const OWN_LANDED: usize = 3;
pub(super) const OWN_LAND_NS: usize = 4;
pub(super) static RANK_OWN: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The title's PIX events and markers, on lists and on queues
/// ([`super::title_event`]).
pub(super) static TITLE_EVENTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Render phases entered ([`super::title_phase`]).
pub(super) static PHASES_ENTERED: AtomicU64 = AtomicU64::new(0);

/// Frames presented since the last block, and when the first of them was.
static FRAMES: AtomicU64 = AtomicU64::new(0);
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

/// At each frame presented.
pub(super) fn rank_frame() {
    if FRAMES.fetch_add(1, Ordering::Relaxed) == 0 {
        SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
    }
}

/// Stretches of one scope or one kind of work: their ticks, how many,
/// the longest, and the title calls of each [`super::Work`] in them.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Agg {
    pub(super) ticks: u64,
    pub(super) stretches: u64,
    pub(super) longest: u64,
    pub(super) work: [u64; WORK],
}

impl Agg {
    fn add(&mut self, ticks: u64, work: [u32; WORK]) {
        self.ticks += ticks;
        self.stretches += 1;
        self.longest = self.longest.max(ticks);
        for (sum, n) in self.work.iter_mut().zip(work) {
            *sum += u64::from(n);
        }
    }

    fn merge(&mut self, other: &Agg) {
        self.ticks += other.ticks;
        self.stretches += other.stretches;
        self.longest = self.longest.max(other.longest);
        for (sum, n) in self.work.iter_mut().zip(other.work) {
            *sum += n;
        }
    }
}

/// One scope's stretches on one queue: all of them, and by the name of
/// the mark that began each.
#[derive(Default)]
pub(super) struct ScopeAgg {
    pub(super) scope: Option<&'static str>,
    pub(super) total: Agg,
    pub(super) by_name: HashMap<String, Agg>,
}

/// [`ScopeAgg`]s by their scope's text address (0: none), per host queue,
/// since the last block.
static RANKED: [Mutex<Option<HashMap<usize, ScopeAgg>>>; 2] = [const { Mutex::new(None) }; 2];

/// A landed list's stretches: for mark `k`, its ticks (timestamp `k + 1`
/// less timestamp `k`) and the title calls recorded from it to the next
/// mark (or the close, whose counts are `work_end`). `t` holds a timestamp
/// for each mark and the close's.
pub(super) fn stretches<'a>(
    marks: &'a [Mark],
    work_end: [u32; WORK],
    t: &'a [u64],
) -> impl Iterator<Item = (&'a Mark, u64, [u32; WORK])> + 'a {
    marks.iter().enumerate().map(move |(k, mark)| {
        let next = marks.get(k + 1).map_or(work_end, |m| m.work);
        let work = std::array::from_fn(|i| next[i].wrapping_sub(mark.work[i]));
        (mark, t[k + 1].saturating_sub(t[k]), work)
    })
}

/// Adds a landed list's stretches on host queue `queue` to the ranking.
pub(super) fn rank_sum(queue: usize, marks: &[Mark], work_end: [u32; WORK], t: &[u64]) {
    let mut ranked = RANKED[queue].lock().unwrap_or_else(|e| e.into_inner());
    add_stretches(ranked.get_or_insert_with(Default::default), marks, work_end, t);
}

fn add_stretches(ranked: &mut HashMap<usize, ScopeAgg>, marks: &[Mark], work_end: [u32; WORK], t: &[u64]) {
    for (mark, ticks, work) in stretches(marks, work_end, t) {
        let scope = ranked
            .entry(mark.scope.map_or(0, |s| s.as_ptr() as usize))
            .or_insert_with(|| ScopeAgg { scope: mark.scope, ..Default::default() });
        scope.total.add(ticks, work);
        match scope.by_name.get_mut(mark.name.as_ref()) {
            Some(agg) => agg.add(ticks, work),
            None => scope.by_name.entry(mark.name.as_ref().to_owned()).or_default().add(ticks, work),
        }
    }
}

/// A row of the ranking: a render phase (its path) or, under none, a kind
/// of work, on one queue. `own`: its stretches; `with_inside` its ticks
/// with the phases inside it; `by_name` its stretches by kind of work.
#[derive(Default, Debug)]
pub(super) struct Row {
    pub(super) name: String,
    pub(super) queue: usize,
    pub(super) own: Agg,
    pub(super) with_inside: u64,
    pub(super) by_name: HashMap<String, Agg>,
}

impl Row {
    /// The kind of work with the most ticks in the row.
    fn heaviest(&self) -> Option<(&str, &Agg)> {
        self.by_name
            .iter()
            .max_by(|a, b| a.1.ticks.cmp(&b.1.ticks).then_with(|| b.0.cmp(a.0)))
            .map(|(n, a)| (n.as_str(), a))
    }
}

/// What a row under no render phase is named by: its kind of work.
pub(super) const NO_PHASE: &str = "no phase: ";

/// The rows of the ranking from each queue's scopes, heaviest own time
/// first. Scopes of one text are one row (their addresses may differ); a
/// phase gets its stretches as its own and, with every phase it is inside
/// (each prefix of its path), as theirs with the phases inside them; a
/// path's prefix with no stretches of its own is a row of its own all the
/// same.
pub(super) fn rows(queues: [Vec<&ScopeAgg>; 2]) -> Vec<Row> {
    let mut rows: HashMap<(usize, String), Row> = HashMap::new();
    let tag = |queue: usize| if queue == 1 { " (compute queue)" } else { "" };
    for (queue, scopes) in queues.iter().enumerate() {
        for scope in scopes {
            match scope.scope {
                Some(path) => {
                    let row = rows.entry((queue, path.to_owned())).or_default();
                    row.own.merge(&scope.total);
                    for (name, agg) in &scope.by_name {
                        row.by_name.entry(name.clone()).or_default().merge(agg);
                    }
                    // Its time with what is inside, for it and each phase
                    // it is inside.
                    let mut at = 0;
                    loop {
                        let end = path[at..].find(PATH_SEPARATOR).map(|i| at + i);
                        let prefix = &path[..end.unwrap_or(path.len())];
                        rows.entry((queue, prefix.to_owned())).or_default().with_inside += scope.total.ticks;
                        match end {
                            Some(end) => at = end + PATH_SEPARATOR.len(),
                            None => break,
                        }
                    }
                }
                None => {
                    for (name, agg) in &scope.by_name {
                        let row = rows.entry((queue, format!("{NO_PHASE}{name}"))).or_default();
                        row.own.merge(agg);
                        row.with_inside += agg.ticks;
                        row.by_name.entry(name.clone()).or_default().merge(agg);
                    }
                }
            }
        }
    }
    let mut rows: Vec<Row> = rows
        .into_iter()
        .map(|((queue, name), mut row)| {
            row.name = format!("{name}{}", tag(queue));
            row.queue = queue;
            row
        })
        .collect();
    rows.sort_by(|a, b| {
        b.own.ticks.cmp(&a.own.ticks).then(b.with_inside.cmp(&a.with_inside)).then_with(|| a.name.cmp(&b.name))
    });
    rows
}

/// The time the intervals cover together (each `(start, end)`, any order,
/// overlapping or not), and the first start and last end.
pub(super) fn covered(intervals: &mut [(i128, i128)]) -> (i128, i128, i128) {
    intervals.sort_unstable();
    let (mut busy, mut first, mut last) = (0, i128::MAX, i128::MIN);
    let mut open: Option<(i128, i128)> = None;
    for &(start, end) in intervals.iter() {
        let end = end.max(start);
        first = first.min(start);
        last = last.max(end);
        open = match open {
            Some((s, e)) if start <= e => Some((s, e.max(end))),
            Some((s, e)) => {
                busy += e - s;
                Some((start, end))
            }
            None => Some((start, end)),
        };
    }
    if let Some((s, e)) = open {
        busy += e - s;
    }
    if first > last {
        (0, 0, 0)
    } else {
        (busy, first, last)
    }
}

/// The card's busy and idle ms a frame over `frames` frames, from the
/// landed lists' `(start, end)` in ns on one time line: busy is the time
/// they cover together, idle the rest of the time from the first start to
/// the last end.
pub(super) fn busy_idle_ms(lists: &mut [(i128, i128)], frames: f64) -> (f64, f64) {
    let (busy, first, last) = covered(lists);
    let frames = frames.max(1.0);
    (busy as f64 / 1e6 / frames, (last - first - busy).max(0) as f64 / 1e6 / frames)
}

/// A queue's timestamp `t` in ns on the CPU's performance counter's time
/// line, by the queue's calibration `(card, cpu)` read together, its ticks a
/// second `hz` and the counter's `qpc_hz`.
pub(super) fn on_cpu_line(t: u64, (card, cpu): (u64, u64), hz: u64, qpc_hz: u64) -> i128 {
    let cpu_ns = i128::from(cpu) * 1_000_000_000 / i128::from(qpc_hz.max(1));
    cpu_ns + (i128::from(t) - i128::from(card)) * 1_000_000_000 / i128::from(hz.max(1))
}

/// The performance counter's ticks a second.
fn qpc_hz() -> u64 {
    let mut hz = 0i64;
    // SAFETY: writes the frequency into `hz`.
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut hz) };
    hz.max(0) as u64
}

/// The block, every ~5 s (with the frame line).
pub(super) fn report() {
    let frames = FRAMES.swap(0, Ordering::Relaxed);
    let now = Instant::now();
    let since = SINCE.lock().unwrap_or_else(|e| e.into_inner()).replace(now);
    let scopes: [Option<HashMap<usize, ScopeAgg>>; 2] =
        [0, 1].map(|q| RANKED[q].lock().unwrap_or_else(|e| e.into_inner()).take());
    let own: [u64; 5] = std::array::from_fn(|i| RANK_OWN[i].swap(0, Ordering::Relaxed));
    let events = [0, 1].map(|i| TITLE_EVENTS[i].swap(0, Ordering::Relaxed));
    let phases = PHASES_ENTERED.swap(0, Ordering::Relaxed);
    let full = super::FULL.swap(0, Ordering::Relaxed);
    let Some(host) = crate::host::host_if_initialized() else {
        return;
    };
    let (Some(since), true) = (since, frames > 0) else {
        return;
    };
    let secs = now.saturating_duration_since(since).as_secs_f64();
    let n = frames as f64;
    let qpc = qpc_hz();
    // Per queue: the clock's calibration, its ms a tick, its lists and the
    // time between them.
    let mut ms_tick = [0.0f64; 2];
    let mut lists: Vec<(i128, i128)> = Vec::new();
    let mut busy_queue = [0.0f64; 2];
    let mut gaps: [Option<Gaps>; 2] = [None, None];
    let mut read_back = [0.0f64; 2];
    let mut read = [Sum::default(); 2];
    for queue in 0..2 {
        let calibration = host.queue_calibration(queue).filter(|c| c.2 != 0);
        let mut mine = Vec::new();
        let late = calibration.map_or(0, |c| c.2 * SENT_LATE_MS / 1000);
        let g = between(queue, late, Some(&mut mine));
        read[queue] = std::mem::take(&mut *READ_BACKS[queue].lock().unwrap_or_else(|e| e.into_inner()));
        let Some((card, cpu, hz)) = calibration else {
            continue;
        };
        ms_tick[queue] = 1e3 / hz as f64;
        read_back[queue] = read[queue].ticks as f64 * PROBE_EVERY as f64 * ms_tick[queue];
        let mut on_line: Vec<(i128, i128)> =
            mine.iter().map(|&(s, e)| (on_cpu_line(s, (card, cpu), hz, qpc), on_cpu_line(e, (card, cpu), hz, qpc))).collect();
        busy_queue[queue] = covered(&mut on_line.clone()).0 as f64 / 1e6;
        lists.append(&mut on_line);
        gaps[queue] = Some(g);
    }
    let (busy_ms, idle_ms) = busy_idle_ms(&mut lists, n);
    let rows = rows([0, 1].map(|q| scopes[q].as_ref().map(|s| s.values().collect()).unwrap_or_default()));
    let ms = |row: &Row, ticks: u64| ticks as f64 * ms_tick[row.queue] / n;
    let timed: f64 = rows.iter().map(|r| ms(r, r.own.ticks)).sum();
    let unphased: f64 = rows.iter().filter(|r| r.name.starts_with(NO_PHASE)).map(|r| ms(r, r.own.ticks)).sum();
    let gap_text = |queue: usize| -> String {
        let Some(g) = gaps[queue].as_ref() else {
            return "not read (no clock calibration)".to_owned();
        };
        let t = |s: Sum| s.ticks as f64 * ms_tick[queue] / n;
        let k = |s: Sum| s.stretches as f64 / n;
        let mut behind: Vec<String> = (0..8)
            .filter(|&b| g.sent_behind[b].ticks > 0)
            .map(|b| {
                let (s, late, lead) = (g.sent_behind[b], g.sent_late[b], g.sent_lead[b]);
                format!(
                    "{} {:.2} in {:.1} (of them {:.2} in {:.1} sent under {SENT_LATE_MS} ms before the list ahead ended \
                     or after; the others sent {:.2} ms ahead on average)",
                    super::behind_name(b as u8),
                    t(s),
                    k(s),
                    t(late),
                    k(late),
                    lead.ticks as f64 * ms_tick[queue] / lead.stretches.max(1) as f64,
                )
            })
            .collect();
        behind.sort();
        // Each landed list's read-back of its timestamps is behind its
        // last one: in the time to the next list.
        let read_each =
            if read[queue].stretches > 0 { read[queue].ticks as f64 / read[queue].stretches as f64 } else { 0.0 };
        let by_nth: Vec<String> = g
            .by_nth
            .iter()
            .enumerate()
            .filter(|(_, (a, b))| a.ticks + b.ticks > 0)
            .map(|(i, (a, b))| {
                let place = if i + 1 == super::NTH_PLACES { format!("#{i}+") } else { format!("#{i}") };
                format!("{place} {:.2}+{:.2} in {:.1}", t(*a), t(*b), (a.stretches.max(b.stretches)) as f64 / n)
            })
            .collect();
        format!(
            "{:.2} ms in all: {:.2} in {:.1} before a submission was sent (the card waits for the CPU: {:.2} before the \
             title called ExecuteCommandLists, {:.2} from that call to the layer's send, {:.2} not told apart; of all of \
             it {:.2} in {:.1} before a frame's first submission, {:.2} of that before the title's call, {:.2} after; \
             by the title's call of the frame it came from, before+after the call: {}), \
             {:.2} sent and not begun ({}), {:.2} in {:.1} between lists of one submission (about {:.2} of it the \
             ranking's own read-backs), {:.2} not told apart",
            t(g.all),
            t(g.unsent),
            k(g.unsent),
            t(g.unsent_title),
            t(g.unsent_layer),
            t(g.unsent_untold),
            t(g.frame_start),
            k(g.frame_start),
            t(g.frame_start_title),
            t(g.frame_start_layer),
            if by_nth.is_empty() { "none".to_owned() } else { by_nth.join(", ") },
            t(g.sent),
            if behind.is_empty() { "none".to_owned() } else { behind.join("; ") },
            t(g.inside),
            k(g.inside),
            read_each * g.inside.stretches as f64 * ms_tick[queue] / n,
            t(g.unknown),
        )
    };
    // (Before the A/B's side changes: the heap pass's line says the
    // window that ended.)
    let heap_async = crate::draw::heap_pass_async();
    let ab = super::ab_window_ended()
        .map_or_else(String::new, |side| format!("; A/B ({}={}) window {side}", super::AB_SWITCH, super::ab_name()))
        + &crate::ablation::tag();
    tracing::info!(
        "gpu ranking ({}={}, per frame{ab}): {secs:.1} s, {frames} frames, {:.1} fps; CPU frame {:.2} ms; GPU busy {busy_ms:.2} \
         ms (graphics queue {:.2}, compute queue {:.2}; both queues' lists on one time line), GPU idle {idle_ms:.2} ms (no \
         timed list running); graphics queue gaps {}; compute queue gaps {}; card work timed {timed:.2} ms ({:.2} under \
         a render phase, {unphased:.2} under none; the rows' % are of it)",
        super::RANK_SWITCH,
        if super::mode() & super::M_RANK_FINE != 0 { "1" } else { "lists" },
        n / secs.max(1e-9),
        secs * 1e3 / n,
        busy_queue[0] / n,
        busy_queue[1] / n,
        gap_text(0),
        gap_text(1),
        timed - unphased,
    );
    let per = |x: u64| x as f64 / n;
    tracing::info!(
        "gpu ranking coverage and cost (per frame): {:.0} timestamps; {:.1} lists closed with timestamps, {:.1} landed \
         (not timed: lists of submissions waited for at once, the copy queue's, frame generation's); {:.1} marks not \
         taken (list full, their work is in the list's last stretch); render phases entered {:.1} (0: the phase hook is \
         not placed, all work is under no phase); title PIX events {:.1} on lists, {:.1} on queues (not timed by name); \
         own cost: {:.3} ms CPU on the recording threads, {:.3} ms CPU on the landing thread, the lists' read-backs of \
         their timestamps {:.3} ms on the graphics queue and {:.3} on the compute queue (1 in {PROBE_EVERY} measured, \
         scaled); the timestamps' own card time: GPU busy here less GPU busy with {}=lists",
        per(own[OWN_STAMPS]),
        per(own[OWN_CLOSED]),
        per(own[OWN_LANDED]),
        per(full),
        per(phases),
        per(events[0]),
        per(events[1]),
        own[OWN_RECORD_NS] as f64 / 1e6 / n,
        own[OWN_LAND_NS] as f64 / 1e6 / n,
        read_back[0] / n,
        read_back[1] / n,
        super::RANK_SWITCH,
    );
    super::cpupath::report(n);
    crate::draw::heap_async_line(n, heap_async);
    for (i, row) in rows.iter().take(TOP).enumerate() {
        let own_ms = ms(row, row.own.ticks);
        let work: Vec<String> =
            WORK_NAMES.iter().zip(row.own.work).map(|(name, k)| format!("{:.1} {name}", k as f64 / n)).collect();
        let heaviest = row
            .heaviest()
            .map_or_else(String::new, |(name, agg)| format!("; heaviest inside: {name} {:.3} ms", ms(row, agg.ticks)));
        tracing::info!(
            "gpu ranking {:2}. {}: {own_ms:.3} ms ({:.1}%), {:.3} ms with the phases inside; {}; {:.1} stretches, the \
             longest {:.3} ms{heaviest}",
            i + 1,
            row.name,
            100.0 * own_ms / timed.max(1e-9),
            ms(row, row.with_inside),
            work.join(", "),
            row.own.stretches as f64 / n,
            row.own.longest as f64 * ms_tick[row.queue],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;

    fn mark(scope: Option<&'static str>, name: &'static str, work: [u32; WORK]) -> Mark {
        Mark { scope, name: Cow::Borrowed(name), work }
    }

    #[test]
    fn a_stretch_runs_from_its_mark_to_the_next_with_the_calls_recorded_between() {
        let marks = [
            mark(None, "list start", [0, 0, 0, 0, 0]),
            mark(Some("phase 35: g-buffer"), "draws", [0, 0, 0, 2, 1]),
            mark(Some("phase 1: lighting"), "cs 1", [40, 0, 3, 5, 1]),
        ];
        let t = [100, 110, 410, 1000];
        let got: Vec<(u64, [u32; WORK])> = stretches(&marks, [40, 7, 3, 6, 2], &t).map(|(_, ticks, w)| (ticks, w)).collect();
        assert_eq!(got, vec![(10, [0, 0, 0, 2, 1]), (300, [40, 0, 3, 3, 0]), (590, [0, 7, 0, 1, 1])]);
    }

    #[test]
    fn counts_that_wrapped_still_give_the_calls_between() {
        let marks = [mark(None, "a", [u32::MAX - 1, 0, 0, 0, 0])];
        let got: Vec<[u32; WORK]> = stretches(&marks, [2, 0, 0, 0, 0], &[5, 9]).map(|(_, _, w)| w).collect();
        assert_eq!(got, vec![[4, 0, 0, 0, 0]]);
    }

    #[test]
    fn timestamps_out_of_order_give_an_empty_stretch_not_a_huge_one() {
        let marks = [mark(None, "a", [0; WORK])];
        let got: Vec<u64> = stretches(&marks, [0; WORK], &[9, 5]).map(|(_, ticks, _)| ticks).collect();
        assert_eq!(got, vec![0]);
    }

    /// Leaked once per test run: scopes are told apart by address, as the
    /// hook's are.
    fn path(text: &str) -> &'static str {
        Box::leak(text.to_owned().into_boxed_str())
    }

    #[test]
    fn nested_phases_have_their_own_time_and_their_time_with_what_is_inside() {
        let scene = path("phase 10: scene");
        let gbuffer = path("phase 10: scene > phase 35: g-buffer");
        let hair = path("phase 10: scene > phase 35: g-buffer > phase 79: g-buffer, hair");
        let mut ranked = HashMap::new();
        add_stretches(
            &mut ranked,
            &[
                mark(Some(scene), "list start", [0; WORK]),
                mark(Some(gbuffer), "draws 1920x1080", [0; WORK]),
                mark(Some(hair), "draws 1920x1080", [5, 0, 0, 0, 0]),
                mark(Some(gbuffer), "cs ab", [9, 0, 0, 0, 0]),
                mark(None, "layer: texture uploads", [9, 1, 0, 0, 0]),
            ],
            [9, 1, 0, 1, 0],
            &[0, 10, 110, 130, 160, 170],
        );
        let rows = rows([ranked.values().collect(), Vec::new()]);
        let get = |name: &str| rows.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("{name}: {rows:?}"));
        let (s, g, h) = (get(scene), get(gbuffer), get(hair));
        assert_eq!((s.own.ticks, s.with_inside), (10, 160));
        assert_eq!((g.own.ticks, g.with_inside), (130, 150));
        assert_eq!((h.own.ticks, h.with_inside), (20, 20));
        assert_eq!((g.own.stretches, g.own.work), (2, [5, 1, 0, 0, 0]));
        assert_eq!(g.heaviest().map(|(n, a)| (n, a.ticks)), Some(("draws 1920x1080", 100)));
        let layer = get("no phase: layer: texture uploads");
        assert_eq!((layer.own.ticks, layer.own.work), (10, [0, 0, 0, 1, 0]));
        // Heaviest own time first; own times sum to all the stretches.
        assert_eq!(rows[0].name, gbuffer);
        assert_eq!(rows.iter().map(|r| r.own.ticks).sum::<u64>(), 170);
    }

    #[test]
    fn a_path_prefix_without_stretches_is_a_row_with_its_time_inside_and_queues_are_apart() {
        let outer = path("phase 22: cascade shadows");
        let inner = path("phase 22: cascade shadows > phase 23: cascade shadows 0");
        let same_text = path("phase 22: cascade shadows > phase 23: cascade shadows 0");
        let mut graphics = HashMap::new();
        add_stretches(&mut graphics, &[mark(Some(inner), "depth", [0; WORK])], [3, 0, 0, 0, 0], &[0, 50]);
        add_stretches(&mut graphics, &[mark(Some(same_text), "depth", [0; WORK])], [1, 0, 0, 0, 0], &[0, 25]);
        let mut compute = HashMap::new();
        add_stretches(&mut compute, &[mark(Some(inner), "cs 1", [0; WORK])], [0, 2, 0, 0, 0], &[0, 7]);
        let rows = rows([graphics.values().collect(), compute.values().collect()]);
        let get = |name: &str| rows.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("{name}: {rows:?}"));
        let o = get(outer);
        assert_eq!((o.own.ticks, o.own.stretches, o.with_inside), (0, 0, 75));
        let i = get(inner);
        assert_eq!((i.own.ticks, i.own.stretches, i.own.work[0]), (75, 2, 4));
        let c = get(&format!("{inner} (compute queue)"));
        assert_eq!((c.queue, c.own.ticks, c.own.work[1]), (1, 7, 2));
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn covered_time_merges_overlaps_and_keeps_gaps() {
        let mut lists = vec![(50, 60), (0, 10), (5, 20), (30, 40), (35, 38), (60, 61)];
        assert_eq!(covered(&mut lists), (20 + 10 + 11, 0, 61));
        assert_eq!(covered(&mut []), (0, 0, 0));
        // An end before its start covers nothing past its start.
        assert_eq!(covered(&mut [(10, 5)]), (0, 10, 10));
    }

    #[test]
    fn busy_and_idle_are_per_frame() {
        // 4 frames of 6.5 ms, each with 0.05 ms of lists at its start: the
        // field run's menu (its first block printed the window's sums).
        let frame = 6_500_000i128;
        let mut lists: Vec<(i128, i128)> = (0..4).map(|k| (k * frame, k * frame + 50_000)).collect();
        let (busy, idle) = busy_idle_ms(&mut lists, 4.0);
        assert!((busy - 0.05).abs() < 1e-9, "{busy}");
        // From the first start to the last end: 3 frames and 0.05 ms.
        assert!((idle - (3.0 * 6.5 - 3.0 * 0.05) / 4.0).abs() < 1e-9, "{idle}");
        assert!(busy + idle <= 6.5);
        assert_eq!(busy_idle_ms(&mut [], 0.0), (0.0, 0.0));
    }

    #[test]
    fn both_queues_timestamps_go_on_one_time_line() {
        // Graphics: 1 GHz, its clock read 5_000 when the counter (10 MHz)
        // read 1_000 (100_000 ns). Compute: 100 MHz, 700 at that moment.
        let qpc = 10_000_000;
        assert_eq!(on_cpu_line(5_000, (5_000, 1_000), 1_000_000_000, qpc), 100_000);
        assert_eq!(on_cpu_line(6_000, (5_000, 1_000), 1_000_000_000, qpc), 101_000);
        assert_eq!(on_cpu_line(710, (700, 1_000), 100_000_000, qpc), 100_100);
        assert_eq!(on_cpu_line(600, (700, 1_000), 100_000_000, qpc), 99_000);
    }

    /// With a D3D12 device and the ranking on (the switch is read once):
    /// `LARP_GPU_RANK=1 <larp-gpu test binary> --ignored --nocapture
    /// a_real_list`. Records copies under one render phase and nothing
    /// under another (nested in the first, then alone) into a real list,
    /// runs it, lands it and checks the ranking's stretches; then measures
    /// what a timestamp costs: the CPU's time per mark, and the card's time
    /// between back-to-back timestamps.
    #[test]
    #[ignore = "requires a D3D12 device and LARP_GPU_RANK=1"]
    fn a_real_list_is_ranked_by_render_phase_with_its_counts_and_a_timestamp_is_measured() {
        use super::super::{OnList, SCOPE, Sending, Work, close_on, landed_on, marked, rank, title_phase, title_records};
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        if !rank() {
            eprintln!("skipped: LARP_GPU_RANK is not 1, so no list takes timestamps for the ranking");
            return;
        }
        let host = crate::host::host().expect("a D3D12 device");
        const BYTES: u64 = 256 << 20;
        let buffer = || -> ID3D12Resource {
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: BYTES,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain object creation.
            unsafe {
                host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
            }
            .expect("a buffer on the card");
            made.expect("a buffer on the card")
        };
        // SAFETY: plain object creation.
        let (allocator, list, fence) = unsafe {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            list.Close().unwrap();
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            (allocator, list, fence)
        };
        let (from, to) = (buffer(), buffer());
        let open = || {
            // SAFETY: the list's last run is over, or it never ran.
            unsafe {
                allocator.Reset().unwrap();
                list.Reset(&allocator, None).unwrap();
            }
        };
        let run = |value: u64| {
            // SAFETY: an open list, closed before it runs; our fence.
            unsafe { list.Close().unwrap() };
            host.run_own(&list, &fence, value).unwrap();
            let until = Instant::now() + std::time::Duration::from_secs(20);
            // SAFETY: our fence.
            while unsafe { fence.GetCompletedValue() } < value {
                assert!(Instant::now() < until, "the list did not run");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let copy = path("test: phase with copies");
        let empty = path("test: phase without work");
        let zones = OnList::default();

        open();
        zones.reset();
        let outer = title_phase(Some(copy));
        marked(&list, &zones, 1, SCOPE.get(), Cow::Borrowed("copies"));
        for _ in 0..4 {
            // SAFETY: an open list and two live buffers of this size.
            unsafe { list.CopyBufferRegion(&to, 0, &from, 0, BYTES) };
            zones.work[Work::Copy as usize].fetch_add(1, Ordering::Relaxed);
        }
        let inside = title_phase(Some(empty));
        assert_eq!(SCOPE.get(), Some("test: phase with copies > test: phase without work"));
        marked(&list, &zones, 3, SCOPE.get(), Cow::Borrowed("nothing, nested"));
        title_records(inside);
        title_records(outer);
        let alone = title_phase(Some(empty));
        marked(&list, &zones, 5, SCOPE.get(), Cow::Borrowed("nothing"));
        title_records(alone);
        assert_eq!(SCOPE.get(), None);
        close_on(&list, &zones);
        run(1);
        landed_on(crate::queues::GRAPHICS, &zones, Sending::default());

        let ranked = RANKED[crate::queues::GRAPHICS].lock().unwrap().take().expect("the list's stretches");
        let get = |text: &str| {
            ranked.values().find(|s| s.scope == Some(text)).unwrap_or_else(|| panic!("no stretches under {text}"))
        };
        let (c, n, e) =
            (get("test: phase with copies"), get("test: phase with copies > test: phase without work"), get("test: phase without work"));
        eprintln!("ticks: copies {}, nested nothing {}, nothing {}", c.total.ticks, n.total.ticks, e.total.ticks);
        assert_eq!((c.total.stretches, c.total.work[Work::Copy as usize]), (1, 4));
        assert_eq!((n.total.work, e.total.work), ([0; WORK], [0; WORK]));
        assert!(c.total.ticks > 0);
        assert!(n.total.ticks < c.total.ticks / 100 && e.total.ticks < c.total.ticks / 100);
        let rows = rows([ranked.values().collect(), Vec::new()]);
        assert_eq!(rows[0].name, "test: phase with copies");
        assert_eq!(rows[0].with_inside, c.total.ticks + n.total.ticks);

        // What a timestamp costs: 1000 marks back to back in one list.
        const MARKS: u64 = 1000;
        open();
        zones.reset();
        let started = Instant::now();
        for k in 0..MARKS {
            marked(&list, &zones, 2 * k + 1, None, Cow::Borrowed("back to back"));
        }
        let cpu_ns = started.elapsed().as_nanos() as u64 / MARKS;
        close_on(&list, &zones);
        run(2);
        landed_on(crate::queues::GRAPHICS, &zones, Sending::default());
        let ranked = RANKED[crate::queues::GRAPHICS].lock().unwrap().take().expect("the marks' stretches");
        let back = &ranked[&0].by_name["back to back"];
        let hz = host.queue_clock(crate::queues::GRAPHICS).expect("the queue's clock").1;
        let gpu_ns = back.ticks as f64 * 1e9 / hz as f64 / back.stretches as f64;
        eprintln!(
            "a timestamp costs: {cpu_ns} ns of CPU (mark taken, EndQuery recorded); {gpu_ns:.0} ns of card time between \
             back-to-back timestamps ({} stretches, the longest {:.0} ns)",
            back.stretches,
            back.longest as f64 * 1e9 / hz as f64
        );
        assert_eq!(back.stretches, MARKS);
    }

    #[test]
    fn the_idle_time_before_a_send_splits_at_the_title_call() {
        use super::super::unsent_parts;
        // The list ahead ended at 100, the title asked at 130, the layer sent at 180.
        assert_eq!(unsent_parts(100, 130, 180), (30, 50));
        // The title asked while the list ahead still ran: all the layer's.
        assert_eq!(unsent_parts(100, 90, 180), (0, 80));
        // A call read after the send (clock reads race): all the title's.
        assert_eq!(unsent_parts(100, 200, 180), (80, 0));
        // Sent before the list ahead ended: no idle time.
        assert_eq!(unsent_parts(100, 50, 100), (0, 0));
    }

    #[test]
    fn the_ab_word() {
        use super::super::{M_AB_REFLEX, ab_word};
        assert_eq!(ab_word(Some(std::ffi::OsStr::new(" reflex "))), M_AB_REFLEX);
        assert_eq!(ab_word(Some(std::ffi::OsStr::new("copies"))), super::super::M_AB_COPIES);
        assert_eq!(ab_word(Some(std::ffi::OsStr::new("heap"))), super::super::M_AB_HEAP);
        assert_eq!(ab_word(Some(std::ffi::OsStr::new("1"))), 0);
        assert_eq!(ab_word(None), 0);
    }

    #[test]
    fn the_switch_words() {
        use super::super::{M_RANK, M_RANK_FINE, rank_word};
        let w = |s: &str| rank_word(Some(std::ffi::OsStr::new(s)));
        assert_eq!(w("1"), M_RANK | M_RANK_FINE);
        assert_eq!(w(" 1 "), M_RANK | M_RANK_FINE);
        assert_eq!(w("lists"), M_RANK);
        for off in ["0", "", "yes", "2"] {
            assert_eq!(w(off), 0, "{off:?}");
        }
        assert_eq!(rank_word(None), 0);
    }
}
