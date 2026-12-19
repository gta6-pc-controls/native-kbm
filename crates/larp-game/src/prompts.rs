//! Keyboard key caps or PlayStation symbols in place of the title's Xbox
//! button pictures.
//!
//! The title draws a control's prompt as an icon of one UI movie, picked by
//! an icon number, and has icons for gamepad controls only. [`key_caps`]
//! redraws that movie: each icon becomes the key that the keyboard's stand-in
//! gamepad binds to the icon's control. [`playstation`] redraws the letters
//! of the buttons as a PlayStation pad's symbols. A key cap of a mouse
//! button, the wheel or the mouse's movement shows a picture of a mouse
//! ([`mouse`], with `LARP_PROMPT_MOUSE_ICONS=1`). [`hook`] hands the redrawn
//! movie to the title. The movie is recognised by its structure, and nothing
//! of it is kept here. Prompts do not follow rebinding or a device change,
//! and the title's animated prompts keep their own pictures.
//!
//! With [`use_native_icons`] (`LARP_PROMPT_ICONS`, [`native_requested`]) the
//! movie also gets an icon of its own for
//! each key and mouse source of the title (`KEY_*` = icon `0x100 + virtual
//! key`, `MOUSE_*` = `0x200 + n`; [`native`], [`native_icon`]), beside the
//! pad's, for a caller that has the title pick them.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use larp_core::pad::{
    PadControl, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
    fallback_key,
};
use larp_formats::gfx::{
    self, Change, Contour, Depth, Edge, Movie, Placement, Point, ShapeBody, Sprite,
};

#[cfg(windows)]
mod font;
#[cfg(windows)]
pub mod hook;
mod mouse;
mod playstation;
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "only the Windows hook adds icons"))]
mod native;
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
mod rdr2_pack;
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "only the Windows hook rewrites hold rings"))]
mod hold_ring;

/// What the icon movie's button pictures become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Key caps of the keys the keyboard's stand-in gamepad binds.
    KeyCaps,
    /// A PlayStation pad's symbols, in the title's own button frames.
    PlayStation,
    /// The title's own pad pictures, unchanged: for the native key icons
    /// ([`native_requested`]), which are added beside them.
    Stock,
}

impl Style {
    /// `movie` redrawn in this style, its lettering from `glyph`.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only the Windows hook redraws the movie")
    )]
    pub(crate) fn redraw(
        self,
        movie: &[u8],
        glyph: &dyn Fn(char) -> Option<Glyph>,
    ) -> Result<Vec<u8>, Refusal> {
        match self {
            Self::KeyCaps => key_caps(movie, glyph),
            Self::PlayStation => playstation::playstation(movie, glyph),
            Self::Stock => read_icons(movie).map(|_| movie.to_vec()),
        }
    }
}

/// An offset from an image's base to an 8-byte pointer.
#[derive(Debug, Clone, Copy)]
pub struct PointerOffset(pub u32);

/// An offset from an image's base to a function's first instruction.
#[derive(Debug, Clone, Copy)]
pub struct CodeOffset(pub u32);

/// Where a build keeps what the hook needs.
#[derive(Debug, Clone, Copy)]
pub struct HookOffsets {
    /// The pointer through which the UI runtime calls the function that
    /// builds a movie's address from a request.
    pub movie_address_builder: PointerOffset,
    /// The function that assigns C text to a UI runtime string.
    pub string_assign: CodeOffset,
}

/// The icon numbers and the gamepad controls each one pictures: the
/// numbers in the class names of the icon movie's sprites (Series 1.0.2.1),
/// matched to the pictures the title's own icons show.
const ICONS: &[(u32, &[PadControl])] = {
    use PadControl as C;
    const LEFT: &[PadControl] = &[
        C::LeftStickUp,
        C::LeftStickLeft,
        C::LeftStickDown,
        C::LeftStickRight,
    ];
    const RIGHT: &[PadControl] = &[
        C::RightStickUp,
        C::RightStickLeft,
        C::RightStickDown,
        C::RightStickRight,
    ];
    const PAD: &[PadControl] = &[C::Up, C::Down, C::Left, C::Right];
    &[
        (4, &[C::Up]),
        (5, &[C::Down]),
        (6, &[C::Left]),
        (7, &[C::Right]),
        (8, PAD),
        (9, PAD),
        (10, &[C::Up, C::Down]),
        (11, &[C::Left, C::Right]),
        (12, &[C::LeftStickUp]),
        (13, &[C::LeftStickDown]),
        (14, &[C::LeftStickLeft]),
        (15, &[C::LeftStickRight]),
        (16, &[C::LeftStick]),
        (17, LEFT),
        (18, &[C::LeftStickUp, C::LeftStickDown]),
        (19, &[C::LeftStickLeft, C::LeftStickRight]),
        (20, LEFT),
        (21, &[C::RightStickUp]),
        (22, &[C::RightStickDown]),
        (23, &[C::RightStickLeft]),
        (24, &[C::RightStickRight]),
        (25, &[C::RightStick]),
        (26, RIGHT),
        (27, &[C::RightStickUp, C::RightStickDown]),
        (28, &[C::RightStickLeft, C::RightStickRight]),
        (29, RIGHT),
        (30, &[C::A]),
        (31, &[C::B]),
        (32, &[C::X]),
        (33, &[C::Y]),
        (34, &[C::LeftShoulder]),
        (35, &[C::LeftTrigger]),
        (36, &[C::RightShoulder]),
        (37, &[C::RightTrigger]),
        (38, &[C::Menu]),
        (39, &[C::View]),
        (58, LEFT),
        (59, RIGHT),
    ]
};

/// A movie with fewer icons than this is not the icon movie.
const FEWEST_ICONS: usize = 20;
/// Controls whose icons the icon movie has besides.
const FACE_BUTTONS: [PadControl; 4] = [PadControl::A, PadControl::B, PadControl::X, PadControl::Y];

/// One icon cell: 64 pixels of 20 twips, the size of the title's own icon
/// pictures (Series 1.0.2.1).
const CELL_TWIPS: i32 = 1280;
/// The cap's distance from the cell's edge and its corner radius.
const CAP_MARGIN_TWIPS: i32 = 50;
const CAP_RADIUS_TWIPS: i32 = 220;
/// The wide key caps of the `gta6_pc_keycaps` set (`modifiers/SPACE.svg`,
/// `ENTER.svg`, `BACKSPACE.svg` in a 120 px cell; `TAB.svg`, `CAPS.svg`,
/// `L_SHIFT.svg` and the other modifiers in an 80 px cell): the cell widths in
/// twips, and the cap inside them, 4 px from the cell's edges, 56 px tall,
/// corners of 7 px (`rect x=4 y=4 width=112|72 height=56 rx=7`).
const WIDE_CELL_80_TWIPS: i32 = 1600;
const WIDE_CELL_120_TWIPS: i32 = 2400;
/// Trailing room after a wide keycap, in the layout width/size table.
/// Keep it in the asset's declared bounds too, but never paint it.
const WIDE_CAP_GAP_TWIPS: i32 = 320;
const WIDE_CAP_MARGIN_TWIPS: i32 = 80;
const WIDE_CAP_HEIGHT_TWIPS: i32 = 1120;
const WIDE_CAP_RADIUS_TWIPS: i32 = 140;
/// The label's distance from the cell's edge.
const LABEL_MARGIN_TWIPS: i32 = 250;
/// The tallest a row of a label is drawn: half the cell, so that a letter
/// and a sign of one key are drawn the same height.
const TALLEST_ROW_TWIPS: f64 = 640.0;
/// The distance between a label's two rows, in ems.
const ROW_EMS: f64 = 1.05;
/// The round cap of the mouse's icons and of the stick keys' combined icons,
/// as the title's own round buttons (`Main_Button_17/26/30`, sprites
/// 147/135/20 of `input_icons.gfx`: a white disc 30..1250, a black ring of
/// 60 twips at 0..1280, a black glyph about 510 twips tall): the disc's radius, the
/// ring's inner and outer radii (around the cell's middle).
const ROUND_DISC_TWIPS: i32 = 610;
const ROUND_RING_TWIPS: [i32; 2] = [580, 640];
/// In the round cap: how tall a mouse picture is drawn, and the radius the
/// corners of a label's box stay inside (clear of the ring).
const ROUND_MOUSE_TWIPS: f64 = 620.0;
const ROUND_LABEL_RADIUS_TWIPS: f64 = 500.0;

const WHITE: [u8; 4] = [0xFF; 4];
const BLACK: [u8; 4] = [0, 0, 0, 0xFF];

/// A position in ems, x right; y up from the baseline in a glyph, down from
/// the first row's baseline once placed in a label.
pub(crate) type EmPoint = [f64; 2];

/// A character's outline, outer contours clockwise, and how far the pen
/// moves after it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub(crate) contours: Vec<Contour<EmPoint>>,
    pub(crate) advance_ems: f64,
}

/// Stand-ins for the wheel's two turns among the virtual keys of
/// [`use_bound_keys`]: codes Windows reserves and no key sends, so that the
/// bindings can name the wheel where it presses a control.
pub const WHEEL_UP_KEY: u8 = 0x0A;
pub const WHEEL_DOWN_KEY: u8 = 0x0B;

/// The label of a mouse picture ([`mouse`]): the wheel turned either way,
/// and the mouse moved.
const WHEEL_LABEL: &str = "\u{E107}";
const MOVE_LABEL: &str = "\u{E108}";

/// Whether the mouse's buttons, wheel and movement are drawn as pictures
/// of a mouse ([`mouse`]) or named in text ("LMB", as before):
/// `LARP_PROMPT_MOUSE_ICONS=1` draws them, `0` names them; unset, they are
/// drawn with the native key icons ([`native_requested`]) only. Read once.
pub fn mouse_icons() -> bool {
    static MOUSE_ICONS: OnceLock<bool> = OnceLock::new();
    *MOUSE_ICONS.get_or_init(|| larp_core::switch::tri("LARP_PROMPT_MOUSE_ICONS").unwrap_or_else(native_requested))
}

/// Whether the prompts show the key of their action with the keyboard and
/// mouse in use (`LARP_PROMPT_ICONS`, `larp_hle::prompticons`): the icon
/// movie keeps the pad's pictures and gets icons of its own for the keys
/// and the mouse ([`use_native_icons`]). Read once.
pub fn native_requested() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_PROMPT_ICONS"))
}

/// What a key cap shows for a virtual key; `None` for a key without one.
#[cfg(test)]
fn key_label(virtual_key: u8) -> Option<&'static str> {
    key_label_with(virtual_key, mouse_icons())
}

/// [`key_label`], the mouse drawn as pictures when `mouse_icons`. Mouse
/// buttons (virtual keys 1, 2, 4, 5 and 6), the wheel's stand-ins and the
/// modifiers are there for the mouse and keyboard bindings
/// ([`use_bound_keys`]); the stand-in pad binds none of them.
fn key_label_with(virtual_key: u8, mouse_icons: bool) -> Option<&'static str> {
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const DIGITS: &str = "0123456789";
    Some(match virtual_key {
        0x01 if mouse_icons => "\u{E100}",
        0x02 if mouse_icons => "\u{E101}",
        0x04 if mouse_icons => "\u{E102}",
        0x05 if mouse_icons => "\u{E103}",
        0x06 if mouse_icons => "\u{E104}",
        WHEEL_UP_KEY if mouse_icons => "\u{E105}",
        WHEEL_DOWN_KEY if mouse_icons => "\u{E106}",
        0x01 => "LMB",
        0x02 => "RMB",
        0x04 => "MMB",
        0x05 => "M4",
        0x06 => "M5",
        WHEEL_UP_KEY => "MW\u{2191}",
        WHEEL_DOWN_KEY => "MW\u{2193}",
        VK_BACK => "\u{232B}",
        VK_TAB => "Tab",
        VK_RETURN => "\u{21B5}",
        // The right ones have caps of their own (the key page names them
        // apart too, larp-hle's `keymapscreen`): a prompt on the right Shift
        // must not read as the left one.
        0x10 | 0xA0 => "Shift",
        0xA1 => "RShift",
        0x11 | 0xA2 => "Ctrl",
        0xA3 => "RCtrl",
        0x12 | 0xA4 => "Alt",
        0xA5 => "AltGr",
        0x14 => "Caps",
        VK_ESCAPE => "Esc",
        0x20 => "Space",
        0x21 => "PgUp",
        0x22 => "PgDn",
        0x23 => "End",
        0x24 => "Home",
        VK_LEFT => "\u{2190}",
        VK_UP => "\u{2191}",
        VK_RIGHT => "\u{2192}",
        VK_DOWN => "\u{2193}",
        0x2D => "Ins",
        0x2E => "Del",
        0x70 => "F1",
        0x71 => "F2",
        0x72 => "F3",
        0x73 => "F4",
        0x74 => "F5",
        0x75 => "F6",
        0x76 => "F7",
        0x77 => "F8",
        0x78 => "F9",
        0x79 => "F10",
        0x7A => "F11",
        0x7B => "F12",
        b'0'..=b'9' => {
            let at = usize::from(virtual_key - b'0');
            DIGITS.get(at..=at)?
        }
        b'A'..=b'Z' => {
            // As the player's keyboard prints it ([`use_printed_letters`]).
            let letter = PRINTED.get().map_or(virtual_key, |p| p[usize::from(virtual_key - b'A')]);
            let at = usize::from(letter.wrapping_sub(b'A'));
            LETTERS.get(at..=at)?
        }
        _ => return None,
    })
}

