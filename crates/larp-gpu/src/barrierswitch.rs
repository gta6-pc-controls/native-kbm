//! Switches that take barriers out of the title's barrier calls where they
//! order nothing (`crate::barriers` `title_groups`), off by default, on only
//! for exactly `1` (trimmed), read once and said in the log:
//!
//! - `LARP_BAR_READ_READ=1`: a global barrier (a buffer entry of the title's)
//!   whose accesses before and after are reads alone, and a texture barrier that
//!   keeps the texture's layout with reads alone on both sides. Reads after
//!   reads are no hazard: nothing written before is made visible, and nothing
//!   after writes what the reads before read (D3D12EnhancedBarriers.md: a
//!   barrier is needed for a write before a read, a write before a write, and a
//!   read before a write; and for a layout change, which these do not make).
//!   COMMON (any access) and NO_ACCESS are neither, and are kept.
//! - `LARP_BAR_DEDUPE=1`: a global barrier equal to one before it in the same
//!   call (the title's buffer entries become global barriers, and a group of
//!   entries on several buffers with the same syncs and accesses becomes the
//!   same global barrier that many times): one of each is recorded.
//!
//! `LARP_BAR_AB=1`, with the card's ranking on (`LARP_GPU_RANK`): every switch
//! set to 1 is on and off in turns of [`TURN_WINDOWS`] barrier blocks (~20 s),
//! and each turn says where it begins ("gpu ranking barrier switches: …"), so a
//! run of one street measures both.

use std::ffi::OsStr;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU8, AtomicU64};

/// A switch: its variable, its words for the log, its state (0 unread, 1
/// off, 2 on).
struct Switch {
    var: &'static str,
    what: &'static str,
    state: AtomicU8,
}

impl Switch {
    const fn new(var: &'static str, what: &'static str) -> Self {
        Switch { var, what, state: AtomicU8::new(0) }
    }

    /// Set to 1, read once.
    #[inline(always)]
    fn set(&self) -> bool {
        match self.state.load(Relaxed) {
            2 => true,
            1 => false,
            _ => self.read(),
        }
    }

    /// Set, and on in this turn.
    #[inline(always)]
    fn on(&self) -> bool {
        self.set() && turn_on()
    }

    #[cold]
    #[inline(never)]
    fn read(&self) -> bool {
        let on = is_one(std::env::var_os(self.var).as_deref());
        if self.state.compare_exchange(0, if on { 2 } else { 1 }, Relaxed, Relaxed).is_ok() {
            tracing::info!(on, "barrier switch {}: {} ({})", self.var, if on { "on" } else { "off" }, self.what);
        }
        self.state.load(Relaxed) == 2
    }
}

/// On only for exactly `1`, trimmed.
fn is_one(value: Option<&OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim) == Some("1")
}

static AB: Switch = Switch::new(
    "LARP_BAR_AB",
    "the barrier switches set to 1 go on and off in turns of ~20 s of the card's ranking",
);
static READ_READ: Switch = Switch::new(
    "LARP_BAR_READ_READ",
    "global barriers of reads before and after, and texture barriers keeping their layout with reads on both sides, \
     are not recorded",
);
static DEDUPE: Switch = Switch::new(
    "LARP_BAR_DEDUPE",
    "a global barrier equal to one before it in the same call is not recorded again",
);

/// Barrier blocks a turn of `LARP_BAR_AB` lasts.
pub(crate) const TURN_WINDOWS: u64 = 4;

/// Barrier blocks closed so far (`crate::barrierrank`).
static WINDOWS: AtomicU64 = AtomicU64::new(0);

/// Whether the turn running now is an on turn: always without the A/B; with
/// it, odd turns.
fn turn_on() -> bool {
    !AB.set() || turn_of(WINDOWS.load(Relaxed))
}

/// Whether the turn of the `windows`-th block is an on one (odd turns).
fn turn_of(windows: u64) -> bool {
    (windows / TURN_WINDOWS) % 2 == 1
}

/// A barrier block closed: under the A/B, a turn that begins says so.
pub(crate) fn window_closed() {
    let n = WINDOWS.fetch_add(1, Relaxed) + 1;
    if AB.set() && n % TURN_WINDOWS == 0 && (READ_READ.set() || DEDUPE.set()) {
        tracing::info!(
            "gpu ranking barrier switches: {} from here ({}; LARP_BAR_AB=1, a turn of {TURN_WINDOWS} blocks)",
            if turn_of(n) { "ON" } else { "OFF" },
            set_names()
        );
    }
}

fn set_names() -> String {
    let set: Vec<&str> = [&READ_READ, &DEDUPE].iter().filter(|s| s.set()).map(|s| s.var).collect();
    if set.is_empty() { "none set".to_owned() } else { set.join(", ") }
}

/// For the barrier block's head: the switches set and whether they are on.
pub(crate) fn words() -> String {
    let set = set_names();
    if !(READ_READ.set() || DEDUPE.set()) {
        return set;
    }
    format!(
        "{set} {}{}",
        if turn_on() { "ON" } else { "OFF" },
        if AB.set() { " (LARP_BAR_AB=1)" } else { "" }
    )
}

/// `LARP_BAR_READ_READ=1`, in an on turn.
#[inline(always)]
pub(crate) fn read_read() -> bool {
    READ_READ.on()
}

/// `LARP_BAR_DEDUPE=1`, in an on turn.
#[inline(always)]
pub(crate) fn dedupe() -> bool {
    DEDUPE.on()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_only_for_exactly_one() {
        assert!(!is_one(None));
        assert!(!is_one(Some(OsStr::new("0"))));
        assert!(!is_one(Some(OsStr::new("yes"))));
        assert!(is_one(Some(OsStr::new(" 1"))));
    }

    #[test]
    fn turns_alternate_every_few_blocks() {
        let turns: Vec<bool> = (0..16).map(turn_of).collect();
        let expected: Vec<bool> = (0..16).map(|w| (w / TURN_WINDOWS) % 2 == 1).collect();
        assert_eq!(turns, expected);
        assert!(!turn_of(0) && !turn_of(TURN_WINDOWS - 1));
        assert!(turn_of(TURN_WINDOWS) && turn_of(2 * TURN_WINDOWS - 1));
        assert!(!turn_of(2 * TURN_WINDOWS));
    }
}
