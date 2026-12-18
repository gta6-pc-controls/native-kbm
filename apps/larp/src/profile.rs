//! The `nossa` build profile (cargo feature `nossa` of `larp`): the defaults
//! of the fork's public build, keyboard and mouse native, the probes off.
//!
//! It seeds the process's own environment before anything reads it, so none
//! of the places that read a `LARP_*` variable changes, and child processes
//! inherit the same values. Nothing here overrides a value already given,
//! in this order:
//!
//! 1. `Larp\nossa.ini` (the folder above `bin\`, beside `keymappings.xml`):
//!    lines `LARP_X = value`. It wins over everything, because the official
//!    `launch.ps1` clears the shell's `LARP_*` and sets its own frame rate:
//!    it is the player's one place for a switch of their own (144 fps:
//!    `LARP_FRAME_RATE = 144`). An empty value clears the variable: the
//!    code's own default, neither the launcher's nor the table's.
//! 2. A variable already set: by the player running `larp.exe` directly, or
//!    by `launch.ps1`. It stays.
//! 3. The [`DEFAULTS`] table, for a variable not set.
//!
//! Without the feature the table is empty and no file is read: the plain
//! `larp.exe`.

use std::path::PathBuf;

/// The public build's defaults, from the integrated launcher
/// (`tools\jogar-larp-linha-v130rc1.bat`): its gameplay switches with its
/// values, its probes and log-only switches at `0`. Paths, the frame rate,
/// the languages and the upstream's own switches stay out (the code's or the
/// launcher's): see `docs/environment-variables.md`, "The `nossa` profile".
#[cfg(feature = "nossa")]
pub const DEFAULTS: &[(&str, &str)] = &[
    // Keyboard and mouse native: ours, not the upstream's virtual pad.
    ("LARP_NATIVE_KBM", "1"),
    ("LARP_NATIVE_KBM_MOUSE", "1"),
    ("LARP_NATIVE_KBM_AS_PAD", "0"),
    ("LARP_NATIVE_KEYMAP", "1"),
    ("LARP_LEGACY_PAD_KEYS", "0"),
    ("LARP_NATIVE_MOUSE_LOOK", "1"),
    ("LARP_NATIVE_FLIGHT_MOUSE", "1"),
    // Menus: the pointer and the mouse in the title's menus.
    ("LARP_MENU_CURSOR", "1"),
    ("LARP_MENU_MAPPINGS", "1"),
    // The weapon wheel (Tab) with the pointer: hover focuses an item by the
    // stick's own path, a click uses an item on the items page.
    ("LARP_WHEEL_CURSOR", "1"),
    // The Graphics tab stays in the exe but off (`LARP_GRAPHICS_MENU = 1` in
    // `nossa.ini` turns it on, with the code's own sub-switches).
    ("LARP_GRAPHICS_MENU", "0"),
    // The key page.
    ("LARP_KEYMAP_SCREEN", "1"),
    // The row as on RDR2 PC: action | key 1 | key 2, each cell focused by
    // the title itself (stage 7: an empty nav on the row's root keeps the
    // list virtualizing by index, as the Rockstar Store's tile row).
    ("LARP_KEYMAP_ROW_STAGE", "7"),
    // The mouse wheel scrolls the settings list without moving the focus.
    ("LARP_KEYMAP_SCROLL", "1"),
    ("LARP_KEYMAP_ROW_DESC", "1"),
    ("LARP_KEYMAP_WIDE", "1"),
    ("LARP_KEYMAP_TAB", "0"),
    ("LARP_KEYMAP_ROWS", "1"),
    ("LARP_KEYMAP_CELLS", "1"),
    ("LARP_KEYMAP_SCREEN_REFRESH", "rebuild"),
    // Prompts and the keyboard's art.
    ("LARP_PROMPT_ICONS", "1"),
    ("LARP_PROMPT_RING_ROUND", "0"),
    ("LARP_KEYBOARD_ART", "1"),
    ("LARP_LAST_INPUT", "1"),
    ("LARP_CARRY_ON_R", "1"),
    // Probes and log-only switches: off.
    ("LARP_CARRY_TRACE", "0"),
    ("LARP_PROMPT_PROBE", "0"),
    ("LARP_PROMPT_REFRESH_PROBE", "0"),
    ("LARP_PROMPT_TEXT_LOG", "0"),
    ("LARP_CONTEXT_PROBE", "0"),
    ("LARP_ACTION_PROBE", "0"),
    ("LARP_KBM_QUERY_PROBE", "0"),
    ("LARP_KEYMAP_NATIVE_CONFLICTS", "0"),
    ("LARP_PLAYER_STATE_PROBE", "0"),
    ("LARP_UI_TRACE", "0"),
    ("LARP_KEYMAP_ROW_PROBE", "0"),
    ("LARP_D3D12_DRED", "0"),
];
#[cfg(not(feature = "nossa"))]
pub const DEFAULTS: &[(&str, &str)] = &[];