/// The letter the player's keyboard prints where the US layout has each of A to Z, for
/// the letters read by their place (`larp_core::pad::LETTER_POSITIONS`): on AZERTY the
/// prompt for forward shows Z, the key pressed, not W. Unset: the US letters.
static PRINTED: OnceLock<[u8; 26]> = OnceLock::new();

/// Has the prompts name letters as `printed` gives them (`gameinput::printed_letters`).
/// Called before the hook is placed; `false` when given already.
pub fn use_printed_letters(printed: [u8; 26]) -> bool {
    PRINTED.set(printed).is_ok()
}

/// The keys F1's MOUSE AND KEYBOARD binds to each control (`bindings.ini`),
/// when it is on: the prompts show those in place of the stand-in pad's.
static BOUND_KEYS: OnceLock<Vec<(PadControl, Vec<u8>)>> = OnceLock::new();

/// Has the prompts show `keys` (each control's keys, first choice first)
/// instead of the stand-in pad's. Called before the hook is placed; `false`
/// when keys were given already. A control that none of its keys can name
/// keeps its gamepad picture, but for the right stick, which is the mouse,
/// and the wheel's left and right ([`labels_for`]) while [`mouse_icons`].
pub fn use_bound_keys(keys: Vec<(PadControl, Vec<u8>)>) -> bool {
    BOUND_KEYS.set(keys).is_ok()
}

fn input_labels(controls: &[PadControl]) -> Option<Vec<&'static str>> {
    labels_for(BOUND_KEYS.get().map(Vec::as_slice), controls, mouse_icons())
}

/// [`input_labels`] with the bound keys given: with them, a control shows
/// the first of its keys that has a label; without, the stand-in pad's key.
///
/// With the bound keys and `mouse_icons`, the mouse stands in where the
/// bindings name no key: the right stick's directions are the mouse moved,
/// and a prompt for the pad's left and right together, which the wheel
/// turns (`gameinput::mouse`), is the wheel. One mouse picture is drawn
/// once, however many controls it stands for.
fn labels_for(
    bound: Option<&[(PadControl, Vec<u8>)]>,
    controls: &[PadControl],
    mouse_icons: bool,
) -> Option<Vec<&'static str>> {
    use PadControl as C;
    if bound.is_some() && mouse_icons && controls == [C::Left, C::Right] {
        return Some(vec![WHEEL_LABEL]);
    }
    let label = |key: u8| key_label_with(key, mouse_icons);
    let mut labels: Vec<&'static str> = controls
        .iter()
        .map(|&control| match bound {
            Some(bound) => {
                let keys = || {
                    bound
                        .iter()
                        .filter(move |(bound_to, _)| *bound_to == control)
                        .flat_map(|(_, keys)| keys.iter().copied())
                };
                // The preferred key first when bound ([`PREFERRED_KEYS`]: A
                // names Enter rather than Shift, which the bindings list before it).
                let preferred = PREFERRED_KEYS
                    .iter()
                    .filter(|&&(wanted, key)| wanted == control && keys().any(|bound| bound == key))
                    .map(|&(_, key)| key);
                let moved = matches!(
                    control,
                    C::RightStickUp | C::RightStickDown | C::RightStickLeft | C::RightStickRight
                );
                preferred
                    .chain(keys())
                    .find_map(label)
                    .or_else(|| (mouse_icons && moved).then_some(MOVE_LABEL))
            }
            None => label(fallback_key(control)),
        })
        .collect::<Option<_>>()?;
    if labels.len() > 1
        && labels.iter().all(|&shown| shown == labels[0])
        && labels[0].chars().all(mouse::is_mouse)
    {
        labels.truncate(1);
    }
    Some(labels)
}

// ---------------------------------------------------------------------------
// Native key icons ([`use_native_icons`]).
// ---------------------------------------------------------------------------

/// Whether the icon movie gets icons of its own for the title's key and
/// mouse sources ([`use_native_icons`]).
static NATIVE_ICONS: OnceLock<()> = OnceLock::new();

/// Has the icon movie get an icon of its own for each key and mouse source
/// of the title, beside the pad's: for a caller that has the title pick
/// them. Called before the hook is placed; `false` when asked already.
pub fn use_native_icons() -> bool {
    NATIVE_ICONS.set(()).is_ok()
}

/// [`use_native_icons`] was called.
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "only the Windows hook adds icons"))]
pub(crate) fn native_icons_wanted() -> bool {
    NATIVE_ICONS.get().is_some()
}

/// The first icon number of the keys (`KEY_*`: the virtual key is added)
/// and of the mouse (`MOUSE_*`: the source's place after `MOUSE_LEFT`).
pub const KEY_ICONS: u32 = 0x100;
pub const MOUSE_ICONS: u32 = 0x200;
/// The title's mouse sources: `MOUSE_LEFT` (0x1000) to `MOUSE_Y` (0x100b).
const MOUSE_SOURCE: u32 = 0x1000;
const MOUSE_SOURCES: u32 = 12;
/// The title's pad sources with an icon of one button: `PAD_LUP` to `PAD_START`.
const PAD_SOURCE: u32 = 0x3000;

/// The icon number of a source parameter of the title (`KEY_*` 0..=0xff,
/// `MOUSE_*` 0x1000..=0x100b), whether the movie has it or not.
pub fn native_number(param: u32) -> Option<u32> {
    match param {
        0..=0xFF => Some(KEY_ICONS + param),
        MOUSE_SOURCE..0x100C => Some(MOUSE_ICONS + param - MOUSE_SOURCE),
        _ => None,
    }
}

/// The virtual key (or wheel stand-in) [`key_label_with`] names a mouse
/// source by.
fn mouse_key(param: u32) -> Option<u8> {
    Some(match param {
        0x1000 => 0x01,
        0x1001 => 0x02,
        0x1002 => 0x04,
        0x1003 => 0x05,
        0x1004 => 0x06,
        0x1008 => WHEEL_UP_KEY,
        0x1009 => WHEEL_DOWN_KEY,
        _ => return None,
    })
}

/// The aliases of larp-hle's key routes (`keymap`): virtual keys no
/// keyboard sends, a routed key reaches the mapper as, in the order given;
/// each shows the key it stands for (as 0xE8 shows Esc). Windows' table
/// (learn.microsoft.com "Virtual-Key Codes"): 0x97..=0x9F "Unassigned"
/// (the first nine, as before), 0x3A..=0x40 "Undefined", 0x0E..=0x0F
/// "Unassigned"; since 09/12 (the 18 were used up: `INPUT_REGULAR_RADAR`'s
/// C had none) 0x5E, 0xB8, 0xB9, 0xE0 and 0xFC (`VK_NONAME`) "Reserved" and
/// 0xE9 "OEM specific" (`VK_OEM_RESET` of the Nokia/Ericsson keyboards, no
/// PC layout sends it), and 0xF6..=0xFB (legacy Attn..Zoom keys right before
/// 0xFC `VK_NONAME`, unnamed in the title's key table and unused by PC layouts).
/// Not 0x0A/0x0B (reserved too, but [`WHEEL_UP_KEY`]
/// and [`WHEEL_DOWN_KEY`] here) nor 0x07 (reserved, kept out with the
/// mouse's keys). The title's key table names none (larp-hle's test
/// `aliases_are_no_real_key`). The one list: larp-hle's `keymap` takes it.
pub const KEY_ALIAS_CODES: [u32; 38] = [
    0x97, 0x98, 0x99, 0x9A, 0x9B, 0x9C, 0x9D, 0x9E, 0x9F, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x0E, 0x0F, 0x5E, 0xB8,
    0xB9, 0xE0, 0xFC, 0xE9, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xE3, 0xE4, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB,
];
/// The key each alias stands for (0 = not given), by its place in [`KEY_ALIAS_CODES`].
static KEY_ALIASES: [AtomicU32; KEY_ALIAS_CODES.len()] = [const { AtomicU32::new(0) }; KEY_ALIAS_CODES.len()];

fn alias_cell(param: u32) -> Option<&'static AtomicU32> {
    KEY_ALIASES.get(KEY_ALIAS_CODES.iter().position(|&c| c == param)?)
}

/// larp-hle's `keymap` gives an alias: its icon shows `key`.
pub fn set_key_alias(alias: u32, key: u32) {
    if let Some(cell) = alias_cell(alias) {
        cell.store(key, Ordering::Relaxed);
    }
}

fn key_alias(param: u32) -> Option<u32> {
    let cell = alias_cell(param)?;
    match cell.load(Ordering::Relaxed) {
        0 => None,
        key => Some(key),
    }
}

/// What the icon of a source parameter shows: the key's name as a key cap
/// shows it, or a mouse picture ([`mouse_icons`]). `None` for a source
/// without one (the extra mouse buttons 3 to 5, keys without a name).
pub fn native_label(param: u32) -> Option<&'static str> {
    const NUMPAD: [&str; 10] = ["Num0", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9"];
    let mouse = mouse_icons();
    match param {
        // A routed key (larp-hle `keymap`): the key it stands for, before
        // any arm a code of the alias list could fall in.
        _ if key_alias(param).is_some() => native_label(key_alias(param)?),
        0x100A | 0x100B => Some(if mouse { MOVE_LABEL } else { "Mouse" }),
        MOUSE_SOURCE..0x100C => key_label_with(mouse_key(param)?, mouse),
        // Not keys of the title's table: the mouse's virtual keys and the
        // wheel's stand-ins.
        0x01..=0x07 | 0x0A | 0x0B => None,
        0x13 => Some("Pause"),
        0x2C => Some("PrtSc"),
        0x60..=0x69 => NUMPAD.get(usize::try_from(param - 0x60).ok()?).copied(),
        0x6A => Some("Num*"),
        0x6B => Some("Num+"),
        0x6D => Some("Num-"),
        0x6E => Some("Num."),
        0x6F => Some("Num/"),
        0x90 => Some("NumLk"),
        0x91 => Some("ScrLk"),
        0xBA => Some(";"),
        0xBB => Some("="),
        0xBC => Some(","),
        0xBD => Some("-"),
        0xBE => Some("."),
        0xBF => Some("/"),
        0xC0 => Some("`"),
        0xDB => Some("["),
        0xDC => Some("\\"),
        0xDD => Some("]"),
        0xDE => Some("'"),
        0xFD => Some("Num\u{21B5}"),
        // Esc as the pause actions get it outside the menus (larp-hle's
        // `keymap::KEY_ESC_GAME`: an unassigned virtual key).
        0xE8 => Some("Esc"),
        0..=0xFF => key_label_with(u8::try_from(param).ok()?, mouse),
        _ => None,
    }
}

/// The width in twips of the cell the key cap of `param` is drawn in: the
/// wide cells of `gta6_pc_keycaps` for the keys its 80 px and 120 px SVGs
/// picture (Space, Enter and Backspace; Tab, Caps, Shift, Ctrl, Alt, Home,
/// Pause, PrtSc and ScrLk), else the 64 px cell. A routed key (an alias)
/// takes the cell of the key it shows.
fn key_cell_twips(param: u32) -> i32 {
    #[cfg(any(windows, test))]
    if rdr2_pack::enabled() && let Some(cell) = rdr2_pack::key_cell(param) { return cell; }
    let key = key_alias(param).unwrap_or(param);
    match key {
        // Backspace (0x08), Enter (0x0D) and Space (0x20).
        0x08 | 0x0D | 0x20 => WIDE_CELL_120_TWIPS,
        // Tab, Shift, Ctrl, Alt, Pause, Caps, Home, PrtSc, ScrLk and the right
        // modifiers (0x10..=0x12, 0x13, 0x14, 0x24, 0x2C, 0x91, 0xA0..=0xA5).
        0x09 | 0x10 | 0x11 | 0x12 | 0x13 | 0x14 | 0x24 | 0x2C | 0x91 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 => WIDE_CELL_80_TWIPS,
        _ => CELL_TWIPS,
    }
}

/// The width in pixels of the art of the native icon `number`
/// (`Main_Button_<number>`): the wide key caps of `gta6_pc_keycaps` take
/// their cell (80 or 120 px) plus the 16 px gap after the cap ([`WIDE_CAP_GAP_TWIPS`]);
/// `None` for the stock 64 px cell (and for any number that is not a key's).
pub fn wide_icon_width(number: u32) -> Option<f32> {
    let param = number.checked_sub(KEY_ICONS)?;
    if param > 0xFF {
        return None;
    }
    let cell = key_cell_twips(param);
    (cell != CELL_TWIPS).then(|| (cell + WIDE_CAP_GAP_TWIPS) as f32 / 20.0)
}

