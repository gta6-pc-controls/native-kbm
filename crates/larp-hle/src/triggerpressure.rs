//! Partial pressure on an analog trigger from a mouse button (13/12, VODKA 0.7.0, the safe
//! drill): the drill reads its triggers as values (`INPUT_SCRIPT_LT` / `INPUT_SCRIPT_RT`, pad
//! L2 / R2), and a button sent as a key gives 0 or 1 only. While a minigame's context is on and
//! the button is bound there to an action of a pad trigger, `crate::nativekbm` sends the button
//! as a value: it rises while the button is held and falls while it is up, so the player keeps
//! it in a band by holding and letting go (the ramp of larpcity/larp #1579, also VODKA 0.7.0's).
//!
//! The event is the title's own: the device's key sender (`0x43a1890`) sends `{param << 8 |
//! device, flags 7 down / 11 up, 0, value 1.0 / 0.0}`; the value sender (`0xa75a50`) sends the
//! same event with a value and flags of the caller's. A partial press is that event with flags 7
//! and the value of the ramp; the release, flags 11 and 0.
//!
//! `LARP_TRIGGER_PRESSURE=0` turns it off (the buttons stay keys). `LARP_TRIGGER_RISE` /
//! `LARP_TRIGGER_FALL`: how much of the full press a second of holding adds / of letting go
//! takes (defaults 0.8 / 0.6, as #1579: a full sweep up in 1.25 s).

use std::sync::LazyLock;

/// Defaults of the ramp (per second of the full press).
pub(crate) const RISE: f32 = 0.8;
pub(crate) const FALL: f32 = 0.6;

/// The ramp's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub on: bool,
    pub rise: f32,
    pub fall: f32,
}

fn rate(value: Option<&str>, default: f32) -> f32 {
    value.and_then(|v| v.trim().parse::<f32>().ok()).filter(|r| r.is_finite() && *r > 0.0).map_or(default, |r| r.min(20.0))
}

/// The settings from the switches' values (`None` = unset).
pub(crate) fn config_of(on: Option<&str>, rise: Option<&str>, fall: Option<&str>) -> Config {
    Config {
        on: on.is_none_or(|v| v.trim() != "0"),
        rise: rate(rise, RISE),
        fall: rate(fall, FALL),
    }
}

pub(crate) static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    let var = |k: &str| std::env::var(k).ok();
    config_of(
        var("LARP_TRIGGER_PRESSURE").as_deref(),
        var("LARP_TRIGGER_RISE").as_deref(),
        var("LARP_TRIGGER_FALL").as_deref(),
    )
});

/// One button's ramp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ramp {
    pub level: f32,
}

impl Ramp {
    /// After `dt` seconds (at most 0.1: a stalled update does not jump) with the button held or up.
    pub(crate) fn step(&mut self, held: bool, dt: f32, cfg: &Config) -> f32 {
        let dt = dt.clamp(0.0, 0.1);
        let delta = if held { cfg.rise * dt } else { -cfg.fall * dt };
        self.level = (self.level + delta).clamp(0.0, 1.0);
        self.level
    }
}

/// The event's flags for a level: pressed (7) above 0, released (11) at 0, as the key sender.
pub(crate) const fn flags_for(level: f32) -> u32 {
    if level > 0.0 { 7 } else { 11 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_default_to_the_ramp_of_1579() {
        assert_eq!(config_of(None, None, None), Config { on: true, rise: 0.8, fall: 0.6 });
        assert!(!config_of(Some("0"), None, None).on);
        assert_eq!(config_of(Some("1"), Some("0.5"), Some("x")).rise, 0.5);
        assert_eq!(config_of(None, Some("-1"), Some("0")).fall, FALL, "a rate must be above 0");
        assert_eq!(config_of(None, None, None).fall, 0.6);
    }

    #[test]
    fn holding_rises_letting_go_falls_and_both_stay_in_range() {
        let cfg = config_of(None, None, None);
        let mut r = Ramp::default();
        for _ in 0..5 {
            r.step(true, 0.1, &cfg);
        }
        assert!((r.level - 0.4).abs() < 1e-5, "{}", r.level);
        r.step(false, 0.1, &cfg);
        assert!((r.level - 0.34).abs() < 1e-5, "{}", r.level);
        r.step(true, 5.0, &cfg);
        assert!((r.level - 0.42).abs() < 1e-5, "a long gap counts as 0.1 s: {}", r.level);
        for _ in 0..30 {
            r.step(true, 0.1, &cfg);
        }
        assert_eq!(r.level, 1.0);
        for _ in 0..30 {
            r.step(false, 0.1, &cfg);
        }
        assert_eq!(r.level, 0.0);
    }

    #[test]
    fn the_flags_are_the_key_senders() {
        assert_eq!(flags_for(0.3), 7);
        assert_eq!(flags_for(0.0), 11);
    }
}