/// The probes and log-only switches of the integrated launcher: none of them
/// may be on by default.
#[cfg(test)]
const PROBES: [&str; 13] = [
    "LARP_CARRY_TRACE",
    "LARP_PROMPT_PROBE",
    "LARP_PROMPT_REFRESH_PROBE",
    "LARP_PROMPT_TEXT_LOG",
    "LARP_CONTEXT_PROBE",
    "LARP_ACTION_PROBE",
    "LARP_ACTION_PROBE_ONLY",
    "LARP_KBM_QUERY_PROBE",
    "LARP_KEYMAP_NATIVE_CONFLICTS",
    "LARP_PLAYER_STATE_PROBE",
    "LARP_UI_TRACE",
    "LARP_KEYMAP_ROW_PROBE",
    "LARP_D3D12_DRED",
];

/// The player's file, in the larp folder.
pub const INI: &str = "nossa.ini";

/// What [`apply`] did, for [`Applied::log`].
#[derive(Default)]
pub struct Applied {
    pub ini: Option<PathBuf>,
    pub from_ini: Vec<(String, String)>,
    pub ini_refused: Vec<String>,
    pub defaults: Vec<&'static str>,
    pub kept: Vec<&'static str>,
}

/// `Larp\bin\larp.exe` -> `Larp\nossa.ini`.
fn ini_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join(INI))
}

/// A variable name `nossa.ini` may set: `LARP_` and then letters, digits
/// and `_`.
fn is_larp_name(name: &str) -> bool {
    name.len() > "LARP_".len()
        && name.starts_with("LARP_")
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The lines of `nossa.ini`: `NAME = value`, one a line. A line starting
/// with `;` or `#` is a comment; blank lines are skipped; spaces around the
/// name and the value and a pair of quotes around the value go; a later
/// line of the same name wins. Returns the pairs, in order, and the lines
/// refused (no `=`, or a name that is not `LARP_*`).
pub fn parse_ini(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut refused = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            refused.push(line.to_owned());
            continue;
        };
        let name = name.trim();
        if !is_larp_name(name) {
            refused.push(line.to_owned());
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value)
            .to_owned();
        pairs.retain(|(n, _)| n != name);
        pairs.push((name.to_owned(), value));
    }
    (pairs, refused)
}

/// Seed the environment: `nossa.ini`, then the [`DEFAULTS`] of variables
/// neither the file nor the environment set.
///
/// # Safety
/// The first thing in `main`: no other thread exists and nothing has read
/// the environment yet.
pub unsafe fn apply() -> Applied {
    let mut a = Applied::default();
    if !cfg!(feature = "nossa") {
        return a;
    }
    if let Some(p) = ini_path()
        && let Ok(text) = std::fs::read_to_string(&p)
    {
        let (pairs, refused) = parse_ini(&text);
        for (k, v) in &pairs {
            if v.is_empty() {
                // SAFETY: the caller's: one thread, before any read.
                unsafe { std::env::remove_var(k) };
            } else {
                // SAFETY: as above.
                unsafe { std::env::set_var(k, v) };
            }
        }
        (a.ini, a.from_ini, a.ini_refused) = (Some(p), pairs, refused);
    }
    for &(k, v) in DEFAULTS {
        if a.from_ini.iter().any(|(n, _)| n == k) {
            continue;
        }
        if std::env::var_os(k).is_some() {
            a.kept.push(k);
        } else {
            // SAFETY: as above.
            unsafe { std::env::set_var(k, v) };
            a.defaults.push(k);
        }
    }
    a
}