// Only unambiguous art generated by this process supplies measurements.
static NATIVE_INK: std::sync::LazyLock<std::sync::RwLock<HashMap<u32, Option<[f64; 4]>>>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(HashMap::new()));

/// Use the live draw's resolved class, not a binding ID.
pub fn native_icon_ink_twips(number: u32) -> Option<[f64; 4]> {
    NATIVE_INK.try_read().ok()?.get(&number).copied().flatten()
}

/// The native icon numbers the movie was given (bits of `0x100..0x700`:
/// keys, mouse, combined, and their round variants [`RING_ICONS`]).
static NATIVE_DRAWN: [AtomicU64; 24] = [const { AtomicU64::new(0) }; 24];

/// The round variants of the native icons whose own cap is square (keys,
/// the arrows' and halves' combined icons): `Main_Button_<n + RING_SHIFT>`,
/// in the round cap of the title's own buttons (the white disc and black
/// ring of `Main_Button_30`). The title frames an icon in a round ring of
/// its own (a hold prompt's progress ring, `rockstar.input_icons.InputIconV2`)
/// sized for those round buttons: the square cap's corners cross it.
/// larp-hle's `keymapscreen` reads the frame off the icon draw (`0x2a52d80`)
/// and asks [`ring_icon`]. Keys `0x400..0x500`, mouse `0x500..`, combined
/// `0x600..0x700`; a mouse picture and a round combined icon have none
/// (already round).
pub const RING_SHIFT: u32 = 0x300;
/// The first icon number of the round variants.
pub const RING_ICONS: u32 = KEY_ICONS + RING_SHIFT;

/// The round variant's number of a native icon (key, mouse, combined),
/// whether the movie has it or not; `None` for any other number (a pad
/// icon, a round variant).
pub fn ring_number(number: u32) -> Option<u32> {
    (KEY_ICONS..RING_ICONS).contains(&number).then_some(number + RING_SHIFT)
}

/// The icon to draw inside the title's round ring in place of `number`:
/// its round variant, when the movie has one. `None` keeps `number` (a pad
/// icon, a picture that is round already, a movie without the variants).
pub fn ring_icon(number: u32) -> Option<u32> {
    ring_number(number).filter(|&round| drawn(round))
}

fn drawn(number: u32) -> bool {
    drawn_bit(number).is_some_and(|(word, bit)| NATIVE_DRAWN[word].load(Ordering::Relaxed) & bit != 0)
}

/// The first icon number of the combined icons: the keys of one axis
/// action in one cap (`W` over `A S D`, `\u{2190} \u{2192}`, the mouse
/// moved), as the title's own combined pad icons 10 and 11 (`0x22d9860`).
pub const COMBO_ICONS: u32 = 0x300;
const MOST_COMBOS: usize = 0x100;
/// Between the keys of a combined icon.
const THIN_SPACE: char = '\u{2009}';

/// One combined icon (`COMBO_ICONS + index`): its keys in the order up,
/// left, down, right of the axis or stick it moves, and whether it is a key
/// cluster: the four keys of a whole stick in the keys' square cap (`W`
/// over `A S D`, as on the keyboard), for a text's whole-stick group
/// ([`native_key_cluster`]). The same four keys without `cluster` are the
/// round stick icon of the stick minigames' HUD ([`round_combo`]).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Combo {
    keys: Vec<u32>,
    cluster: bool,
}

/// The combined icons, for icon `COMBO_ICONS + index`.
static COMBOS: OnceLock<Vec<Combo>> = OnceLock::new();

/// The combined icons always drawn: the arrows (`0x300`), their halves,
/// WASD (`0x303`, round: the stick), its halves (`0x304` `A D`, `0x305`
/// `W S`), the mouse moved (`MOUSE_X` with `MOUSE_Y`, `0x306`) and WASD as
/// a key cluster (`0x307`, square: a whole-left-stick token of a text).
fn default_combos() -> Vec<Combo> {
    let combo = |keys: &[u32], cluster: bool| Combo { keys: keys.to_vec(), cluster };
    vec![
        combo(&[0x26, 0x25, 0x28, 0x27], false),
        combo(&[0x25, 0x27], false),
        combo(&[0x26, 0x28], false),
        combo(&[0x57, 0x41, 0x53, 0x44], false),
        combo(&[0x41, 0x44], false),
        combo(&[0x57, 0x53], false),
        combo(&[0x100A, 0x100B], false),
        combo(&[0x57, 0x41, 0x53, 0x44], true),
    ]
}

/// A combined icon of four keys in the keys' square cap: a cluster, or the
/// arrows (square already, [`round_combo`]).
fn square_four(index: usize, combo: &Combo) -> bool {
    combo.keys.len() == 4 && (combo.cluster || !round_combo(index, &combo.keys, false))
}

/// The default combined icons and one for each key set of `extra` (2 to 4
/// keys, up, left, down, right), at most [`MOST_COMBOS`]; four keyboard
/// keys also get their key cluster, unless a square icon of the same four
/// keys exists (the arrows').
fn combos_with(extra: Vec<Vec<u32>>) -> Vec<Combo> {
    let mut all = default_combos();
    let push = |all: &mut Vec<Combo>, combo: Combo| {
        if !all.contains(&combo) && all.len() < MOST_COMBOS {
            all.push(combo);
        }
    };
    for keys in extra {
        if !(2..=4).contains(&keys.len()) {
            continue;
        }
        let keyboard = keys.len() == 4 && keys.iter().all(|&key| key < MOUSE_SOURCE);
        push(&mut all, Combo { keys: keys.clone(), cluster: false });
        if keyboard && !all.iter().enumerate().any(|(index, c)| c.keys == keys && square_four(index, c)) {
            push(&mut all, Combo { keys, cluster: true });
        }
    }
    all
}

/// Has the icon movie get a combined icon for each key set too (2 to 4
/// keys in the order up, left, down, right: the axis bindings of the
/// per-action key table, and each context's sticks), besides the default
/// ones; four keyboard keys also as a key cluster. Called before the movie
/// is drawn; `false` when sets were given already.
pub fn use_native_combos(combos: Vec<Vec<u32>>) -> bool {
    COMBOS.set(combos_with(combos)).is_ok()
}

fn combos() -> &'static [Combo] {
    COMBOS.get_or_init(default_combos)
}

/// The drawn combined icon whose keys are all among `params` (the one of
/// most keys), with its keys. Never a key cluster (a whole stick's keys
/// give the round stick icon here, as the minigames' HUD shows it).
pub fn native_combo(params: &[u32]) -> Option<(u32, &'static [u32])> {
    combos()
        .iter()
        .enumerate()
        .filter(|(_, combo)| !combo.cluster && combo.keys.iter().all(|key| params.contains(key)))
        .filter_map(|(index, combo)| {
            let number = COMBO_ICONS + u32::try_from(index).ok()?;
            drawn(number).then_some((number, combo.keys.as_slice()))
        })
        .max_by_key(|(_, keys)| keys.len())
}

/// The drawn key cluster of exactly `keys` (a whole stick's four keys, in
/// the order up, left, down, right): one square key cap, `W` over `A S D`
/// (the arrows' own `0x300` for the arrows). `None` when the movie has none.
pub fn native_key_cluster(keys: &[u32]) -> Option<u32> {
    combos()
        .iter()
        .enumerate()
        .filter(|&(index, combo)| combo.keys == keys && square_four(index, combo))
        .find_map(|(index, _)| {
            let number = COMBO_ICONS + u32::try_from(index).ok()?;
            drawn(number).then_some(number)
        })
}

/// The rows a combined icon shows: the mouse moved once; four keys as a
/// cross (up over left, down, right); else one row.
fn combo_rows(texts: &[&str]) -> (Vec<String>, bool) {
    let thin = THIN_SPACE.to_string();
    let mouse_only = texts.iter().flat_map(|text| text.chars()).all(mouse::is_mouse);
    if mouse_only {
        let mut unique: Vec<&str> = Vec::new();
        for text in texts {
            if !unique.contains(text) {
                unique.push(text);
            }
        }
        return (vec![unique.concat()], true);
    }
    match texts {
        [up, rest @ ..] if texts.len() == 4 => (vec![(*up).to_owned(), rest.join(&thin)], false),
        _ => (vec![texts.join(&thin)], false),
    }
}

fn drawn_bit(number: u32) -> Option<(usize, u64)> {
    let at = usize::try_from(number.checked_sub(KEY_ICONS)?).ok()?;
    (at < 64 * NATIVE_DRAWN.len()).then(|| (at / 64, 1u64 << (at % 64)))
}

/// The icon of a source parameter of the title, when the icon movie the
/// title loaded has it ([`use_native_icons`]).
pub fn native_icon(param: u32) -> Option<u32> {
    let number = native_number(param)?;
    let (word, bit) = drawn_bit(number)?;
    (NATIVE_DRAWN[word].load(Ordering::Relaxed) & bit != 0).then_some(number)
}

/// What a combined or single native icon shows, for the logs (mouse
/// pictures named).
pub fn native_icon_text(number: u32) -> String {
    let name = |param: u32| {
        native_label(param).map_or_else(
            || format!("{param:#x}"),
            |text| if text.chars().all(mouse::is_mouse) { "mouse picture".to_owned() } else { text.to_owned() },
        )
    };
    // A round variant shows what its icon shows.
    if (RING_ICONS..RING_ICONS + RING_SHIFT).contains(&number) {
        return native_icon_text(number - RING_SHIFT);
    }
    if number >= COMBO_ICONS {
        let combo = usize::try_from(number - COMBO_ICONS).ok().and_then(|at| combos().get(at));
        return combo.map_or_else(String::new, |combo| combo.keys.iter().map(|&k| name(k)).collect::<Vec<_>>().join(" "));
    }
    let param = if number >= MOUSE_ICONS { MOUSE_SOURCE + number - MOUSE_ICONS } else { number - KEY_ICONS };
    name(param)
}

/// The pad control a pad source parameter of the title (`PAD_LUP` ..
/// `PAD_START`) is (table `0x619d170` of Series 1.0.2.1).
fn pad_control(param: u32) -> Option<PadControl> {
    use PadControl as C;
    const CONTROLS: [PadControl; 16] = [
        C::Up, C::Right, C::Down, C::Left, C::Y, C::B, C::A, C::X,
        C::LeftShoulder, C::LeftTrigger, C::LeftStick, C::RightShoulder, C::RightTrigger, C::RightStick,
        C::View, C::Menu,
    ];
    CONTROLS.get(usize::try_from(param.checked_sub(PAD_SOURCE)?).ok()?).copied()
}

/// The title's source parameter a virtual key of the stand-in pad's binds is.
fn key_param(virtual_key: u8) -> u32 {
    match virtual_key {
        0x01 => 0x1000,
        0x02 => 0x1001,
        0x04 => 0x1002,
        0x05 => 0x1003,
        0x06 => 0x1004,
        WHEEL_UP_KEY => 0x1008,
        WHEEL_DOWN_KEY => 0x1009,
        key => u32::from(key),
    }
}

/// The key a control's fallback icon shows first when it is among the
/// control's bound keys: A confirms, so it names Enter rather than Shift
/// (sprint), which the bindings list before it.
const PREFERRED_KEYS: &[(PadControl, u8)] = &[(PadControl::A, VK_RETURN)];

/// While the keyboard's stand-in pad binds keys: the icon of the first key
/// it binds to a pad source (the preferred key first), when the movie has
/// that icon; with the key's source parameter.
pub fn virtual_pad_icon(pad_param: u32) -> Option<(u32, u32)> {
    virtual_pad_icon_with(pad_param, BOUND_KEYS.get().map(Vec::as_slice), native_icon)
}

fn virtual_pad_icon_with(
    pad_param: u32,
    bound: Option<&[(PadControl, Vec<u8>)]>,
    icon: impl Fn(u32) -> Option<u32>,
) -> Option<(u32, u32)> {
    let control = pad_control(pad_param)?;
    let keys: Vec<u8> = match bound {
        Some(bound) => {
            let all = bound
                .iter()
                .filter(|(to, _)| *to == control)
                .flat_map(|(_, keys)| keys.iter().copied())
                .collect::<Vec<_>>();
            PREFERRED_KEYS
                .iter()
                .filter(|&&(wanted, key)| wanted == control && all.contains(&key))
                .map(|&(_, key)| key)
                .chain(all.iter().copied())
                .collect()
        }
        None => vec![fallback_key(control)],
    };
    keys.into_iter()
        .map(key_param)
        .find_map(|param| Some((icon(param)?, param)))
}

