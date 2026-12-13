//! Partial pressure on an analog trigger from a mouse button (13/12, VODKA 0.7.0, the safe
//! drill): the drill reads its triggers as values (`INPUT_SCRIPT_LT` / `INPUT_SCRIPT_RT`, pad
//! L2 / R2), and a button sent as a key gives 0 or 1 only. While a minigame's context is on and
//! the button is bound there to an action of a pad trigger, `crate::nativekbm` sends the button
//! as a value, at every update of the device (not on the mouse's events):
//! - held, the value rises by `rise` a second up to the full press;
//! - a wheel notch while it is held sets the value by `step` (up / down) and holds it there
//!   (no more rise) for as long as the button stays down: the fine hold inside a band;
//! - let go, the value falls by `fall` a second: holding and letting go in a rhythm keeps it on a
//!   plateau (the player's choice, 13/12: a mouse has no travel, the rhythm doses it; 0 at once
//!   reset the drill's bar);
//! - re-armed to 0 when the title shows it waits for a release: the action, on in its context,
//!   reads 0 while the button sends a value ([`Rearm`]; measured with the pad, 19:01:58, second
//!   stage of the drill: `INPUT_SCRIPT_RT v=0.000 record_on=true src PAD_R2=1.00`, the script's
//!   `_DEBOUNCE_CONTROL_ACTION`). The next update counts as a new press.
//!
//! The event is the title's own: the device's key sender (`0x43a1890`) sends `{param << 8 |
//! device, flags 7 down / 11 up, 0, value 1.0 / 0.0}`; the value sender (`0xa75a50`) sends the
//! same event with a value and flags of the caller's. A partial press is that event with flags 7
//! and the value; the release, flags 11 and 0.
//!
//! `LARP_TRIGGER_PRESSURE=0` turns it off (the buttons stay keys). `LARP_TRIGGER_RISE` /
//! `LARP_TRIGGER_FALL`: how much of the full press a second of holding adds / of letting go takes
//! (defaults 0.8 / 0.6, larpcity/larp #1579). `LARP_TRIGGER_STEP`: a wheel notch (default 0.05).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// Defaults (per second of the full press; a wheel notch).
pub(crate) const RISE: f32 = 0.8;
pub(crate) const FALL: f32 = 0.6;
pub(crate) const STEP: f32 = 0.05;

/// The ramp's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub on: bool,
    pub rise: f32,
    pub step: f32,
    pub fall: f32,
    /// The re-arm on a debounce (`LARP_TRIGGER_REARM=0` turns it off).
    pub rearm: bool,
}

fn rate(value: Option<&str>, default: f32, max: f32) -> f32 {
    value.and_then(|v| v.trim().parse::<f32>().ok()).filter(|r| r.is_finite() && *r > 0.0).map_or(default, |r| r.min(max))
}

/// The settings from the switches' values (`None` = unset); the fall is the default
/// ([`Config::with_fall`]).
pub(crate) fn config_of(on: Option<&str>, rise: Option<&str>, step: Option<&str>) -> Config {
    Config {
        on: on.is_none_or(|v| v.trim() != "0"),
        rise: rate(rise, RISE, 20.0),
        step: rate(step, STEP, 1.0),
        fall: FALL,
        rearm: true,
    }
}

impl Config {
    /// The fall from its switch's value (`None` = the default).
    pub(crate) fn with_fall(self, fall: Option<&str>) -> Self {
        Self { fall: rate(fall, FALL, 20.0), ..self }
    }

    /// The re-arm from its switch's value (`None` = on).
    pub(crate) fn with_rearm(self, rearm: Option<&str>) -> Self {
        Self { rearm: rearm.is_none_or(|v| v.trim() != "0"), ..self }
    }
}

pub(crate) static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    let var = |k: &str| std::env::var(k).ok();
    config_of(
        var("LARP_TRIGGER_PRESSURE").as_deref(),
        var("LARP_TRIGGER_RISE").as_deref(),
        var("LARP_TRIGGER_STEP").as_deref(),
    )
    .with_fall(var("LARP_TRIGGER_FALL").as_deref())
    .with_rearm(var("LARP_TRIGGER_REARM").as_deref())
});

