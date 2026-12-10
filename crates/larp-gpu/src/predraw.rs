//! Switches of the pre-draw work (`crate::draw`'s bind path), each one of
//! RDR2's mechanisms brought to larp (`RE\desempenho\predesenho-larp-vs-rdr2.md`),
//! off by default and on only for exactly `1` (trimmed), read once and said in
//! the log, so one game session can measure each against the command
//! ranking's draw stages (`LARP_CMD_RANK=1`, `crate::cmdrank`).
//!
//! - `LARP_PD_ROOT_VIEWS=1`: a root constant or shader resource view the
//!   title binds again with the same address and size on the same host list,
//!   with no change of host copies told and no refresh emptied since, is
//!   bound from what the bind before found (its host address), with the
//!   copy's use noted as a standing vertex buffer's is: no find by address,
//!   no refresh asked again. RDR2 writes a root slot's descriptor when it is
//!   bound and the draw only sends what is dirty; larp found every root view
//!   by address at every draw.
//! - `LARP_PD_INDIRECT_BORROW=1`: an indirect execution names its command
//!   signature and its arguments' host buffer without taking a reference on
//!   them (each a COM `AddRef`/`Release` pair on an object every recording
//!   thread shares: an atomic on one cache line, from nine threads). The
//!   thread's signature cache and the list's hold on the copy keep both
//!   alive. RDR2 passes its one argument buffer and signature as they are.
//! - `LARP_PD_TABLE_CACHE=1`: a transient table whose fill repeats the
//!   content (layout and 32-byte records) of one built earlier in the same
//!   host list is built from that list as from the list of the fill before
//!   at its root slot: each entry keeps its word and its work, and a list no
//!   word of which changed keeps its place (no entry found again, nothing
//!   written). RDR2 copies a stage's ready descriptors in one call; larp
//!   found every entry of every new fill again.
//! - `LARP_PD_STATE_DIRTY=1`: a host list is told of a host pipeline (its
//!   name, the holds of the pipeline and its root signature: two locks and a
//!   string hash) once, not at every change back to it.
//!
//! `LARP_PD_AB=1`, with the command ranking on: every switch set to 1 is on
//! in the ranking's odd windows and off in its even ones (~5 s each), and
//! each block says which (`crate::cmdrank::window_odd`, [`line`]): an A/B of
//! the same street in one run, without a restart between the two.

use std::ffi::OsStr;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering::Relaxed;

/// A switch: its variable, its words for the log, its state (0 unread, 1 off,
/// 2 on).
struct Switch {
    var: &'static str,
    what: &'static str,
    state: AtomicU8,
}

impl Switch {
    const fn new(var: &'static str, what: &'static str) -> Self {
        Switch {
            var,
            what,
            state: AtomicU8::new(0),
        }
    }

    /// Set to 1 (read once), and with `LARP_PD_AB=1` in an odd window of
    /// the ranking only.
    #[inline(always)]
    fn on(&self) -> bool {
        self.set() && gate(AB.set(), crate::cmdrank::window_odd())
    }

    /// Whether the variable is 1, read once.
    #[inline(always)]
    fn set(&self) -> bool {
        match self.state.load(Relaxed) {
            2 => true,
            1 => false,
            _ => self.read(),
        }
    }

    #[cold]
    #[inline(never)]
    fn read(&self) -> bool {
        let on = is_one(std::env::var_os(self.var).as_deref());
        if self.state.compare_exchange(0, if on { 2 } else { 1 }, Relaxed, Relaxed).is_ok() {
            tracing::info!(
                on,
                "pre-draw switch {}: {} ({})",
                self.var,
                if on { "on" } else { "off" },
                self.what
            );
        }
        self.state.load(Relaxed) == 2
    }
}

/// Whether a switch set to 1 is on now: always, or with `LARP_PD_AB=1`
/// (`ab`) in an odd window of the ranking only.
fn gate(ab: bool, odd: bool) -> bool {
    !ab || odd
}

/// On only for exactly `1`, trimmed (as `LARP_CMD_RANK`).
fn is_one(value: Option<&OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim) == Some("1")
}

static AB: Switch = Switch::new(
    "LARP_PD_AB",
    "the pre-draw switches set to 1 alternate with the command ranking's windows: on in odd ones, off in even ones",
);
static ROOT_VIEWS: Switch = Switch::new(
    "LARP_PD_ROOT_VIEWS",
    "root views bound again from the bind before while their list, refreshes and host copies stand",
);
static TABLE_CACHE: Switch = Switch::new(
    "LARP_PD_TABLE_CACHE",
    "a fill repeating one of the same host list is built from that one's list",
);
static STATE_DIRTY: Switch = Switch::new(
    "LARP_PD_STATE_DIRTY",
    "a host list is told of each host pipeline once, not at every change back to it",
);
static INDIRECT_BORROW: Switch = Switch::new(
    "LARP_PD_INDIRECT_BORROW",
    "indirect executions name their signature and argument buffer without reference counts",
);

/// `LARP_PD_ROOT_VIEWS=1`.
#[inline(always)]
pub(crate) fn root_views() -> bool {
    ROOT_VIEWS.on()
}

/// `LARP_PD_INDIRECT_BORROW=1`.
#[inline(always)]
pub(crate) fn indirect_borrow() -> bool {
    INDIRECT_BORROW.on()
}

/// `LARP_PD_TABLE_CACHE=1`.
#[inline(always)]
pub(crate) fn table_cache() -> bool {
    TABLE_CACHE.on()
}

/// `LARP_PD_STATE_DIRTY=1`.
#[inline(always)]
pub(crate) fn state_dirty() -> bool {
    STATE_DIRTY.on()
}

/// For the ranking's block: the switches set to 1 and whether they are on
/// in this window; none set, nothing.
pub(crate) fn line() -> Option<String> {
    let set: Vec<&str> = [&ROOT_VIEWS, &INDIRECT_BORROW, &TABLE_CACHE, &STATE_DIRTY]
        .iter()
        .filter(|s| s.set())
        .map(|s| s.var)
        .collect();
    if set.is_empty() {
        return None;
    }
    let on = gate(AB.set(), crate::cmdrank::window_odd());
    Some(format!(
        "command ranking pre-draw switches in this window: {} {}{}",
        set.join(", "),
        if on { "ON" } else { "OFF" },
        if AB.set() { " (LARP_PD_AB=1: on in odd windows, off in even ones)" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_only_for_exactly_one() {
        assert!(!is_one(None));
        assert!(!is_one(Some(OsStr::new(""))));
        assert!(!is_one(Some(OsStr::new("0"))));
        assert!(!is_one(Some(OsStr::new("on"))));
        assert!(!is_one(Some(OsStr::new("11"))));
        assert!(is_one(Some(OsStr::new("1"))));
        assert!(is_one(Some(OsStr::new(" 1 "))));
    }

    #[test]
    fn ab_alternates_with_the_windows() {
        assert!(gate(false, false));
        assert!(gate(false, true));
        assert!(!gate(true, false), "an even window of the A/B: off");
        assert!(gate(true, true), "an odd window of the A/B: on");
    }

    #[test]
    fn a_switch_reads_once() {
        static S: Switch = Switch::new("LARP_PD_TEST_NEVER_SET_d41d8", "test");
        assert!(!S.on());
        assert_eq!(S.state.load(Relaxed), 1);
        // Set after the first read: still off (read once).
        // SAFETY: a variable of this test alone.
        unsafe { std::env::set_var("LARP_PD_TEST_NEVER_SET_d41d8", "1") };
        assert!(!S.on());
    }
}