/// `movie` (the icon movie, as the style drew it) with an icon of its own
/// for each key and mouse source that has a label ([`native_label`]) whose
/// characters `glyph` (or the mouse pictures) has; the count added.
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "only the Windows hook adds icons"))]
pub(crate) fn add_native_icons(
    movie: &[u8],
    glyph: &dyn Fn(char) -> Option<Glyph>,
) -> Result<(Vec<u8>, usize), &'static str> {
    let mut asked = HashSet::new();
    let mut glyphs: HashMap<char, Glyph> = HashMap::new();
    glyphs.insert(
        THIN_SPACE,
        Glyph {
            contours: Vec::new(),
            advance_ems: 0.3,
        },
    );
    let mut ask = |text: &str, glyphs: &mut HashMap<char, Glyph>| {
        for character in text.chars() {
            if asked.insert(character) {
                let found = if mouse::is_mouse(character) { mouse::glyph(character) } else { glyph(character) };
                if let Some(found) = found {
                    glyphs.insert(character, found);
                }
            }
        }
    };
    let mut icons = Vec::new();
    for param in (0..=0xFF).chain(MOUSE_SOURCE..MOUSE_SOURCE + MOUSE_SOURCES) {
        if rdr2_pack::enabled() && let Some(number) = native_number(param)
            && let Some(art) = rdr2_pack::key(number,param)
        {
            // Preserve the title's hold ring and use the prebaked legend in its round cap.
            if param < MOUSE_SOURCE {
                icons.extend(ring_variant(number, false, || rdr2_pack::ring_legend(&art)));
            }
            icons.push(art);
            continue;
        }
        let (Some(number), Some(text)) = (native_number(param), native_label(param)) else {
            continue;
        };
        ask(text, &mut glyphs);
        // A mouse picture is round (the title's stick and face buttons); a
        // key keeps its square cap.
        let round = text.chars().all(mouse::is_mouse);
        // The wide key caps of `gta6_pc_keycaps` take their own, wider cell.
        let cell = if round { CELL_TWIPS } else { key_cell_twips(param) };
        let Some(label) = label_in_cell(&[text], &glyphs, round, cell) else {
            continue;
        };
        icons.push(capped_in(number, round, cell, label));
        // Inside the title's round ring, a key's cap is round too.
        icons.extend(ring_variant(number, round, || label_in(&[text], &glyphs, true)));
    }
    for (index, combo) in combos().iter().enumerate() {
        if rdr2_pack::enabled() && let Ok(index) = u32::try_from(index)
            && let Some(art) = rdr2_pack::combo(COMBO_ICONS+index,&combo.keys)
        {
            icons.push(art);
            continue;
        }
        let Some(texts) = combo.keys.iter().map(|&key| native_label(key)).collect::<Option<Vec<&str>>>() else {
            continue;
        };
        let (rows, mouse_only) = combo_rows(&texts);
        for row in &rows {
            ask(row, &mut glyphs);
        }
        // A key cluster keeps the keys' square cap (and gets the round variant for the ring).
        let round = !combo.cluster && round_combo(index, &combo.keys, mouse_only);
        let (Ok(index), Some(label)) = (u32::try_from(index), label_rows(&rows, &glyphs, mouse_only, round)) else {
            continue;
        };
        icons.push(capped(COMBO_ICONS + index, round, label));
        icons.extend(ring_variant(COMBO_ICONS + index, round, || label_rows(&rows, &glyphs, mouse_only, true)));
    }
    let measure = std::env::var_os("LARP_PROMPT_SHARED_AUTO").is_some_and(|v| v == "1")
        && std::env::var_os("LARP_PROMPT_ASSET_EDGE_AUTO").is_some_and(|v| v == "1");
    let (out, added) = native::add_icons_with_ink(movie, &icons, rdr2_pack::center_pivot_wanted(), measure)?;
    if measure {
        let mut paint = NATIVE_INK.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        for entry in &added {
            paint.entry(entry.number)
                .and_modify(|p| { if *p != entry.rect { *p = None; } })
                .or_insert(entry.rect);
        }
    }
    for entry in &added {
        let number = entry.number;
        if let Some((word, bit)) = drawn_bit(number) {
            NATIVE_DRAWN[word].fetch_or(bit, Ordering::Relaxed);
        }
    }
    Ok((out, added.len()))
}

/// Whether a combined icon gets the round cap: the mouse moved (`0x306`),
/// and the four keys of a whole stick other than the arrows (`0x303` WASD,
/// and a stick the user moved to other keys: what the stick minigames' HUD
/// shows for the left stick, larp-hle's `prompticons`). The arrows and the
/// two-key halves keep the keys' square, as the key clusters do (the caller
/// leaves them square: [`Combo::cluster`]).
fn round_combo(index: usize, keys: &[u32], mouse_only: bool) -> bool {
    mouse_only || (keys.len() == 4 && index != 0)
}

/// The round variant ([`RING_SHIFT`]) of the native icon `number` when its
/// own cap is square (`round` false): the round cap with `round_label`, the
/// same characters placed for the round cap (centred, the label's box
/// inside [`ROUND_LABEL_RADIUS_TWIPS`]). `None` for a round icon, a number
/// without a variant, or a label that cannot be placed.
fn ring_variant(
    number: u32,
    round: bool,
    round_label: impl FnOnce() -> Option<Vec<Contour>>,
) -> Option<native::NewIcon> {
    if round {
        return None;
    }
    let ring = ring_number(number)?;
    Some(capped(ring, true, round_label()?))
}

/// A new icon: the white cap (round or square) under the black label, the
/// round one with the title's black ring in the label's shape.
fn capped(number: u32, round: bool, label: Vec<Contour>) -> native::NewIcon {
    capped_in(number, round, CELL_TWIPS, label)
}

/// [`capped`] in a cell `cell_twips` wide: a wide key cap
/// ([`WIDE_CELL_80_TWIPS`], [`WIDE_CELL_120_TWIPS`]) or the stock 64 px one.
/// A round cap is always the 64 px cell's.
fn capped_in(number: u32, round: bool, cell_twips: i32, label: Vec<Contour>) -> native::NewIcon {
    if round {
        let mut black = round_ring();
        black.extend(label);
        native::NewIcon {
            number,
            cap: vec![circle(ROUND_DISC_TWIPS, true)],
            label: black,
            tones: Vec::new(),
            bounds: None,
            center_wide_cap: false,
        }
    } else {
        // Record the wide logical cell (including the gap) in the bounds
        // metadata. The painter sees just the visible rounded cap.
        let bounds = (cell_twips != CELL_TWIPS).then(|| [0, 0, cell_twips + WIDE_CAP_GAP_TWIPS, CELL_TWIPS]);
        native::NewIcon {
            number,
            cap: vec![cap_in(cell_twips)],
            label,
            tones: Vec::new(),
            bounds,
            center_wide_cap: false,
        }
    }
}

/// A circle round the cell's middle, of 8 quadratic arcs: clockwise on the
/// screen (y down) for a filled contour, the other way for a hole.
fn circle(radius: i32, clockwise: bool) -> Contour {
    let middle = f64::from(CELL_TWIPS) / 2.0;
    let r = f64::from(radius);
    // The control point of a 45-degree arc: on its middle line, at r / cos 22.5.
    let reach = r / std::f64::consts::FRAC_PI_8.cos();
    // Inside the cell by construction, so the conversion keeps the value.
    #[expect(clippy::cast_possible_truncation, reason = "a position inside one icon cell")]
    let at = |radius: f64, angle: f64| Point {
        x: (middle + radius * angle.cos()).round() as i32,
        y: (middle + radius * angle.sin()).round() as i32,
    };
    let step = if clockwise { std::f64::consts::FRAC_PI_4 } else { -std::f64::consts::FRAC_PI_4 };
    let start = at(r, 0.0);
    let mut edges: Vec<Edge> = (0..8)
        .map(|k| {
            let from = f64::from(k) * step;
            Edge::Curve {
                control: at(reach, from + step / 2.0),
                to: at(r, from + step),
            }
        })
        .collect();
    // The last arc ends exactly where the circle starts (closed).
    if let Some(Edge::Curve { to, .. }) = edges.last_mut() {
        *to = start;
    }
    Contour { start, edges }
}

/// The title's black ring of the round buttons: the outer circle filled,
/// the inner one a hole.
fn round_ring() -> Vec<Contour> {
    let [inner, outer] = ROUND_RING_TWIPS;
    vec![circle(outer, true), circle(inner, false)]
}

/// The key cap: a rounded square, clockwise.
fn cap() -> Contour {
    cap_in(CELL_TWIPS)
}

/// The key cap in a cell `cell_twips` wide, clockwise: the 64 px cell's
/// rounded square (59 px, 2.5 px from the edges, corners of 11 px), or a wide
/// cap of `gta6_pc_keycaps` (4 px from the edges, 56 px tall, corners of
/// 7 px), wider than tall.
fn cap_in(cell_twips: i32) -> Contour {
    let (low, high, top, bottom, radius) = if cell_twips == CELL_TWIPS {
        let low = CAP_MARGIN_TWIPS;
        (low, CELL_TWIPS - low, low, CELL_TWIPS - low, CAP_RADIUS_TWIPS)
    } else {
        let low = WIDE_CAP_MARGIN_TWIPS;
        (
            low,
            cell_twips - low,
            low,
            low + WIDE_CAP_HEIGHT_TWIPS,
            WIDE_CAP_RADIUS_TWIPS,
        )
    };
    let (near_x, far_x) = (low + radius, high - radius);
    let (near_y, far_y) = (top + radius, bottom - radius);
    let point = |x, y| Point { x, y };
    let corner = |cx, cy, x, y| Edge::Curve {
        control: point(cx, cy),
        to: point(x, y),
    };
    Contour {
        start: point(near_x, top),
        edges: vec![
            Edge::Line(point(far_x, top)),
            corner(high, top, high, near_y),
            Edge::Line(point(high, far_y)),
            corner(high, bottom, far_x, bottom),
            Edge::Line(point(near_x, bottom)),
            corner(low, bottom, low, far_y),
            Edge::Line(point(low, near_y)),
            corner(low, top, near_x, top),
        ],
    }
}

/// The labels of `keys` placed in the cell, from `glyphs`: in one row, or
/// in two rows of two keys for four. `None` when a character has no glyph.
fn label(keys: &[&str], glyphs: &HashMap<char, Glyph>) -> Option<Vec<Contour>> {
    label_in(keys, glyphs, false)
}

/// [`label`], for the `round` cap ([`capped`]) or the square one.
fn label_in(keys: &[&str], glyphs: &HashMap<char, Glyph>, round: bool) -> Option<Vec<Contour>> {
    label_in_cell(keys, glyphs, round, CELL_TWIPS)
}

/// [`label_in`] in a cell `cell_twips` wide: the label is centred in it.
fn label_in_cell(keys: &[&str], glyphs: &HashMap<char, Glyph>, round: bool, cell_twips: i32) -> Option<Vec<Contour>> {
    let rows: Vec<String> = if keys.len() == 4 {
        keys.chunks(2).map(<[&str]>::concat).collect()
    } else {
        vec![keys.concat()]
    };
    // A label of mouse pictures alone fills the room: no letter beside it
    // to match.
    let mouse_only = keys.iter().flat_map(|key| key.chars()).all(mouse::is_mouse);
    label_rows_cell(&rows, glyphs, mouse_only, round, cell_twips)
}

/// `rows` of text placed in the cell, each row centred, from `glyphs`; as
/// large as the room allows when `mouse_only`, else no taller than
/// [`TALLEST_ROW_TWIPS`] a row. In the `round` cap the mouse is
/// [`ROUND_MOUSE_TWIPS`] tall and the label's box stays inside
/// [`ROUND_LABEL_RADIUS_TWIPS`]. `None` when a character has no glyph.
fn label_rows(rows: &[String], glyphs: &HashMap<char, Glyph>, mouse_only: bool, round: bool) -> Option<Vec<Contour>> {
    label_rows_cell(rows, glyphs, mouse_only, round, CELL_TWIPS)
}