/// One button's value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ramp {
    pub level: f32,
    /// A wheel notch set the value during this hold: it no longer rises.
    pub set: bool,
}

impl Ramp {
    /// One update of the device: the button held or up, `dt` seconds since the last one (at
    /// most 0.1: a stalled update does not jump), `notches` of the wheel while held (+ up).
    pub(crate) fn step(&mut self, held: bool, dt: f32, notches: i32, cfg: &Config) -> f32 {
        let dt = dt.clamp(0.0, 0.1);
        if !held {
            self.set = false;
            self.level -= cfg.fall * dt;
        } else if notches != 0 {
            self.set = true;
            self.level += notches as f32 * cfg.step;
        } else if !self.set {
            self.level += cfg.rise * dt;
        }
        self.level = self.level.clamp(0.0, 1.0);
        self.level
    }

    /// Back to 0 (the title waits for a release): the next held update is a new press.
    pub(crate) fn rearm(&mut self) {
        *self = Self::default();
    }
}

/// The event's flags for a level: pressed (7) above 0, released (11) at 0, as the key sender.
pub(crate) const fn flags_for(level: f32) -> u32 {
    if level > 0.0 { 7 } else { 11 }
}

/// A value at least this high that the action reads as 0 is the title waiting for a release.
pub(crate) const REARM_FROM: f32 = 0.2;
/// Updates in a row the title reads 0 before the ramp is re-armed (a frame's lag of the event is
/// not a release asked for).
pub(crate) const REARM_AFTER: u32 = 3;

/// What the title reads from the button: every trigger action it reaches (`None` = not read). Only
/// the actions ON count (an action off is not the title's now); any of them above 0 is the button
/// counting. `None` when no action is on. (13/12, 19:24:47: `INPUT_ATTACK`, also an own action of
/// the drill's context on the left button, read 0 while `INPUT_SCRIPT_RT` rose: the first action
/// alone re-armed falsely every 0.3 s.)
pub(crate) fn title_reads(states: &[Option<(bool, f32)>]) -> Option<(bool, f32)> {
    let on: Vec<f32> = states.iter().flatten().filter(|(on, _)| *on).map(|&(_, v)| v).collect();
    (!on.is_empty()).then(|| (true, on.iter().copied().fold(0.0, f32::max)))
}

/// Whether the title waits for the trigger's release: the action is on (its record on) and reads 0
/// while the button sends at least [`REARM_FROM`], for [`REARM_AFTER`] updates in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rearm {
    still: u32,
}

impl Rearm {
    pub(crate) const fn new() -> Self {
        Self { still: 0 }
    }