impl Applied {
    /// One line: what came from `nossa.ini`, what was the table's default,
    /// what the player or the launcher had already set. Nothing without the
    /// feature.
    pub fn log(&self) {
        if !cfg!(feature = "nossa") {
            return;
        }
        let ini = match &self.ini {
            None => format!("no {INI}"),
            Some(_) => {
                let set: Vec<String> = self
                    .from_ini
                    .iter()
                    .map(|(k, v)| if v.is_empty() { format!("{k} cleared") } else { format!("{k}={v}") })
                    .collect();
                let mut said = format!("{INI}: {} set ({})", set.len(), set.join(" "));
                if !self.ini_refused.is_empty() {
                    said += &format!(", {} lines refused ({})", self.ini_refused.len(), self.ini_refused.join(" | "));
                }
                said
            }
        };
        tracing::info!(
            "profile nossa: {ini}; table: {} defaults set, {} kept as given ({})",
            self.defaults.len(),
            self.kept.len(),
            self.kept.join(" ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ini_reads_names_values_and_comments() {
        let text = "\u{feff}; a comment\r\n# another\r\n\r\n  LARP_FRAME_RATE = 144 \r\nLARP_GRAPHICS_MENU=1\n\
                    LARP_TITLE_LOCALE = \"pt-BR\"\nLARP_LEGACY_PAD_KEYS =\nLARP_GRAPHICS_MENU = 0\n\
                    PATH = C:\\Windows\nlarp_lower = 1\nLARP_ = 1\nno equals sign\n";
        let (pairs, refused) = parse_ini(text);
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            pairs,
            [("LARP_FRAME_RATE", "144"), ("LARP_TITLE_LOCALE", "pt-BR"), ("LARP_LEGACY_PAD_KEYS", ""), ("LARP_GRAPHICS_MENU", "0")]
        );
        assert_eq!(refused, ["PATH = C:\\Windows", "larp_lower = 1", "LARP_ = 1", "no equals sign"]);
        assert_eq!(parse_ini(""), (vec![], vec![]));
    }

    #[test]
    fn no_name_twice_and_every_name_is_larp() {
        let mut seen = std::collections::HashSet::new();
        for &(k, _) in DEFAULTS {
            assert!(is_larp_name(k), "{k}");
            assert!(seen.insert(k), "{k} twice");
        }
    }

    #[test]
    fn no_value_is_a_path() {
        for &(k, v) in DEFAULTS {
            assert!(!v.contains(":\\") && !v.contains("D:") && !v.contains('/') && !v.contains('\\'), "{k}={v}");
        }
    }

    #[test]
    fn no_probe_is_on() {
        for &(k, v) in DEFAULTS {
            if PROBES.contains(&k) {
                assert_eq!(v, "0", "{k}");
            }
        }
    }

    /// The command ranking (`LARP_CMD_RANK=1`, `larp_gpu::cmdrank`) is a
    /// measurement: the public profile never turns it on.
    #[test]
    fn the_command_ranking_is_off() {
        assert!(DEFAULTS.iter().all(|&(k, v)| k != "LARP_CMD_RANK" || v != "1"));
        assert!(DEFAULTS.iter().all(|&(k, _)| k != "LARP_CMD_RANK"), "left out: off when absent");
    }

    #[test]
    fn paths_frame_rate_languages_and_upstream_switches_are_left_out() {
        for k in [
            "LARP_FLIGHT_MOUSE",
            "LARP_CACHE_DIR",
            "LARP_DATA_DIR",
            "LARP_SHADER_REPLACE",
            "LARP_CONTROLS_INI",
            "LARP_KEYMAP_FILE",
            "LARP_EXE",
            "LARP_FRAME_RATE",
            "LARP_TITLE_LOCALE",
            "LARP_LANGUAGE",
            "LARP_TRAINER",
            // Settings-menu choices (`settings.ini`): a variable would hide the
            // player's choice; `launch.ps1` sets both itself.
            "LARP_PROMPTS",
            "LARP_DS_TRIGGERS",
        ] {
            assert!(DEFAULTS.iter().all(|d| d.0 != k), "{k} in the table");
        }
    }

    #[cfg(feature = "nossa")]
    #[test]
    fn the_native_path_alone() {
        let value = |k: &str| DEFAULTS.iter().find(|d| d.0 == k).map(|d| d.1);
        assert_eq!(value("LARP_NATIVE_KBM_AS_PAD"), Some("0"));
        assert_eq!(value("LARP_LEGACY_PAD_KEYS"), Some("0"));
        assert_eq!(value("LARP_NATIVE_KBM"), Some("1"));
        assert_eq!(value("LARP_NATIVE_KEYMAP"), Some("1"));
        assert_eq!(value("LARP_GRAPHICS_MENU"), Some("0"));
        let stage: u32 = value("LARP_KEYMAP_ROW_STAGE").expect("row stage").parse().expect("a number");
        assert_eq!(stage, 7, "row stage {stage}: the cells focused by the title, the whole list");
        for p in PROBES {
            assert!(value(p).is_none_or(|v| v == "0"), "{p}");
        }
    }

    #[cfg(not(feature = "nossa"))]
    #[test]
    fn without_the_feature_nothing_is_set() {
        assert!(DEFAULTS.is_empty());
    }
}