/// [`label_rows`] in a cell `cell_twips` wide (the cell is always 64 px
/// tall): a wide cap's label has the wider room.
fn label_rows_cell(
    rows: &[String],
    glyphs: &HashMap<char, Glyph>,
    mouse_only: bool,
    round: bool,
    cell_twips: i32,
) -> Option<Vec<Contour>> {
    // Each row's contours, x from the row's start, y down from the first
    // row's baseline.
    let mut placed: Vec<Vec<Contour<EmPoint>>> = Vec::new();
    let mut down = 0.0;
    for row in rows {
        let mut contours = Vec::new();
        let mut pen = 0.0;
        for character in row.chars() {
            let glyph = glyphs.get(&character)?;
            let place = |[x, y]: EmPoint| [x + pen, down - y];
            contours.extend(glyph.contours.iter().map(|contour| contour.map(place)));
            pen += glyph.advance_ems;
        }
        placed.push(contours);
        down += ROW_EMS;
    }
    let extent = |contours: &[Contour<EmPoint>], axis: usize| {
        contours
            .iter()
            .flat_map(Contour::points)
            .fold((f64::MAX, f64::MIN), |(low, high), point| {
                (low.min(point[axis]), high.max(point[axis]))
            })
    };
    let widths: Vec<(f64, f64)> = placed.iter().map(|row| extent(row, 0)).collect();
    let heights: Vec<(f64, f64)> = placed.iter().map(|row| extent(row, 1)).collect();
    let widest = widths
        .iter()
        .map(|(low, high)| high - low)
        .fold(0.0, f64::max);
    let tallest_row = heights
        .iter()
        .map(|(low, high)| high - low)
        .fold(0.0, f64::max);
    let (top, bottom) = heights
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), &(a, b)| {
            (low.min(a), high.max(b))
        });
    if !(widest > 0.0 && tallest_row > 0.0) {
        return None;
    }
    let room = f64::from(cell_twips - 2 * LABEL_MARGIN_TWIPS);
    let tallest = match (mouse_only, round) {
        (true, true) => ROUND_MOUSE_TWIPS,
        (true, false) => room,
        (false, _) => TALLEST_ROW_TWIPS,
    };
    let mut scale = (room / widest)
        .min(room / (bottom - top))
        .min(tallest / tallest_row);
    if round {
        // The box's corners inside the ring.
        scale = scale.min(ROUND_LABEL_RADIUS_TWIPS / (widest / 2.0).hypot((bottom - top) / 2.0));
    }
    let middle_x = f64::from(cell_twips) / 2.0;
    let middle_y = f64::from(CELL_TWIPS) / 2.0;
    let mut contours = Vec::new();
    for (row, (low, high)) in placed.iter().zip(&widths) {
        // Inside the cell by construction, so the conversion keeps the value.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a position inside one icon cell"
        )]
        let twips = |[x, y]: EmPoint| Point {
            x: (middle_x + (x - (low + high) / 2.0) * scale).round() as i32,
            y: (middle_y + (y - (top + bottom) / 2.0) * scale).round() as i32,
        };
        contours.extend(row.iter().map(|contour| contour.map(twips)));
    }
    Some(contours)
}

/// The icon number a class name ends in, after its last `_`.
fn icon_number(name: &[u8]) -> Option<u32> {
    let digits = name.get(name.iter().rposition(|&byte| byte == b'_')? + 1..)?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// The shapes a sprite places, back to front, when it is one still frame of
/// placements; `None` when it changes over time or masks.
fn still_shapes(sprite: &Sprite) -> Option<Vec<u16>> {
    let mut placed: Vec<(Depth, u16)> = sprite
        .placements
        .iter()
        .map(|placement| match placement.change {
            Change::Place(character) if placement.frame == 0 => Some((placement.depth, character)),
            Change::Place(_)
            | Change::Mask(_)
            | Change::Replace(_)
            | Change::Modify
            | Change::Remove
            | Change::Unread => None,
        })
        .collect::<Option<_>>()?;
    placed.sort_unstable();
    if placed.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    Some(placed.into_iter().map(|(_, shape)| shape).collect())
}

/// The controls an icon number pictures.
fn controls(number: u32) -> Option<&'static [PadControl]> {
    ICONS
        .iter()
        .find(|(known, _)| *known == number)
        .map(|(_, controls)| *controls)
}

/// How many times each character is placed, anywhere in a movie. `None`
/// when a placement does not say what it places.
fn uses(sprites: &[Sprite], timeline: &[Placement]) -> Option<HashMap<u16, u32>> {
    let mut uses = HashMap::new();
    let placements = sprites
        .iter()
        .flat_map(|sprite| &sprite.placements)
        .chain(timeline);
    for placement in placements {
        match placement.change {
            Change::Place(character) | Change::Mask(character) | Change::Replace(character) => {
                *uses.entry(character).or_insert(0) += 1;
            }
            Change::Modify | Change::Remove => {}
            Change::Unread => return None,
        }
    }
    Some(uses)
}

/// Why a movie was not redrawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It is not the icon movie.
    NotIconMovie,
    /// It is the icon movie, but it places something this module cannot read.
    Unreadable,
    /// It is the icon movie, but no icon of it could be drawn: a glyph is
    /// missing, or a shape is drawn elsewhere too.
    NothingDrawn,
}

/// The icon movie, read: the movie, and each icon that may be drawn anew,
/// as its number and its shapes back to front. An icon is left out when a
/// shape of it is drawn elsewhere too, or is not one shape this module
/// writes.
struct Icons<'a> {
    movie: Movie<'a>,
    icons: Vec<(u32, Vec<u16>)>,
}

/// Reads `movie` as the icon movie.
fn read_icons(movie: &[u8]) -> Result<Icons<'_>, Refusal> {
    let movie = Movie::parse(movie).ok_or(Refusal::NotIconMovie)?;
    // The class table first: it alone tells most movies apart. The first
    // class of each known number names that icon's sprite.
    let mut numbers = HashSet::new();
    let mut wanted: HashMap<u16, u32> = HashMap::new();
    for (sprite, name) in movie.classes().ok_or(Refusal::NotIconMovie)? {
        let Some(number) = icon_number(name).filter(|&n| controls(n).is_some()) else {
            continue;
        };
        if numbers.insert(number) {
            wanted.entry(sprite).or_insert(number);
        }
    }
    let has_icon = |button: PadControl| {
        ICONS
            .iter()
            .any(|&(number, controls)| controls == [button] && numbers.contains(&number))
    };
    if numbers.len() < FEWEST_ICONS || !FACE_BUTTONS.into_iter().all(has_icon) {
        return Err(Refusal::NotIconMovie);
    }
    if movie.defines_buttons() {
        return Err(Refusal::Unreadable);
    }
    let sprites = movie.sprites().ok_or(Refusal::Unreadable)?;
    let timeline = movie.timeline().ok_or(Refusal::Unreadable)?;
    let uses = uses(&sprites, &timeline).ok_or(Refusal::Unreadable)?;
    let mut icons: Vec<(u32, Vec<u16>)> = sprites
        .iter()
        .filter_map(|sprite| Some((wanted.remove(&sprite.id)?, still_shapes(sprite)?)))
        .collect();
    if icons.iter().filter(|(_, shapes)| shapes.len() >= 2).count() < FEWEST_ICONS {
        return Err(Refusal::NotIconMovie);
    }
    let definitions = movie.shape_counts();
    icons.retain(|(_, shapes)| {
        shapes
            .iter()
            .all(|shape| uses.get(shape) == Some(&1) && definitions.get(shape) == Some(&1))
    });
    Ok(Icons { movie, icons })
}

/// `movie` with each known icon drawn as a key cap, labelled with `glyph`'s
/// outlines, and the mouse pictures' own ([`mouse::glyph`]).
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only the Windows hook draws key caps")
)]
pub(crate) fn key_caps(
    movie: &[u8],
    glyph: &dyn Fn(char) -> Option<Glyph>,
) -> Result<Vec<u8>, Refusal> {
    let Icons { movie, icons } = read_icons(movie)?;
    // The mouse pictures are drawn here; no font is asked for them.
    let glyph = |character: char| {
        if mouse::is_mouse(character) {
            mouse::glyph(character)
        } else {
            glyph(character)
        }
    };
    // The font is asked for each character once.
    let mut asked = HashSet::new();
    let mut glyphs: HashMap<char, Glyph> = HashMap::new();
    for character in icons
        .iter()
        .filter_map(|&(number, _)| input_labels(controls(number)?))
        .flatten()
        .flat_map(str::chars)
    {
        if asked.insert(character)
            && let Some(found) = glyph(character)
        {
            glyphs.insert(character, found);
        }
    }
    let mut bodies: Vec<ShapeBody> = Vec::new();
    for (number, shapes) in &icons {
        // The back shape becomes the cap, the next one the label, and any
        // further ones nothing.
        let [back, front, rest @ ..] = shapes.as_slice() else {
            continue;
        };
        let Some(keys) = controls(*number).and_then(input_labels) else {
            continue;
        };
        let Some(label) = label(&keys, &glyphs).and_then(|label| gfx::shape(*front, BLACK, &label))
        else {
            continue;
        };
        // Fill style 0, as the title's own shapes have it: with the cap's
        // colour as style 1, the first screen stayed black in one run.
        bodies.push(gfx::shape(*back, WHITE, &[cap()]).ok_or(Refusal::Unreadable)?);
        bodies.push(label);
        for &shape in rest {
            bodies.push(gfx::shape(shape, BLACK, &[]).ok_or(Refusal::Unreadable)?);
        }
    }
    if bodies.is_empty() {
        return Err(Refusal::NothingDrawn);
    }
    movie.replace_shapes(&bodies).ok_or(Refusal::Unreadable)
}

/// Hand-built movies for the tests of this module and of [`hook`].
#[cfg(test)]
pub(crate) mod fixtures {
    use super::ICONS;

    pub(crate) const END: u16 = 0;
    pub(crate) const SHOW_FRAME: u16 = 1;
    pub(crate) const PLACE_OBJECT_2: u16 = 26;
    pub(crate) const DEFINE_SHAPE_3: u16 = 32;
    pub(crate) const DEFINE_SPRITE: u16 = 39;
    pub(crate) const PLACE_OBJECT_3: u16 = 70;
    pub(crate) const SYMBOL_CLASS: u16 = 76;

    /// The first sprite id the fixtures give.
    pub(crate) const FIRST_SPRITE: u16 = 60_000;