    /// `sent`: the value the button sends; `action`: the action's state now (`(on, value)`,
    /// `None` = not read). `true`: re-arm now.
    pub(crate) fn observe(&mut self, sent: f32, action: Option<(bool, f32)>) -> bool {
        match action {
            Some((true, value)) if sent >= REARM_FROM && value == 0.0 => {
                self.still += 1;
                if self.still >= REARM_AFTER {
                    self.still = 0;
                    return true;
                }
                false
            }
            _ => {
                self.still = 0;
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The action's state in the title's mapper (build 1.0.2.1, RVAs from 0x140000000; the reads of
// `crate::actionprobe`): an action record is `[0xab77bd8] + id * 0x160`, its hash at `+0x128`,
// its flags at `+0x158` (bit 1: the record is on), its values at `+0xd0` (`+4` count, `+8` the
// items of 0x30 bytes; item 0 `+4` is the value the title's getters read).
// ---------------------------------------------------------------------------

const ACTION_RECORDS: usize = 0x0ab7_7bd8;
const RECORD_SIZE: usize = 0x160;
const RECORD_BINDINGS: usize = 0x04;
const RECORD_HASH: usize = 0x128;
const RECORD_FLAGS: usize = 0x158;
const RECORD_VALUES: usize = 0xd0;
const MOST_IDS: usize = 1024;

/// The ids found per hash for one records array (`None`: not there).
static IDS: Mutex<(usize, Option<HashMap<u32, Option<usize>>>)> = Mutex::new((0, None));

fn read<T: crate::memcheck::Plain>(at: usize) -> Option<T> {
    // SAFETY: the title's action records (memory no Rust value owns), read through
    // `crate::memcheck`'s guarded copy on the mapper's thread (a page gone fails the read).
    unsafe { crate::memcheck::read(at) }
}

/// The action `hash`'s state now: `(record on, value)`; `None` when the records are not there
/// or the action is not found. `base`: the title's image. On the mapper's thread (the device's
/// update).
pub(crate) fn action_state(base: usize, hash: u32) -> Option<(bool, f32)> {
    let records: usize = read(base + ACTION_RECORDS)?;
    if records == 0 {
        return None;
    }
    let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
    if ids.0 != records || ids.1.is_none() {
        *ids = (records, Some(HashMap::new()));
    }
    let map = ids.1.get_or_insert_with(HashMap::new);
    let id = *map.entry(hash).or_insert_with(|| {
        (1..MOST_IDS).find(|&id| {
            let rec = records + id * RECORD_SIZE;
            read::<u32>(rec + RECORD_HASH) == Some(hash) && read::<u32>(rec + RECORD_BINDINGS).is_some_and(|n| n <= 64)
        })
    });
    drop(ids);
    let rec = records + id? * RECORD_SIZE;
    let flags: u8 = read(rec + RECORD_FLAGS)?;
    let count: u32 = read(rec + RECORD_VALUES + 4)?;
    let items: usize = read(rec + RECORD_VALUES + 8)?;
    let value = if count > 0 && items != 0 { read::<f32>(items + 4)? } else { 0.0 };
    Some((flags & 2 != 0, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        config_of(None, None, None)
    }

    #[test]
    fn the_settings_default_to_the_ramp_of_1579() {
        assert_eq!(cfg(), Config { on: true, rise: 0.8, step: 0.05, fall: 0.6, rearm: true });
        assert!(!config_of(Some("0"), None, None).on);
        assert_eq!(config_of(Some("1"), Some("0.5"), Some("x")).rise, 0.5);
        assert_eq!(config_of(None, Some("-1"), Some("0")).step, STEP, "a step must be above 0");
        assert_eq!(cfg().with_fall(Some("0.7")).fall, 0.7);
        assert_eq!(cfg().with_fall(Some("0")).fall, FALL);
    }

    /// Held still (no mouse event at all: the device's update steps it), the value rises to the
    /// full press; let go, it falls slowly.
    #[test]
    fn held_still_it_rises_and_let_go_it_falls_slowly() {
        let cfg = cfg();
        let mut r = Ramp::default();
        let mut last = 0.0;
        for _ in 0..80 {
            let v = r.step(true, 1.0 / 60.0, 0, &cfg);
            assert!(v >= last, "never down while held");
            last = v;
        }
        assert_eq!(r.level, 1.0, "80 updates at 60 a second: past 1.25 s");
        let v = r.step(false, 1.0 / 60.0, 0, &cfg);
        assert!((v - 0.99).abs() < 1e-4, "let go: down by 0.6 a second, not 0: {v}");
        for _ in 0..30 {
            r.step(false, 1.0 / 60.0, 0, &cfg);
        }
        assert!((r.level - 0.69).abs() < 1e-3, "half a second later: {}", r.level);
        assert!((r.step(false, 5.0, 0, &cfg) - 0.63).abs() < 1e-3, "a stalled update counts as 0.1 s");
    }

    /// Holding and letting go in a rhythm keeps a plateau: at 0.8 up and 0.6 down a second, held 3
    /// updates and let go 4, each cycle ends where it began (here ~0.73, the drill's band); it never
    /// falls back to 0.
    #[test]
    fn a_rhythm_of_holding_and_letting_go_keeps_a_plateau() {
        let cfg = cfg();
        let mut r = Ramp::default();
        for _ in 0..55 {
            r.step(true, 1.0 / 60.0, 0, &cfg);
        }
        let start = r.level;
        assert!((0.7..0.76).contains(&start), "{start}");
        // 0.8 * 3 = 2.4 up, 0.6 * 4 = 2.4 down: held 3 updates, let go 4.
        for _ in 0..60 {
            for _ in 0..3 {
                r.step(true, 1.0 / 60.0, 0, &cfg);
            }
            for _ in 0..4 {
                r.step(false, 1.0 / 60.0, 0, &cfg);
            }
            assert!((r.level - start).abs() < 0.05, "a plateau: {} from {start}", r.level);
        }
    }

    /// The wheel sets the value while held and holds it: the band; let go, it falls.
    #[test]
    fn a_wheel_notch_sets_and_holds_the_value() {
        let cfg = cfg();
        let mut r = Ramp::default();
        for _ in 0..30 {
            r.step(true, 1.0 / 60.0, 0, &cfg);
        }
        let before = r.level;
        let v = r.step(true, 1.0 / 60.0, -2, &cfg);
        assert!((v - (before - 0.1)).abs() < 1e-5, "{v}");
        for _ in 0..120 {
            assert!((r.step(true, 1.0 / 60.0, 0, &cfg) - v).abs() < 1e-6, "held where the wheel set it");
        }
        assert!((r.step(true, 1.0 / 60.0, 1, &cfg) - (v + 0.05)).abs() < 1e-5);
        assert!(r.step(false, 1.0 / 60.0, 0, &cfg) > 0.0);
        assert!(!r.set, "the next hold rises again");
    }

    /// The title reading 0 while the button sends a value (the action debounced: 19:01:58 with the
    /// pad) re-arms the ramp after 3 updates; the next held update is a new press.
    #[test]
    fn a_debounced_action_rearms_the_ramp() {
        let cfg = cfg();
        let mut r = Ramp::default();
        let mut rearm = Rearm::default();
        for _ in 0..60 {
            r.step(true, 1.0 / 60.0, 0, &cfg);
        }
        assert!(!rearm.observe(r.level, Some((true, r.level))), "the action follows: nothing");
        assert!(!rearm.observe(r.level, Some((true, 0.0))));
        assert!(!rearm.observe(r.level, Some((true, 0.0))));
        assert!(rearm.observe(r.level, Some((true, 0.0))), "3 updates at 0: re-arm");
        r.rearm();
        assert_eq!(flags_for(r.level), 11, "the release the debounce waits for");
        assert!(r.step(true, 1.0 / 60.0, 0, &cfg) > 0.0, "the next update presses again");
        assert!(!rearm.observe(0.1, Some((true, 0.0))), "a value below 0.2 is the press starting");
        assert!(!rearm.observe(0.5, Some((false, 0.0))), "an action off (its context gone) is not a debounce");
        assert!(!rearm.observe(0.5, None));
    }

    /// 19:24:47 (the drill, left button): `INPUT_ATTACK` on and at 0, `INPUT_SCRIPT_RT` on and
    /// rising, `INPUT_MINIGAME_RIGHT_ACTION` off at 0: no re-arm. All the actions on at 0: re-arm.
    #[test]
    fn only_every_action_on_at_zero_is_a_debounce() {
        let attack = Some((true, 0.0));
        let script_rt = Some((true, 0.151));
        let minigame_right = Some((false, 0.0));
        let reads = title_reads(&[attack, script_rt, minigame_right]);
        assert_eq!(reads, Some((true, 0.151)));
        let mut rearm = Rearm::new();
        for _ in 0..10 {
            assert!(!rearm.observe(0.5, reads), "one action on counts the button");
        }
        let all_zero = title_reads(&[attack, Some((true, 0.0)), minigame_right]);
        assert_eq!(all_zero, Some((true, 0.0)));
        assert!(!rearm.observe(0.5, all_zero) && !rearm.observe(0.5, all_zero) && rearm.observe(0.5, all_zero));
        assert_eq!(title_reads(&[minigame_right, None]), None, "nothing on: nothing known");
        assert!(!cfg().with_rearm(Some("0")).rearm);
        assert!(cfg().with_rearm(None).rearm);
    }

    #[test]
    fn the_flags_are_the_key_senders() {
        assert_eq!(flags_for(0.3), 7);
        assert_eq!(flags_for(0.0), 11);
    }
}
