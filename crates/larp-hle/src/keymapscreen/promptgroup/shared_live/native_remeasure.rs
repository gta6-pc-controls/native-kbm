//! Bounded permission to check a *current* native post-layout callback
//! after resetting an old group. Ticket values only compare identities; no
//! timer, stored-object dereference or callback is installed by this module.
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_millis(350);
const MAX: usize = 24;

#[derive(Default)]
pub(super) struct Windows(Vec<Ticket>);
struct Ticket { group: usize, owner: usize, armed: Instant }

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Progress { Wait, End }

pub(super) fn admit_callback(flags: u32, checked_retry: bool) -> bool {
    flags != 0 || checked_retry
}

impl Windows {
    fn fresh(t: &Ticket, now: Instant) -> bool {
        now.checked_duration_since(t.armed).is_some_and(|age| age < WINDOW)
    }

    pub(super) fn prune(&mut self, now: Instant) {
        self.0.retain(|t| Self::fresh(t, now));
    }

    pub(super) fn any(&self) -> bool { !self.0.is_empty() }

    pub(super) fn arm(&mut self, group: usize, owner: usize, now: Instant) {
        self.prune(now);
        if let Some(t) = self.0.iter().find(|t| t.group == group) {
            if t.owner == owner { return; } // never refresh an existing window
            self.finish(group, Progress::End);
        }
        if group != 0 && owner != 0 && self.0.len() < MAX {
            self.0.push(Ticket { group, owner, armed: now });
        }
    }

    pub(super) fn allows(&self, group: usize, owner: usize, now: Instant) -> bool {
        self.0.iter().any(|t| t.group == group && t.owner == owner && Self::fresh(t, now))
    }

    pub(super) fn finish(&mut self, group: usize, progress: Progress) {
        if progress == Progress::End { self.0.retain(|t| t.group != group); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_reopens_current_clean_zero_flag_callback_that_old_gate_ignores() {
        let mut w = Windows::default();
        let start = Instant::now();
        let (g, owner) = (7, 62);
        assert!(!admit_callback(0, false)); // P5 flags==0 gate
        assert!(!admit_callback(0, w.allows(g, owner, start)));
        w.arm(g, owner, start);
        assert!(admit_callback(0, w.allows(g, owner, start)));
        assert!(!admit_callback(0, w.allows(g, owner + 1, start)));
        assert!(!admit_callback(0, w.allows(g + 1, owner, start)));
        assert!(admit_callback(1, false)); // always keep original nonzero path
        w.finish(g, Progress::Wait); // dirty/arranging callback, still pending
        assert!(w.allows(g, owner, start + Duration::from_millis(250)));
        w.finish(g, Progress::End);
        assert!(!w.allows(g, owner, start + Duration::from_millis(250)));
    }

    #[test]
    fn repetitive_wait_and_duplicate_registration_never_extend_deadline() {
        let mut w = Windows::default();
        let t = Instant::now();
        w.arm(1, 2, t);
        for ms in [100, 150, 300, 349] {
            let at = t + Duration::from_millis(ms);
            w.arm(1, 2, at);
            w.finish(1, Progress::Wait);
            assert!(w.allows(1, 2, at));
        }
        let deadline = t + WINDOW;
        assert!(!w.allows(1, 2, deadline));
        w.prune(deadline);
        assert!(!w.any());
    }

    #[test]
    fn capacity_refuses_new_retry_without_evicting_a_live_ticket() {
        let mut w = Windows::default();
        let t = Instant::now();
        for g in 1..=MAX { w.arm(g, 1001, t); }
        w.arm(MAX + 1, 1001, t);
        assert!((1..=MAX).all(|g| w.allows(g, 1001, t)));
        assert!(!w.allows(MAX + 1, 1001, t));
        w.arm(MAX, 2001, t);
        assert!(w.allows(MAX, 2001, t));
        assert!(!w.allows(MAX, 1001, t));
    }
}