    pub(crate) fn tag(code: u16, body: &[u8]) -> Vec<u8> {
        let mut bytes = ((code << 6) | 0x3F).to_le_bytes().to_vec();
        bytes.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// A placement of `shape` at `depth`, with a matrix.
    pub(crate) fn place(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0b110];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// A placement of `shape` at `depth` as a mask over deeper ones.
    pub(crate) fn mask(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0x46];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// The body a hand-built movie gives the shape `id`.
    pub(crate) fn picture(id: u16) -> Vec<u8> {
        [id.to_le_bytes(), [0xAB, 0xCD]].concat()
    }

    /// A movie of `shapes`, then sprites of their own tags, then a class
    /// table naming characters.
    pub(crate) fn movie(
        shapes: &[u16],
        sprites: &[(u16, Vec<Vec<u8>>)],
        classes: &[(u16, String)],
    ) -> Vec<u8> {
        let mut bytes = b"GFX\x0b\0\0\0\0\0\0\x1e\x01\0".to_vec();
        for &shape in shapes {
            bytes.extend(tag(DEFINE_SHAPE_3, &picture(shape)));
        }
        for (id, own) in sprites {
            let mut body = [id.to_le_bytes(), [0, 0]].concat();
            body.extend(own.concat());
            body.extend(tag(END, &[]));
            bytes.extend(tag(DEFINE_SPRITE, &body));
        }
        let mut table = u16::try_from(classes.len()).unwrap().to_le_bytes().to_vec();
        for (id, name) in classes {
            table.extend(id.to_le_bytes());
            table.extend(name.bytes());
            table.push(0);
        }
        bytes.extend(tag(SYMBOL_CLASS, &table));
        bytes.extend(tag(END, &[]));
        let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        bytes[4..8].copy_from_slice(&len);
        bytes
    }

    /// Every known icon with three shapes of its own, placed back to
    /// front: 100 times its number, and the two after it.
    pub(crate) fn known_icons() -> Vec<(u32, Vec<u16>)> {
        ICONS
            .iter()
            .map(|&(number, _)| {
                let first = 100 * u16::try_from(number).unwrap();
                (number, vec![first, first + 1, first + 2])
            })
            .collect()
    }

    /// The parts of a movie, for a test to change before it is built.
    pub(crate) struct Parts {
        pub(crate) shapes: Vec<u16>,
        pub(crate) sprites: Vec<(u16, Vec<Vec<u8>>)>,
        pub(crate) classes: Vec<(u16, String)>,
    }

    impl Parts {
        pub(crate) fn movie(&self) -> Vec<u8> {
            movie(&self.shapes, &self.sprites, &self.classes)
        }
    }

    /// The parts of a movie of `icons`, each a sprite placing its shapes at
    /// depths 1, 2 and so on, with a class named for its number.
    pub(crate) fn parts(icons: &[(u32, Vec<u16>)]) -> Parts {
        let mut shapes: Vec<u16> = icons
            .iter()
            .flat_map(|(_, shapes)| shapes.clone())
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        let sprite = |index: usize| FIRST_SPRITE + u16::try_from(index).unwrap();
        let sprites = icons
            .iter()
            .enumerate()
            .map(|(index, (_, shapes))| {
                let placed = (1..).zip(shapes).map(|(depth, &shape)| place(depth, shape));
                (sprite(index), placed.collect())
            })
            .collect();
        let classes = icons
            .iter()
            .enumerate()
            .map(|(index, (number, _))| (sprite(index), format!("icon_{number}")))
            .collect();
        Parts {
            shapes,
            sprites,
            classes,
        }
    }

    pub(crate) fn icon_movie(icons: &[(u32, Vec<u16>)]) -> Vec<u8> {
        parts(icons).movie()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use larp_core::pad::{PadControl, VK_BACK, VK_RETURN, fallback_key};
    use larp_formats::gfx::{Contour, Edge, Point};

    use super::fixtures::{
        DEFINE_SHAPE_3, PLACE_OBJECT_3, SHOW_FRAME, icon_movie, known_icons, mask, parts, picture,
        place, tag,
    };
    use super::{Glyph, ICONS, Refusal, controls, icon_number, input_labels, key_caps, key_label, label};

    #[test]
    fn look_prompts_match_the_stock_controls() {
        use PadControl as C;
        let move_right_stick = [C::RightStickUp, C::RightStickLeft];
        assert_eq!(input_labels(&move_right_stick), Some(vec!["I", "J"]));
        assert_eq!(input_labels(&[C::RightStick]), Some(vec!["H"]));
    }

    /// A square half an em wide on the baseline, clockwise with y up.
    fn square(_: char) -> Option<Glyph> {
        Some(Glyph {
            contours: vec![Contour {
                start: [0.0, 0.0],
                edges: [[0.0, 0.5], [0.5, 0.5], [0.5, 0.0], [0.0, 0.0]]
                    .map(Edge::Line)
                    .to_vec(),
            }],
            advance_ems: 0.6,
        })
    }

    /// A square glyph for each character of `text`.
    fn squares(text: &str) -> HashMap<char, Glyph> {
        text.chars()
            .filter_map(|character| Some((character, square(character)?)))
            .collect()
    }

    /// `movie` with `tag` as its first tag, after its 13-byte header.
    fn with_first_tag(movie: &[u8], tag: &[u8]) -> Vec<u8> {
        let mut bytes = [&movie[..13], tag, &movie[13..]].concat();
        let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        bytes[4..8].copy_from_slice(&len);
        bytes
    }

    /// The tags of a fixture movie (all with long headers) after its
    /// 13-byte header: code and body.
    fn fixture_tags(movie: &[u8]) -> Vec<(u16, &[u8])> {
        let mut found = Vec::new();
        let mut at = 13;
        while at < movie.len() {
            let code = u16::from_le_bytes([movie[at], movie[at + 1]]) >> 6;
            let len = u32::from_le_bytes(movie[at + 2..at + 6].try_into().unwrap());
            let end = at + 6 + usize::try_from(len).unwrap();
            found.push((code, &movie[at + 6..end]));
            at = end;
        }
        found
    }

    /// The body of each shape tag of a fixture movie, by the shape's id.
    fn shape_bodies(movie: &[u8]) -> Vec<(u16, &[u8])> {
        fixture_tags(movie)
            .into_iter()
            .filter(|&(code, _)| code == DEFINE_SHAPE_3)
            .map(|(_, body)| (u16::from_le_bytes([body[0], body[1]]), body))
            .collect()
    }

    /// The fill a written shape has, after its id and 7 bytes of bounds.
    fn fill(body: &[u8]) -> &[u8] {
        &body[9..17]
    }

    const WHITE_FILL: [u8; 8] = [1, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0x10];
    const BLACK_FILL: [u8; 8] = [1, 0, 0, 0, 0, 0xFF, 0, 0x10];

    /// Checks that the shapes `redrawn` names were drawn anew and every
    /// other shape kept the fixtures' picture.
    fn redrawn_only(movie: &[u8], redrawn: impl Fn(u16) -> bool) {
        for (id, body) in shape_bodies(movie) {
            assert_eq!(body != picture(id), redrawn(id), "{id}");
        }
    }

    #[test]
    fn every_known_icon_becomes_a_white_cap_under_a_black_label() {
        let mut icons = known_icons();
        // An icon whose number is not a gamepad control keeps its picture.
        icons.push((3, vec![1, 2]));
        let original = icon_movie(&icons);

        let redrawn = key_caps(&original, &square).unwrap();

        let bodies = shape_bodies(&redrawn);
        assert_eq!(bodies.len(), 3 * ICONS.len() + 2);
        for (id, body) in bodies {
            let empty = [
                &id.to_le_bytes()[..],
                &[0x08, 0x00, 1, 0, 0, 0, 0, 0xFF, 0, 0x10, 0x00],
            ]
            .concat();
            match (id < 100, id % 100) {
                (true, _) => assert_eq!(body, picture(id), "{id}"),
                (false, 0) => assert_eq!(fill(body), WHITE_FILL, "{id}"),
                (false, 1) => assert_eq!(fill(body), BLACK_FILL, "{id}"),
                (false, _) => assert_eq!(body, empty, "{id}"),
            }
        }
        assert_eq!(
            redrawn[4..8],
            u32::try_from(redrawn.len()).unwrap().to_le_bytes()
        );
        // Sprites, classes and the end tag are as they were.
        let others = |movie| {
            fixture_tags(movie)
                .into_iter()
                .filter(|&(code, _)| code != DEFINE_SHAPE_3)
                .map(|(code, body)| (code, body.to_vec()))
                .collect::<Vec<_>>()
        };
        assert_eq!(others(&redrawn), others(&original));
    }

    #[test]
    fn a_movie_with_few_known_icons_is_not_the_icon_movie() {
        // 19 known numbers, the face buttons among them.
        let mut icons = known_icons();
        icons.retain(|&(number, _)| number >= 21);
        icons.truncate(19);
        icons.push((3, vec![1, 2]));

        assert_eq!(
            key_caps(&icon_movie(&icons), &square),
            Err(Refusal::NotIconMovie)
        );
        assert_eq!(key_caps(b"GFX", &square), Err(Refusal::NotIconMovie));
    }

    #[test]
    fn a_movie_with_few_icons_of_two_shapes_is_not_the_icon_movie() {
        // Every number is known, but each icon is a single shape.
        let icons: Vec<(u32, Vec<u16>)> = known_icons()
            .into_iter()
            .map(|(number, shapes)| (number, shapes[..1].to_vec()))
            .collect();

        assert_eq!(
            key_caps(&icon_movie(&icons), &square),
            Err(Refusal::NotIconMovie)
        );
    }

    #[test]
    fn a_movie_with_a_button_leaves_its_icons_alone() {
        // A button's records name characters too.
        let button = tag(34, &[1, 0, 0, 0, 0, 0]);
        let movie = with_first_tag(&icon_movie(&known_icons()), &button);

        assert_eq!(key_caps(&movie, &square), Err(Refusal::Unreadable));
    }

    #[test]
    fn a_movie_without_the_face_buttons_is_not_the_icon_movie() {
        let mut icons = known_icons();
        icons.retain(|&(number, _)| number != 33);

        assert_eq!(
            key_caps(&icon_movie(&icons), &square),
            Err(Refusal::NotIconMovie)
        );
    }

    #[test]
    fn a_movie_where_no_icon_can_be_drawn_is_left_alone() {
        assert_eq!(
            key_caps(&icon_movie(&known_icons()), &|_| None),
            Err(Refusal::NothingDrawn)
        );
    }

    #[test]
    fn many_classes_and_sprites_are_looked_up_once_each() {
        // Classes that each named every sprite would take minutes here.
        let mut parts = parts(&known_icons());
        for id in 1..=59_999u16 {
            parts.classes.push((id, "extra_4".to_owned()));
            parts.sprites.push((id, Vec::new()));
        }

        let movie = parts.movie();

        let started = Instant::now();
        let redrawn = key_caps(&movie, &square);

        assert!(redrawn.is_ok());
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn an_icon_that_shares_a_shape_with_any_sprite_keeps_its_picture() {
        let mut parts = parts(&known_icons());
        // A sprite with no class draws icon 4's back shape too.
        parts.sprites.push((100, vec![place(1, 400)]));

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        redrawn_only(&redrawn, |id| id / 100 != 4);
    }

    #[test]
    fn an_icon_placing_something_other_than_a_shape_keeps_its_picture() {
        let mut parts = parts(&known_icons());
        // Icon 4's label is no shape of the movie.
        parts.shapes.retain(|&shape| shape != 401);

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        redrawn_only(&redrawn, |id| id / 100 != 4);
    }

    #[test]
    fn an_icon_whose_shape_is_defined_twice_keeps_its_picture() {
        let mut parts = parts(&known_icons());
        parts.shapes.push(400);

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        redrawn_only(&redrawn, |id| id / 100 != 4);
    }

    #[test]
    fn an_icon_with_a_mask_keeps_its_picture() {
        let mut parts = parts(&known_icons());
        parts.sprites[0].1[2] = mask(3, 402);

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        redrawn_only(&redrawn, |id| id / 100 != 4);
    }

    #[test]
    fn the_back_shape_is_found_by_depth_not_by_tag_order_or_id() {
        let icons = known_icons();
        let mut parts = parts(&icons);
        // Every icon places its shapes in id order, at depths 3, 2 and 1.
        for ((_, own), (_, shapes)) in parts.sprites.iter_mut().zip(&icons) {
            *own = (1..=3)
                .rev()
                .zip(shapes)
                .map(|(depth, &shape)| place(depth, shape))
                .collect();
        }

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        for (id, body) in shape_bodies(&redrawn) {
            match id % 100 {
                2 => assert_eq!(fill(body), WHITE_FILL, "{id}"),
                1 => assert_eq!(fill(body), BLACK_FILL, "{id}"),
                _ => assert_eq!(body.len(), 13, "{id}"),
            }
        }
    }

    #[test]
    fn an_icon_that_changes_over_frames_keeps_its_picture() {
        let mut parts = parts(&known_icons());
        // Icon 4 places its last shape in a second frame.
        parts.sprites[0].1.insert(2, tag(SHOW_FRAME, &[]));

        let redrawn = key_caps(&parts.movie(), &square).unwrap();

        redrawn_only(&redrawn, |id| id / 100 != 4);
    }

    #[test]
    fn a_placement_that_cannot_be_read_leaves_the_movie_alone() {
        let mut parts = parts(&known_icons());
        parts
            .sprites
            .push((100, vec![tag(PLACE_OBJECT_3, &[0, 0, 1, 0])]));

        assert_eq!(key_caps(&parts.movie(), &square), Err(Refusal::Unreadable));
    }

    #[test]
    fn a_second_icon_with_a_number_keeps_its_picture() {
        let mut icons = known_icons();
        icons.push((30, vec![1, 2]));

        let redrawn = key_caps(&icon_movie(&icons), &square).unwrap();

        redrawn_only(&redrawn, |id| id >= 100);
    }

    #[test]
    fn an_icon_whose_key_has_no_glyph_keeps_its_picture() {
        let no_arrows = |character: char| {
            if ('\u{2190}'..='\u{2193}').contains(&character) {
                None
            } else {
                square(character)
            }
        };

        let redrawn = key_caps(&icon_movie(&known_icons()), &no_arrows).unwrap();

        // Icons 4 to 11 are the direction pad's, on the arrow keys.
        redrawn_only(&redrawn, |id| !(4..=11).contains(&(id / 100)));
    }

    #[test]
    fn the_enter_key_labels_the_a_button_and_backspace_the_b_button() {
        let only = |wanted: char| {
            move |character: char| {
                if character == wanted {
                    square(character)
                } else {
                    None
                }
            }
        };

        let enter = key_caps(&icon_movie(&known_icons()), &only('\u{21B5}')).unwrap();
        let backspace = key_caps(&icon_movie(&known_icons()), &only('\u{232B}')).unwrap();

        redrawn_only(&enter, |id| id / 100 == 30);
        redrawn_only(&backspace, |id| id / 100 == 31);
        assert_eq!(key_label(VK_RETURN), Some("\u{21B5}"));
        assert_eq!(key_label(VK_BACK), Some("\u{232B}"));
        assert_eq!(controls(30), Some(&[PadControl::A][..]));
        assert_eq!(controls(31), Some(&[PadControl::B][..]));
    }

    #[test]
    fn each_character_is_asked_for_once() {
        let asked = Cell::new(0);
        let counting = |character| {
            asked.set(asked.get() + 1);
            square(character)
        };

        key_caps(&icon_movie(&known_icons()), &counting).unwrap();

        // Arrows 4, letters 16, "Esc" and "Tab" 5 more, Enter and Backspace 2.
        assert_eq!(asked.get(), 27);
    }

    #[test]
    fn every_key_of_the_stand_in_pad_has_a_label() {
        for control in ICONS.iter().flat_map(|(_, controls)| controls.iter()) {
            assert!(key_label(fallback_key(*control)).is_some(), "{control:?}");
        }
        assert_eq!(key_label(0x1B), Some("Esc"));
        assert_eq!(key_label(b'Q'), Some("Q"));
        assert_eq!(key_label(0x70), Some("F1"));
        assert_eq!(key_label(0xFF), None);
    }

    /// btb_100's finding: left and right Shift, Ctrl and Alt had one cap
    /// ("Shift", "Ctrl", "Alt"), so a prompt on the right key read as the
    /// left one. Each right key has its own.
    #[test]
    fn left_and_right_modifiers_have_caps_of_their_own() {
        for (left, right) in [(0xA0, 0xA1), (0xA2, 0xA3), (0xA4, 0xA5)] {
            assert!(key_label(right).is_some(), "{right:#x}");
            assert_ne!(key_label(left), key_label(right), "{left:#x} and {right:#x}");
        }
        assert_eq!(key_label(0x10), Some("Shift"));
        assert_eq!(key_label(0xA0), Some("Shift"));
        assert_eq!(key_label(0xA1), Some("RShift"));
        assert_eq!(key_label(0xA3), Some("RCtrl"));
        assert_eq!(key_label(0xA5), Some("AltGr"));
        assert_eq!(super::native_label(0xA1), Some("RShift"));
    }

    #[test]
    fn virtual_x_bound_to_ctrl_does_not_change_native_delete() {
        use super::{native_icon_text, native_number, virtual_pad_icon_with};
        for ctrl in [0x11, 0xa2] {
            let bound = [(PadControl::X, vec![ctrl])];
            let (icon, key) = virtual_pad_icon_with(0x3007, Some(&bound), native_number).unwrap();
            assert_eq!(key, u32::from(ctrl));
            assert_eq!(native_icon_text(icon), "Ctrl");
            assert_eq!(native_icon_text(native_number(0x2e).unwrap()), "Del");
        }
    }

    #[test]
    fn bound_keys_name_each_control_by_its_first_key_with_a_label() {
        use super::labels_for;
        let bound = vec![
            (PadControl::A, vec![0x0E, 0x10, 0x0D]),
            (PadControl::RightTrigger, vec![0x01]),
            (PadControl::X, vec![0x20]),
            (PadControl::Y, vec![b'5']),
        ];
        // A names Enter, its preferred key, though Shift comes first.
        assert_eq!(labels_for(Some(&bound), &[PadControl::A], true), Some(vec!["\u{21B5}"]));
        let shift_only = vec![(PadControl::A, vec![0x10])];
        assert_eq!(labels_for(Some(&shift_only), &[PadControl::A], true), Some(vec!["Shift"]));
        // The left mouse button: its picture, or its name without pictures.
        assert_eq!(labels_for(Some(&bound), &[PadControl::RightTrigger], true), Some(vec!["\u{E100}"]));
        assert_eq!(labels_for(Some(&bound), &[PadControl::RightTrigger], false), Some(vec!["LMB"]));
        assert_eq!(labels_for(Some(&bound), &[PadControl::X, PadControl::Y], true), Some(vec!["Space", "5"]));
        // Not bound (the right stick is the mouse): the mouse moved, once for
        // all four directions; without pictures the gamepad picture stays.
        let look = [PadControl::RightStickUp, PadControl::RightStickLeft, PadControl::RightStickDown, PadControl::RightStickRight];
        assert_eq!(labels_for(Some(&bound), &look, true), Some(vec!["\u{E108}"]));
        assert_eq!(labels_for(Some(&bound), &[PadControl::RightStickUp], false), None);
        // The pad's left and right together are the wheel.
        let sides = vec![(PadControl::Left, vec![0x25]), (PadControl::Right, vec![0x27])];
        assert_eq!(labels_for(Some(&sides), &[PadControl::Left, PadControl::Right], true), Some(vec!["\u{E107}"]));
        assert_eq!(labels_for(Some(&sides), &[PadControl::Left, PadControl::Right], false), Some(vec!["\u{2190}", "\u{2192}"]));
        // Without bindings, the stand-in pad's keys.
        assert_eq!(labels_for(None, &[PadControl::A], true), Some(vec!["\u{21B5}"]));
        assert_eq!(labels_for(None, &[PadControl::RightStickUp], true), Some(vec!["I"]));
        // Every mouse label has a picture.
        for key in [0x01, 0x02, 0x04, 0x05, 0x06, super::WHEEL_UP_KEY, super::WHEEL_DOWN_KEY] {
            let shown = super::key_label_with(key, true).unwrap();
            assert!(shown.chars().all(|c| super::mouse::glyph(c).is_some()), "{key}");
        }
    }

    fn line(x: i32, y: i32) -> Edge {
        Edge::Line(Point { x, y })
    }

    #[test]
    fn one_character_is_centred_at_the_tallest_size() {
        // Half an em drawn 640 twips tall, around the middle of a 1280-twip
        // cell.
        assert_eq!(
            label(&["A"], &squares("A")),
            Some(vec![Contour {
                start: Point { x: 320, y: 960 },
                edges: vec![
                    line(320, 320),
                    line(960, 320),
                    line(960, 960),
                    line(320, 960)
                ],
            }])
        );
    }

    #[test]
    fn four_keys_are_set_in_two_rows_inside_the_margin() {
        let contours = label(&["A", "B", "C", "D"], &squares("ABCD")).unwrap();

        // 1.55 ems of height fill the 780 twips between the margins.
        let starts: Vec<Point> = contours.iter().map(|contour| contour.start).collect();
        assert_eq!(
            starts,
            [
                Point { x: 363, y: 502 },
                Point { x: 665, y: 502 },
                Point { x: 363, y: 1030 },
                Point { x: 665, y: 1030 },
            ]
        );
        assert_eq!(
            contours[0].edges,
            [
                line(363, 250),
                line(615, 250),
                line(615, 502),
                line(363, 502)
            ]
        );
    }

    #[test]
    fn two_keys_of_four_characters_stay_in_one_row() {
        let contours = label(&["Esc", "\u{21B5}"], &squares("Esc\u{21B5}")).unwrap();

        assert_eq!(contours.len(), 4);
        assert!(
            contours
                .iter()
                .all(|contour| contour.start.y == contours[0].start.y)
        );
    }

    #[test]
    fn a_label_with_a_character_without_a_glyph_is_not_drawn() {
        assert_eq!(label(&["A", "B"], &squares("A")), None);
        assert_eq!(label(&[], &squares("A")), None);
    }

    #[test]
    fn a_combined_icon_is_a_cross_of_four_keys_a_row_of_two_or_the_mouse_once() {
        use super::{MOVE_LABEL, combo_rows};
        assert_eq!(combo_rows(&["W", "A", "S", "D"]), (vec!["W".to_owned(), "A\u{2009}S\u{2009}D".to_owned()], false));
        assert_eq!(combo_rows(&["\u{2190}", "\u{2192}"]), (vec!["\u{2190}\u{2009}\u{2192}".to_owned()], false));
        assert_eq!(combo_rows(&[MOVE_LABEL, MOVE_LABEL]), (vec![MOVE_LABEL.to_owned()], true));
    }

    /// The round cap: a white disc, and in the black label the ring (outer
    /// circle, inner hole) around a mouse picture kept inside it.
    #[test]
    fn mouse_pictures_and_the_stick_keys_get_the_round_cap() {
        use super::{CELL_TWIPS, ROUND_LABEL_RADIUS_TWIPS, ROUND_RING_TWIPS, capped, circle, label_in, mouse, round_combo};
        let middle = CELL_TWIPS / 2;
        for (radius, clockwise) in [(610, true), (580, false)] {
            let c = circle(radius, clockwise);
            assert!(matches!(c.edges.last(), Some(Edge::Curve { to, .. }) if *to == c.start));
            for p in c.points() {
                let r = f64::from(p.x - middle).hypot(f64::from(p.y - middle));
                // End points on the circle, control points just outside it.
                assert!(r >= f64::from(radius) - 1.0 && r <= f64::from(radius) * 1.09, "{r}");
            }
        }
        let glyphs: HashMap<char, Glyph> = [(mouse::MOVE, mouse::glyph(mouse::MOVE).unwrap())].into();
        let text = mouse::MOVE.to_string();
        let label = label_in(&[text.as_str()], &glyphs, true).unwrap();
        for p in label.iter().flat_map(Contour::points) {
            let r = f64::from(p.x - middle).hypot(f64::from(p.y - middle));
            assert!(r <= ROUND_LABEL_RADIUS_TWIPS + 1.0, "{r}");
        }
        let icon = capped(0x20a, true, label.clone());
        assert_eq!(icon.cap.len(), 1);
        assert_eq!(icon.label.len(), label.len() + 2);
        assert_eq!(icon.label[0], circle(ROUND_RING_TWIPS[1], true));
        assert_eq!(icon.label[1], circle(ROUND_RING_TWIPS[0], false));
        // The mouse moved and WASD are round; the arrows and halves are not.
        assert!(round_combo(6, &[0x100A, 0x100B], true));
        assert!(round_combo(3, &[0x57, 0x41, 0x53, 0x44], false));
        assert!(!round_combo(0, &[0x26, 0x25, 0x28, 0x27], false));
        assert!(!round_combo(4, &[0x41, 0x44], false));
    }

    /// The farthest a contour's outline (its curves sampled) gets from the
    /// cell's middle.
    fn reach(contour: &Contour) -> f64 {
        let middle = f64::from(super::CELL_TWIPS) / 2.0;
        let distance = |x: f64, y: f64| (x - middle).hypot(y - middle);
        let mut from = contour.start;
        let mut far = distance(f64::from(from.x), f64::from(from.y));
        for edge in &contour.edges {
            let to = match *edge {
                Edge::Line(to) => to,
                Edge::Curve { control, to } => {
                    for step in 0..=16 {
                        let t = f64::from(step) / 16.0;
                        let along = |a: i32, c: i32, b: i32| {
                            (1.0 - t).powi(2) * f64::from(a) + 2.0 * t * (1.0 - t) * f64::from(c) + t * t * f64::from(b)
                        };
                        far = far.max(distance(along(from.x, control.x, to.x), along(from.y, control.y, to.y)));
                    }
                    to
                }
            };
            far = far.max(distance(f64::from(to.x), f64::from(to.y)));
            from = to;
        }
        far
    }

    #[test]
    fn the_round_variants_are_numbered_after_the_native_icons() {
        use super::{RING_ICONS, RING_SHIFT, drawn_bit, ring_icon, ring_number};
        assert_eq!(RING_ICONS, 0x400);
        // L (0x14c, the screenshot's RADIO), Backspace, the left button, the
        // arrows' combined icon, the last combined one.
        assert_eq!(ring_number(0x14C), Some(0x44C));
        assert_eq!(ring_number(0x108), Some(0x408));
        assert_eq!(ring_number(0x200), Some(0x500));
        assert_eq!(ring_number(0x300), Some(0x600));
        assert_eq!(ring_number(0x3FF), Some(0x6FF));
        // The title's pad icons and the variants themselves have none.
        for number in [0, 30, 59, 0xFF, 0x400, 0x44C, 0x6FF, 0x700] {
            assert_eq!(ring_number(number), None, "{number:#x}");
        }
        // Every variant has its bit among the drawn ones; nothing past them.
        assert!(drawn_bit(RING_ICONS + RING_SHIFT - 1).is_some());
        assert!(drawn_bit(RING_ICONS + RING_SHIFT).is_none());
        // No movie drawn in the tests: no variant to draw, the icon is kept.
        assert_eq!(ring_icon(0x14C), None);
    }

    #[test]
    fn a_round_variant_shows_what_its_icon_shows() {
        use super::native_icon_text;
        for number in [0x14C, 0x108, 0x145, 0x300] {
            assert_eq!(native_icon_text(number + 0x300), native_icon_text(number), "{number:#x}");
        }
    }

    /// The square cap reaches past the title's round buttons (radius 640,
    /// the size its ring is made for); the round variant of the same key stays
    /// inside: a disc of the round buttons' size, the title's black ring, and
    /// the letter at the size of the square cap's, centred.
    #[test]
    fn a_key_in_the_ring_gets_the_round_cap_with_its_letter_centred() {
        use super::{
            CELL_TWIPS, ROUND_DISC_TWIPS, ROUND_LABEL_RADIUS_TWIPS, ROUND_RING_TWIPS, cap, capped, circle, label_in,
            ring_variant,
        };
        let middle = CELL_TWIPS / 2;
        assert!(reach(&cap()) > f64::from(ROUND_RING_TWIPS[1]) + 100.0, "{}", reach(&cap()));

        let glyphs = squares("L");
        let square_label = label_in(&["L"], &glyphs, false).unwrap();
        let icon = ring_variant(0x14C, false, || label_in(&["L"], &glyphs, true)).unwrap();
        assert_eq!(icon.number, 0x44C);
        assert_eq!(icon.cap, vec![circle(ROUND_DISC_TWIPS, true)]);
        // Eight quadratic arcs bulge 0.3 % past the circle: well inside 640.
        assert!(reach(&icon.cap[0]) <= f64::from(ROUND_DISC_TWIPS) * 1.01, "{}", reach(&icon.cap[0]));
        assert_eq!(icon.label[0], circle(ROUND_RING_TWIPS[1], true));
        assert_eq!(icon.label[1], circle(ROUND_RING_TWIPS[0], false));
        let letter = &icon.label[2..];
        // One letter fits the round cap at the square cap's size: the same outline.
        assert_eq!(letter, square_label.as_slice());
        for p in letter.iter().flat_map(Contour::points) {
            let r = f64::from(p.x - middle).hypot(f64::from(p.y - middle));
            assert!(r <= ROUND_LABEL_RADIUS_TWIPS + 1.0, "{r}");
        }
        // Centred: its box's middle is the cell's.
        let xs: Vec<i32> = letter.iter().flat_map(Contour::points).map(|p| p.x).collect();
        let ys: Vec<i32> = letter.iter().flat_map(Contour::points).map(|p| p.y).collect();
        let (x0, x1) = (*xs.iter().min().unwrap(), *xs.iter().max().unwrap());
        let (y0, y1) = (*ys.iter().min().unwrap(), *ys.iter().max().unwrap());
        assert!(((x0 + x1) / 2 - middle).abs() <= 1 && ((y0 + y1) / 2 - middle).abs() <= 1);
        // Same as the round icons made before (the mouse's).
        assert_eq!(icon.label.len(), capped(0x44C, true, letter.to_vec()).label.len());
    }

    /// A wide key (Space, Shift, Backspace's sign) or four keys in two rows:
    /// the label is held to the room's width (780 twips), so its box already
    /// fits the round cap and keeps the square cap's size; it stays clear of
    /// the ring.
    #[test]
    fn a_wide_key_in_the_ring_keeps_its_size_and_stays_inside() {
        use super::{CELL_TWIPS, ROUND_LABEL_RADIUS_TWIPS, ROUND_RING_TWIPS, label_in, ring_variant};
        let middle = CELL_TWIPS / 2;
        for keys in [&["Space"][..], &["Shift"], &["A", "B", "C", "D"]] {
            let text: String = keys.concat();
            let glyphs = squares(&text);
            let square = label_in(keys, &glyphs, false).unwrap();
            let icon = ring_variant(0x120, false, || label_in(keys, &glyphs, true)).unwrap();
            assert_eq!(icon.number, 0x420);
            let row = &icon.label[2..];
            assert_eq!(row, square.as_slice(), "{text}");
            for p in row.iter().flat_map(Contour::points) {
                let r = f64::from(p.x - middle).hypot(f64::from(p.y - middle));
                assert!(r <= ROUND_LABEL_RADIUS_TWIPS + 1.0, "{text} {r}");
                assert!(r < f64::from(ROUND_RING_TWIPS[0]), "{text} {r}");
            }
        }
    }

    #[test]
    fn round_icons_and_other_numbers_get_no_variant() {
        use super::ring_variant;
        let glyphs = squares("L");
        let label = || super::label_in(&["L"], &glyphs, true);
        // A mouse picture or a round combined icon is round already.
        assert!(ring_variant(0x200, true, label).is_none());
        assert!(ring_variant(0x303, true, label).is_none());
        // A pad icon (the title's) or a variant.
        assert!(ring_variant(30, false, label).is_none());
        assert!(ring_variant(0x44C, false, label).is_none());
        // A label that cannot be placed.
        assert!(ring_variant(0x14C, false, || None).is_none());
    }

    /// Each active pack keeps its exact per-key dimensions, including any
    /// declared 16-unit trailing gap. The procedural fallback still uses 80/120.
    #[test]
    fn wide_keys_take_the_wide_cells_of_the_keycap_set() {
        use super::{
            CELL_TWIPS, WIDE_CELL_120_TWIPS, WIDE_CELL_80_TWIPS, cap_in, capped, capped_in, key_cell_twips,
            label_in_cell, rdr2_pack, wide_icon_width,
        };
        let check = |keys: &[u32], twips: i32, slot: Option<f32>| {
            for &key in keys {
                assert_eq!(key_cell_twips(key), twips, "{key:#x}");
                assert_eq!(wide_icon_width(0x100 + key), slot, "{key:#x}");
            }
        };
        if rdr2_pack::enabled() {
            check(&[
                0x08, 0x10, 0xA0, 0xA1, 0x11, 0xA2, 0xA3, 0x12, 0xA4, 0xA5, 0x14,
                0x24, 0x13, 0x2C, 0x91, 0x20, 0x21, 0x22, 0x5D,
            ], 92 * 20, Some(108.0));
            check(&[0x0D, 0x09], CELL_TWIPS, None);
        } else {
            check(&[0x20, 0x0D, 0x08], WIDE_CELL_120_TWIPS, Some(136.0));
            check(&[
                0x09, 0x10, 0xA0, 0xA1, 0x11, 0xA2, 0xA3, 0x12, 0xA4, 0xA5, 0x14,
                0x24, 0x13, 0x2C, 0x91,
            ], WIDE_CELL_80_TWIPS, Some(96.0));
            check(&[0x21, 0x22, 0x5D], CELL_TWIPS, None);
        }
        check(&[u32::from(b'A'), 0x1B, 0x70], CELL_TWIPS, None);
        // Not a key icon: a pad icon, a combined icon, a round variant.
        for number in [30, 0x300, 0x44C] {
            assert_eq!(wide_icon_width(number), None, "{number:#x}");
        }

        let bounds = |contour: &Contour| {
            let points: Vec<Point> = contour.points().collect();
            let low = |axis: usize| points.iter().map(|point| if axis == 0 { point.x } else { point.y }).min().unwrap();
            let high = |axis: usize| points.iter().map(|point| if axis == 0 { point.x } else { point.y }).max().unwrap();
            (low(0), high(0), low(1), high(1))
        };
        // 4 px (80 twips) from the cell's edges, 56 px (1120 twips) tall.
        assert_eq!(bounds(&cap_in(WIDE_CELL_120_TWIPS)), (80, 2320, 80, 1200));
        assert_eq!(bounds(&cap_in(WIDE_CELL_80_TWIPS)), (80, 1520, 80, 1200));
        // The stock 64 px cap is as it was: 2.5 px from the edges.
        assert_eq!(bounds(&cap_in(CELL_TWIPS)), (50, 1230, 50, 1230));

        // A wide icon's art carries the gap after the cap on its right: the
        // cap stays 4 px from the cell's left edge, the art's bounds reach
        // the cell plus the gap.
        let glyphs = squares("Space");
        let label = label_in_cell(&["Space"], &glyphs, false, WIDE_CELL_120_TWIPS).unwrap();
        let wide = capped_in(0x120, false, WIDE_CELL_120_TWIPS, label);
        assert_eq!(wide.bounds, Some([0, 0, WIDE_CELL_120_TWIPS + 320, CELL_TWIPS]));
        assert_eq!(bounds(&wide.cap[0]), (80, 2320, 80, 1200));
        let glyphs = squares("Tab");
        let label = label_in_cell(&["Tab"], &glyphs, false, WIDE_CELL_80_TWIPS).unwrap();
        let wide = capped_in(0x109, false, WIDE_CELL_80_TWIPS, label);
        assert_eq!(wide.bounds, Some([0, 0, WIDE_CELL_80_TWIPS + 320, CELL_TWIPS]));
        assert_eq!(bounds(&wide.cap[0]), (80, 1520, 80, 1200));
        // A stock key's art is the cell itself: no gap to add.
        assert_eq!(capped(0x14D, false, Vec::new()).bounds, None);

        // The label is centred in the wide cell, not the 64 px one.
        for (text, cell) in [("Space", WIDE_CELL_120_TWIPS), ("Tab", WIDE_CELL_80_TWIPS)] {
            let glyphs = squares(text);
            let label = label_in_cell(&[text], &glyphs, false, cell).unwrap();
            let points: Vec<Point> = label.iter().flat_map(Contour::points).collect();
            let (x0, x1) = (
                points.iter().map(|point| point.x).min().unwrap(),
                points.iter().map(|point| point.x).max().unwrap(),
            );
            let middle = (x0 + x1) / 2;
            assert!((middle - cell / 2).abs() <= 1, "{text}: {x0}..{x1} in {cell}");
            // Inside the cap's horizontal room (the label margin each side).
            assert!(x0 >= 250 && x1 <= cell - 250, "{text}: {x0}..{x1} in {cell}");
        }
    }

    #[test]
    fn a_class_name_gives_the_number_after_its_last_underscore() {
        assert_eq!(icon_number(b"icon_12"), Some(12));
        assert_eq!(icon_number(b"a_b_7"), Some(7));
        assert_eq!(icon_number(b"7"), None);
        assert_eq!(icon_number(b"icon_"), None);
        assert_eq!(icon_number(b"icon_1a"), None);
        assert_eq!(icon_number(b""), None);
        assert_eq!(icon_number(b"icon_99999999999"), None);
    }

    /// WASD as one key cap for a whole-stick token: `0x307`, after the
    /// defaults, the four keys in the keys' square (`W` over `A S D`), its
    /// round variant for the ring; the stick's round `0x303` and the halves
    /// keep their numbers.
    #[test]
    fn wasd_as_one_key_cap_is_a_square_cluster_after_the_defaults() {
        use super::{COMBO_ICONS, combo_rows, default_combos, native_icon_text, ring_number, round_combo, square_four};
        let all = default_combos();
        let wasd = vec![0x57, 0x41, 0x53, 0x44];
        assert_eq!(all.len(), 8);
        assert_eq!((all[3].keys.clone(), all[3].cluster), (wasd.clone(), false));
        assert_eq!((all[4].keys.clone(), all[5].keys.clone()), (vec![0x41, 0x44], vec![0x57, 0x53]));
        assert_eq!((all[7].keys.clone(), all[7].cluster), (wasd, true));
        // The cluster is square; the stick's own WASD is round; the arrows are square already.
        assert!(square_four(7, &all[7]));
        assert!(!square_four(3, &all[3]));
        assert!(square_four(0, &all[0]));
        assert!(!square_four(4, &all[4]));
        assert!(round_combo(3, &all[3].keys, false));
        // The same rows as the stick: W over A S D.
        assert_eq!(combo_rows(&["W", "A", "S", "D"]).0, vec!["W".to_owned(), "A\u{2009}S\u{2009}D".to_owned()]);
        assert_eq!(native_icon_text(COMBO_ICONS + 7), native_icon_text(COMBO_ICONS + 3));
        assert_eq!(ring_number(COMBO_ICONS + 7), Some(0x607));
    }

    /// The key table's sets: a remapped stick (four keyboard keys) gets its
    /// round icon and its cluster; the arrows, the mouse, two keys and the
    /// defaults' WASD get no second one.
    #[test]
    fn four_keyboard_keys_of_the_key_table_also_get_a_cluster() {
        use super::{Combo, combos_with, default_combos};
        let ijkl = vec![0x49, 0x4A, 0x4B, 0x4C];
        let all = combos_with(vec![
            ijkl.clone(),
            vec![0x26, 0x25, 0x28, 0x27],
            vec![0x57, 0x41, 0x53, 0x44],
            vec![0x1008, 0x41, 0x1009, 0x44],
            vec![0x60, 0x62],
            vec![0x41],
        ]);
        let defaults = default_combos();
        assert_eq!(&all[..defaults.len()], defaults.as_slice());
        let added: Vec<Combo> = all[defaults.len()..].to_vec();
        assert_eq!(
            added,
            vec![
                Combo { keys: ijkl.clone(), cluster: false },
                Combo { keys: ijkl, cluster: true },
                Combo { keys: vec![0x1008, 0x41, 0x1009, 0x44], cluster: false },
                Combo { keys: vec![0x60, 0x62], cluster: false },
            ]
        );
    }

    /// The clusters are only for [`super::native_key_cluster`]: the walk's
    /// combined icon of WASD stays the round stick icon, the cluster is asked
    /// by its exact keys, and an icon the movie does not have is not given.
    #[test]
    fn the_cluster_is_asked_by_its_exact_keys_only() {
        use super::{COMBO_ICONS, NATIVE_DRAWN, drawn_bit, native_combo, native_key_cluster};
        use std::sync::atomic::Ordering;
        let wasd = [0x57, 0x41, 0x53, 0x44];
        assert_eq!(native_key_cluster(&[0x49, 0x4A, 0x4B, 0x4C]), None);
        for number in [COMBO_ICONS + 3, COMBO_ICONS + 7] {
            let (word, bit) = drawn_bit(number).unwrap();
            NATIVE_DRAWN[word].fetch_or(bit, Ordering::Relaxed);
        }
        assert_eq!(native_combo(&wasd).map(|(number, _)| number), Some(COMBO_ICONS + 3));
        assert_eq!(native_key_cluster(&wasd), Some(COMBO_ICONS + 7));
        // Another order (S W A D) or a half is not the cluster.
        assert_eq!(native_key_cluster(&[0x53, 0x57, 0x41, 0x44]), None);
        assert_eq!(native_key_cluster(&[0x57, 0x53]), None);
    }
}
