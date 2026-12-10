//! The weapon wheel's pointer (`LARP_WHEEL_CURSOR`, off by default; needs the
//! menu pointer on), build 1.0.2.1, RVAs from the preferred base
//! `0x140000000`. Study: `RE\ui\roda-armas-cursor.md`.
//!
//! The title's wheel (`hud_quick_select/controls/subscreen_weapons`) is a
//! `rage__fwuiRadialPanel` (`RPAN_WeaponOval`, vtable `0x6310820`) with eight
//! focusable children `PRE_Item_0..7`, each with a `RadialPanelChildParams`
//! (`[child + 0xf8]`, vtable `0x6316b60`; `SelectionStartAngle` `+0x18`,
//! `SelectionEndAngle` `+0x1c`, degrees), under a `uiScreenNavigationBehavior`
//! with `NAV_FLAGS_RAYCAST`. The pad picks an item through the UI input
//! context `HUD_QUICK_SELECT_MENU` (`HudQuickSelectMenu` = `0x632DF0AF`):
//! `INPUT_HUD_QUICK_SELECT_RIGHT_AXIS_X/Y` -> `rage__fwuiInputMessageAnalogInput`
//! (vtable `0x6318b90`, type `[0x6969c78]` = `0xBABE4D6D`, `{x, y}` at
//! `+0x10/+0x14`) -> the navigation's step `0x232fe90` -> `0x232ffa0` (only with
//! `[nav + 0x1a8] != 0`) -> `0x2330df0` -> the panel's slot 98 `0x2a42ca0`
//! (`atan2(y, x)` in [0, 2pi), length; `0x2a42e00`: dead zone 0.6, the
//! children's explicit sectors) -> the focus `0x230b6e0`, then `0x57ceda0`
//! (`FocusLinearIndex`, bindings: `WeaponWheelRoot._focusedIndex`) and the
//! feedback `0x23c2c40` (the `NAV_WHEEL` sound of `INVENTORY_WEAPON_MENU`).
//! Releasing Tab equips the focused item.
//!
//! What this module does while the wheel is open (its context on, its radial
//! navigation live and visible): the mouse is let go
//! (`crate::menucursor::free_reason`), the layer's arrow shows, and the mouse
//! buttons are the pointer's (not sent to the title's mapper: no attack or
//! aim under the wheel, `crate::input_state::buttons_for_title`); the mouse
//! wheel still goes to the mapper (`NEXT/PREV_ITEM`). In the UI's per-frame
//! update (owner thread, after the queue drain, `super::frame_update`):
//! - hover: the cursor entering an item's rect focuses that item; the cursor
//!   on no item lights nothing: the item chosen (the one focused when the
//!   wheel opened, or the last one clicked) gets the focus first if another
//!   had it (the script learns the focus from its "focused" events only),
//!   then the title's `0x230b6e0` takes the focus off with no new item: Tab
//!   released equips the chosen one;
//! - left click on an item: focuses it (if it was not): on a weapon that is
//!   the choice Tab released equips; the hover keeps following the cursor
//!   (`LARP_WHEEL_CURSOR_PIN=1`: the click pins its item until the next click
//!   or the wheel closes); if the item's "use" prompt comes on
//!   (the items page's USAR, Space: the subscreen's `usePrompt` hotkey,
//!   `Enabled` = `WeaponWheelRoot._usePromptEnabled`), the click uses the
//!   item: that hotkey gets `uiInputMessageWheelQuickDown` by its own handler;
//! - the modify mode (Space held on a weapon: `navigable.Enabled` =
//!   `!_isInModifyMode`, no other navigation in the prefab): no hover, the
//!   mouse stays let go; right click = exit (the focused item's
//!   `exitModifyPrompt` selectable gets `uiInputMessageWheelExitModifyMode`, as F);
//! - right click otherwise: nothing (withheld from the title);
//! - the wheel counts as open while its context is on (`0x632DF0AF`), with or
//!   without a panel found;
//! - the pad in use (`crate::nativekbm::pad_in_use`): no hover.
//!
//! The focus moves by the stick's own path (`LARP_WHEEL_CURSOR=1`):
//! `0x232fe90(nav, AnalogInput{unit vector from the panel's centre to the
//! item's centre})` -> `0x2330df0` -> `0x230b6e0`, which takes the focus off
//! the item that had it (`0x230b540`, "lost the focus") and puts it on the new
//! one (`0x230b790`), then `0x57ceda0` and the `NAV_WHEEL` sound. The vector's
//! y sign is taken from the open wheel itself (the items' centres against
//! their sectors; measured 10/12: y as on screen fits 8 of 8); with no sign
//! that fits all items nothing is sent. The menus' `0x232ed00` is not used
//! here: it empties the nav's focus state (`0x57cecb0`) before its
//! `0x230b6e0`, so the item that had the focus is never told it lost it (all
//! eight items stayed lit, 10/12 test). After each move the items whose
//! focus state is 1 are counted (`lit_items`, must be 1).
//!
//! Lines: `wheel pointer: ...`.

use super::*;

/// `rage__fwuiRadialPanel`'s vtable; slot 98 its analog pick.
pub(super) const RADIAL_PANEL_VTABLE: usize = 0x0631_0820;
const RADIAL_PICK_SLOT: usize = 98;
const RADIAL_PICK: usize = 0x02a4_2ca0;
const RADIAL_PICK_CODE: [u8; 12] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00];
/// `rage__RadialPanelChildParams` (0x28 bytes): its vtable, where a child
/// keeps it, the sector's start and end (degrees).
const CHILD_PARAMS_VTABLE: usize = 0x0631_6b60;
const CHILD_PARAMS_BYTES: u64 = 0x28;
const CHILD_PARAMS: u64 = 0xf8;
const CHILD_START: u64 = 0x18;
const CHILD_END: u64 = 0x1c;
/// `rage__fwuiInputMessageAnalogInput`: vtable (slot 0 IsA, slot 1 type), type id.
const ANALOG_INPUT_VTABLE: usize = 0x0631_8b90;
const ANALOG_INPUT_SLOTS: [usize; 2] = [0x02a4_f3b0, 0x02a4_f3f0];
const ANALOG_INPUT_TYPE_ID: usize = 0x0696_9c78;
const ANALOG_INPUT_TYPE: u32 = 0xbabe_4d6d;
/// `0x232ffa0`: `cmp dword [rcx + 0x1a8], 0; jne 0x2330df0` (the step's analog branch).
const RAYCAST_GATE: usize = 0x0232_ffa0;
const RAYCAST_GATE_CODE: [u8; 9] = [0x83, 0xb9, 0xa8, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x85];
/// The title's focus change of a navigation's focus state (`nav + 0x78`):
/// `0x230b6e0(state, owner, new, i, j)` tells the item that had the focus it
/// lost it (`0x230b540`, its focus behaviour off) and, with `new` null, puts
/// it on nothing (the state emptied, `+0xd8`/`+0xdc` = `i`/`j`). The owner is
/// `0x1601b90([nav + 0x30])`, as `0x2330df0` passes it.
const FOCUS_SET: usize = 0x0230_b6e0;
const FOCUS_SET_CODE: [u8; 14] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xcf, 0x49];
const NAV_OWNER: usize = 0x0160_1b90;
const NAV_OWNER_CODE: [u8; 12] = [0x48, 0x83, 0xec, 0x28, 0xe8, 0xd7, 0xc0, 0xd0, 0x03, 0x48, 0x89, 0xc1];
const NAV_FOCUS_STATE: u64 = 0x78;

/// `HudQuickSelectMenu`, the weapon wheel's input context.
pub(super) const WHEEL_CONTEXT: u32 = 0x632d_f0af;
const _: () = assert!(crate::namehash::joaat("HudQuickSelectMenu") == WHEEL_CONTEXT);
/// The wheel counts as open this long after the last frame that saw it.
const OPEN_GRACE_US: u64 = 150_000;
/// A pointer move smaller than this (share of the client area) is no move.
const MOVE_EPS: f32 = 0.0015;
const HOVER_LINES: u32 = 80;
const CLICK_LINES: u32 = 60;
const OPEN_LINES: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Off,
    /// The stick's path (`0x232fe90` + `AnalogInput`): the only way. The
    /// old `focus` word (`0x232ed00` + `0x57ceda0`) is read as this one:
    /// `0x232ed00` empties the nav's focus state (`0x57cecb0`) before its
    /// `0x230b6e0`, so the item that had the focus never gets "lost the
    /// focus" (`0x230b540`) and stays lit (10/12 test: all 8 lit).
    Analog,
}

static WAY: LazyLock<Way> = LazyLock::new(|| {
    match larp_core::switch::word("LARP_WHEEL_CURSOR", &["1", "on", "focus", "analog", "0", "off"]) {
        Some("1" | "on" | "focus" | "analog") => Way::Analog,
        _ => Way::Off,
    }
});
/// The click pins its item (the hover stops moving the focus): off by default
/// (10/12: the hover always follows the cursor, as on the RDR2; `LARP_WHEEL_CURSOR_PIN=1` pins).
static PIN: LazyLock<bool> = LazyLock::new(|| larp_core::switch::tri("LARP_WHEEL_CURSOR_PIN").unwrap_or(false));

/// The checks of install passed.
static OK: AtomicBool = AtomicBool::new(false);
/// The last frame (us) the wheel was seen open.
static OPEN_US: AtomicU64 = AtomicU64::new(0);
/// Buttons held since the wheel had them: still not the title's.
static HELD: AtomicBool = AtomicBool::new(false);
/// Clicks from the window's thread: count and where (share of the client area).
static LEFT_CLICKS: AtomicU32 = AtomicU32::new(0);
static RIGHT_CLICKS: AtomicU32 = AtomicU32::new(0);
static CLICK_X: AtomicU32 = AtomicU32::new(0);
static CLICK_Y: AtomicU32 = AtomicU32::new(0);

/// What the looks keep between frames (the UI's thread).
struct Look {
    open: bool,
    nav: u64,
    /// The y sign that fits the open wheel's sectors (+1 as on screen, -1 flipped, 0 none).
    sign: f32,
    last_pos: [f32; 2],
    last_hit: u64,
    pinned: u64,
    focused_index: i32,
    hovers: u32,
    clicks: u32,
    opens: u32,
    lines: u32,
    missing_logged: bool,
    modify: bool,
    /// A left click's item and when: its "use" prompt (`usePrompt`) is
    /// looked for until [`USE_WAIT_US`] (the script turns it on from the focus).
    use_pending: Option<(u64, u64, u64)>,
    /// The item that had the focus at the last frame out of the modify mode
    /// (the modify mode's exit when the nav reads none; checked before use).
    last_focused: u64,
    /// The item chosen: the one that had the focus when the wheel opened (the
    /// weapon in hand), then the last one clicked: where the focus goes back
    /// when the cursor is on no item (compared with this frame's items only,
    /// never read through).
    open_focus: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look {
    open: false,
    nav: 0,
    sign: 0.0,
    last_pos: [f32::NAN; 2],
    last_hit: 0,
    pinned: 0,
    focused_index: -1,
    hovers: 0,
    clicks: 0,
    opens: 0,
    lines: 0,
    missing_logged: false,
    modify: false,
    use_pending: None,
    last_focused: 0,
    open_focus: 0,
});

fn enabled() -> bool {
    *WAY != Way::Off && *MODE == Mode::On && OK.load(Ordering::Relaxed) && BASE.load(Ordering::Relaxed) != 0
}

/// The wheel is open and its pointer on: the mouse is let go for it
/// (`crate::menucursor::free_reason`) and its clicks are the pointer's.
pub(crate) fn wheel_cursor_on() -> bool {
    if !enabled() {
        return false;
    }
    let last = OPEN_US.load(Ordering::Relaxed);
    last != 0 && now_us().saturating_sub(last) < OPEN_GRACE_US
}

/// The mouse buttons are the wheel pointer's now (not the title's mapper's):
/// while the wheel is open, and after it closes until every button held
/// then is let go (a button held over the close would fire).
pub(crate) fn wheel_owns_buttons() -> bool {
    if wheel_cursor_on() {
        if crate::input_state::buttons_down() != 0 {
            HELD.store(true, Ordering::Relaxed);
        }
        return true;
    }
    if HELD.load(Ordering::Relaxed) {
        if crate::input_state::buttons_down() == 0 {
            HELD.store(false, Ordering::Relaxed);
            return false;
        }
        return true;
    }
    false
}

/// `INPUT_HUD_QUICK_SELECT_QUICK_USE_RDOWN` (Space, the "use" prompt's
/// action): what a left click on an item does too (the `usePrompt`'s message).
const QUICK_USE_RDOWN: u32 = crate::namehash::joaat("INPUT_HUD_QUICK_SELECT_QUICK_USE_RDOWN");
const _: () = assert!(QUICK_USE_RDOWN == 0xca85_6cec);
/// `MOUSE_LEFT`, the source the click is.
const MOUSE_LEFT: u32 = 0x1000;

/// The action's prompt is drawn with the click's icon too (`[Space] [left
/// click]`, `crate::prompticons`): the "use" action (`QUICK_USE_RDOWN`) with the wheel
/// pointer on and the weapon wheel's context on (not the radio wheel's
/// `0x2FA3A5A7`, where the same action is). Asked by the prompt's icon walk,
/// which can come in the frame the wheel opens: the context, not the panel.
pub(crate) fn click_also_acts(action_hash: u32) -> bool {
    click_also_acts_with(action_hash, *WAY != Way::Off, &crate::contextprobe::contexts_now(250_000))
}

/// [`click_also_acts`] with the switch and the contexts on given.
pub(super) fn click_also_acts_with(action_hash: u32, on: bool, contexts: &[u32]) -> bool {
    on && action_hash == QUICK_USE_RDOWN && contexts.contains(&WHEEL_CONTEXT)
}

/// The prompt's two icons for `action_hash` when its walked keys hold the
/// action's key: `[key, MOUSE_LEFT]` (`crate::prompticons` draws the key's,
/// then appends the click's).
pub(crate) fn click_alternative_for(action_hash: u32, walked: &[u32]) -> Option<[u32; 2]> {
    if !click_also_acts(action_hash) {
        return None;
    }
    walked.iter().copied().find(|&k| k < MOUSE_LEFT).map(|k| [k, MOUSE_LEFT])
}

/// A button went down over the open wheel (the window's thread).
pub(super) fn note_click(left: bool, pos: [f32; 2]) {
    CLICK_X.store(pos[0].to_bits(), Ordering::Relaxed);
    CLICK_Y.store(pos[1].to_bits(), Ordering::Relaxed);
    if left {
        LEFT_CLICKS.fetch_add(1, Ordering::Relaxed);
    } else {
        RIGHT_CLICKS.fetch_add(1, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Geometry (no title memory).
// ---------------------------------------------------------------------------

/// `atan2(dy, dx)` in degrees, in [0, 360): the title's angle (`0x2a42ca0`).
pub(super) fn angle_deg(dx: f32, dy: f32) -> f32 {
    let a = dy.atan2(dx).to_degrees();
    if a < 0.0 { a + 360.0 } else { a }
}

/// `a` (degrees, [0, 360)) inside the sector `start..end`; a sector whose end
/// is below its start wraps through 0 (item 2: 337.5..22.5).
pub(super) fn in_sector(a: f32, start: f32, end: f32) -> bool {
    if start <= end { a >= start && a < end } else { a >= start || a < end }
}

/// The first rect that holds `p`.
pub(super) fn item_at(rects: &[[f32; 4]], p: [f32; 2]) -> Option<usize> {
    rects.iter().position(|r| contains(r, p))
}

/// The unit vector from `from` to `to` (none for a zero length).
pub(super) fn unit_towards(from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = (dx * dx + dy * dy).sqrt();
    (len.is_finite() && len > 1e-6).then(|| [dx / len, dy / len])
}

/// How many items' centres fall in their own sector with y as on screen
/// (`sign = 1`) and with y flipped (`sign = -1`), seen from `centre`.
pub(super) fn sector_fit(centre: [f32; 2], items: &[([f32; 2], f32, f32)]) -> (usize, usize) {
    let mut fit = (0, 0);
    for &(c, start, end) in items {
        let (dx, dy) = (c[0] - centre[0], c[1] - centre[1]);
        if in_sector(angle_deg(dx, dy), start, end) {
            fit.0 += 1;
        }
        if in_sector(angle_deg(dx, -dy), start, end) {
            fit.1 += 1;
        }
    }
    fit
}

/// The y sign the analog way sends: the one every item fits (0: none, or both).
pub(super) fn sign_from_fit(fit: (usize, usize), count: usize) -> f32 {
    match (count > 0 && fit.0 == count, count > 0 && fit.1 == count) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------
// The title (the UI's owner thread only).
// ---------------------------------------------------------------------------

/// `rage__fwuiInputMessageAnalogInput` as its factory `0x5cde6a0` lays it
/// out (0x18 bytes; the tail is zeroed room).
#[repr(C, align(16))]
#[allow(dead_code)] // the fields are read by the title's code, not ours
struct AnalogInput {
    vtable: u64,
    zero: u32,
    flag: u8,
    pad: [u8; 3],
    x: f32,
    y: f32,
    tail: [u8; 0x28],
}

/// The wheel's context is on (the mapper's tops, the title's list, or a
/// request lately), or the HUD shows `hud_quick_select` (`crate::mousehook`).
fn context_on() -> bool {
    if crate::contextprobe::active_contexts().is_some_and(|l| l.contains(&WHEEL_CONTEXT)) {
        return true;
    }
    if crate::contextprobe::contexts_now(250_000).contains(&WHEEL_CONTEXT) {
        return true;
    }
    crate::mousehook::active() && crate::mousehook::is_radial_wheel_active()
}

/// A child's sector (degrees), from its `RadialPanelChildParams`.
///
/// # Safety
/// Checked reads only.
unsafe fn sector_of(base: usize, item: u64) -> Option<(f32, f32)> {
    // SAFETY: `item` is a validated widget of this look; every read is the checked `rd`.
    unsafe {
        let p = rd::<u64>(item + CHILD_PARAMS);
        if !ptr_ok(p) || !is_behaviour(base, p, CHILD_PARAMS_VTABLE, CHILD_PARAMS_BYTES) {
            return None;
        }
        let (s, e) = (rd::<f32>(p + CHILD_START), rd::<f32>(p + CHILD_END));
        (s.is_finite() && e.is_finite()).then_some((s, e))
    }
}

/// The open wheel's radial navigation: a live nav whose widget is a visible
/// radial panel, active or not (in the modify mode the prefab turns it off:
/// `navigable.Enabled` = `!WeaponWheelRoot._isInModifyMode`); the active one
/// with the focus first.
///
/// # Safety
/// The UI's owner thread; checked reads only.
unsafe fn radial_navs(base: usize) -> Vec<u64> {
    // SAFETY: the navs our thunks noted; every read is the checked `rd`.
    unsafe {
        let mut out: Vec<((u8, u8), u64)> = Vec::new();
        for cell in &LIVE {
            let nav = cell.load(Ordering::Acquire);
            if nav == 0 || !is_nav(base, nav) {
                continue;
            }
            let Some(w) = nav_widget(nav) else {
                continue;
            };
            if rd::<u64>(w) != (base + RADIAL_PANEL_VTABLE) as u64 || !widget_visible(w) {
                continue;
            }
            out.push(((u8::from(rd::<u8>(nav + NAV_ACTIVE) == 1), rd::<u8>(nav + NAV_HAS_FOCUS)), nav));
        }
        out.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
        out.into_iter().map(|(_, n)| n).collect()
    }
}

struct Wheel {
    nav: u64,
    panel: u64,
    panel_rect: [f32; 4],
    canvas: [f32; 4],
    items: Vec<Item>,
    sectors: Vec<Option<(f32, f32)>>,
    focused: u64,
    ready: u32,
    /// The title's radial navigation is off (the modify mode: Space held).
    modify: bool,
}

/// # Safety
/// The UI's owner thread, the calls' bytes matched at install.
unsafe fn read_wheel(base: usize, nav: u64) -> Option<Wheel> {
    // SAFETY: `nav` was validated this look; the title's rect, children, focusable and focused
    // functions, whose bytes matched at install, on the UI's owner thread.
    unsafe {
        let panel = nav_widget(nav)?;
        let panel_rect = widget_rect(base, panel);
        let canvas = widget_rect(base, top_widget(panel));
        if !rect_ok(&panel_rect) || !rect_ok(&canvas) {
            return None;
        }
        let mut items = Vec::new();
        scan(base, nav, 0, &mut items);
        items.retain(|i| rect_ok(&i.rect));
        let sectors = items.iter().map(|i| sector_of(base, i.widget)).collect();
        Some(Wheel {
            nav,
            panel,
            panel_rect,
            canvas,
            items,
            sectors,
            focused: focused_widget(base, nav),
            ready: rd::<u32>(nav + NAV_READY),
            modify: rd::<u8>(nav + NAV_ACTIVE) != 1 || rd::<u32>(nav + NAV_READY) == 0,
        })
    }
}

/// The index of the item named `PRE_Item_k` (its widget's name hash), if it is one.
///
/// # Safety
/// Checked reads only.
unsafe fn item_name_index(w: u64) -> Option<usize> {
    // SAFETY: the checked `rd` of a validated widget.
    let name = unsafe { rd::<u32>(w + WIDGET_NAME) };
    (0..8).find(|&k| {
        let n = format!("PRE_Item_{k}");
        crate::namehash::joaat(&n) == name || crate::namehash::joaat_as_written(&n) == name
    })
}

/// The message the "use" prompt (`usePrompt`, Space =
/// `INPUT_HUD_QUICK_SELECT_QUICK_USE_RDOWN`) waits for, and the modify
/// mode's exit (`exitModifyPrompt`, F = `INPUT_HUD_QUICK_SELECT_EXIT_MODIFY_MODE`):
/// type ids = joaat of the class names as written (`[0x684b4f0]`, `[0x684b6f0]`).
const QUICK_DOWN_TYPE: u32 = crate::namehash::joaat_as_written("uiInputMessageWheelQuickDown");
const EXIT_MODIFY_TYPE: u32 = crate::namehash::joaat_as_written("uiInputMessageWheelExitModifyMode");
const _: () = assert!(QUICK_DOWN_TYPE == 0x0248_eedf && EXIT_MODIFY_TYPE == 0x242b_1ebd);
/// How long a left click waits for the clicked item's "use" prompt to come on.
const USE_WAIT_US: u64 = 600_000;
/// A click that moved the focus looks at the prompt only after this: the
/// script sets `_usePromptEnabled` from the focus a few frames later (the
/// prompt seen sooner can still be the item that had the focus).
const USE_SETTLE_US: u64 = 150_000;

/// What a pending click does this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UseStep {
    /// The item's "use" prompt is on: use it.
    Use,
    /// Not yet (the focus or the prompt not settled).
    Wait,
    /// No prompt came on in time: a weapon (focused, Tab released equips).
    GiveUp,
}

/// The pending click's step: `focused_is_item` (the title's focus is on the
/// clicked item now), `prompt_on` (its `usePrompt` is on), `waited` since the
/// click, `settle` (0 if the item already had the focus, else [`USE_SETTLE_US`]).
pub(super) fn use_step(focused_is_item: bool, prompt_on: bool, waited: u64, settle: u64) -> UseStep {
    if focused_is_item && prompt_on && waited >= settle {
        UseStep::Use
    } else if waited > USE_WAIT_US {
        UseStep::GiveUp
    } else {
        UseStep::Wait
    }
}

/// The `uiScreenHotkeyBehavior` on `w` or one of its parents that waits for
/// the message `wants` (`+0x98`): the subscreen's `usePrompt` for the "use"
/// message. 0: none.
///
/// # Safety
/// The UI's owner thread; checked reads only.
unsafe fn hotkey_above(base: usize, w: u64, wants: u32) -> u64 {
    // SAFETY: `w` was read this frame; every read is the checked `rd`.
    unsafe {
        let Some(s) = SECTIONS.get() else {
            return 0;
        };
        let mut at = w;
        for _ in 0..24 {
            if !is_widget(at) {
                break;
            }
            if let Some(list) = behaviour_list(s, at)
                && let Some(&h) = list
                    .iter()
                    .find(|&&b| is_behaviour(base, b, HOTKEY_VTABLE, HOTKEY_BYTES) && rd::<u32>(b + HOTKEY_WANTS) == wants)
            {
                return h;
            }
            at = rd::<u64>(at + WIDGET_PARENT);
        }
        0
    }
}

/// The item's `uiScreenSelectableBehavior` that waits for `wants` (`+0x98`). 0: none.
///
/// # Safety
/// The UI's owner thread, a widget read this frame.
unsafe fn selectable_for(base: usize, item: u64, wants: u32) -> u64 {
    // SAFETY: the item's behaviours by the title's own lookup (bytes matched at install).
    unsafe { behaviours_of(base, item, SEL_TYPE_ID).into_iter().find(|&b| rd::<u32>(b + 0x98) == wants).unwrap_or(0) }
}

/// Takes the title's focus off every item of the wheel (the cursor on no
/// item): `0x230b6e0(nav + 0x78, owner, null, -1, -1)`, the title's own
/// change with no new item: the focused one gets "lost the focus"
/// (`0x230b540`), its highlight goes off; its focus script event is not sent
/// (`uiFocusedScriptEventBehavior` sends one on a loss only with
/// `DispatchUnfocusEvent` (`+0x4a`, `0x1f6bd30`), off in the wheel's prefab),
/// so the wheel's script keeps the item it heard last.
///
/// # Safety
/// The UI's owner thread; `w` read this frame; the calls' bytes matched at install.
unsafe fn clear_focus(base: usize, look: &mut Look, w: &Wheel) {
    // SAFETY: a nav validated this frame and its holder (checked read); the title's functions,
    // whose bytes matched at install, on the UI's owner thread.
    unsafe {
        if !is_nav(base, w.nav) {
            return;
        }
        let holder = rd::<u64>(w.nav + NAV_HOLDER);
        if !ptr_ok(holder) {
            return;
        }
        type OwnerFn = unsafe extern "C" fn(u64) -> u64;
        type SetFn = unsafe extern "C" fn(u64, u64, u64, i32, i32);
        let owner = std::mem::transmute::<usize, OwnerFn>(base + NAV_OWNER)(holder);
        std::mem::transmute::<usize, SetFn>(base + FOCUS_SET)(w.nav + NAV_FOCUS_STATE, owner, 0, -1, -1);
        let now = focused_widget(base, w.nav);
        let lit = lit_items(base, w);
        if look.lines < CLICK_LINES + HOVER_LINES || lit != 0 {
            look.lines += 1;
            tracing::info!(
                focused_now = format_args!("{now:#x}"),
                lit_items = lit,
                lit_ok = lit == 0,
                frame = larp_gpu::frame::current(),
                "wheel pointer: cursor on no item: the title's focus taken off (0x230b6e0 with no item; lit_items must be 0; the script keeps the item chosen)"
            );
        }
    }
}

/// Times a focus left other than one item lit (`lit_items` != 1).
static LIT_WRONG: AtomicU32 = AtomicU32::new(0);

/// How many of the wheel's items have the focus state 1 (their focus
/// behaviour's byte, `super::focus_state`): one after any focus move.
///
/// # Safety
/// The UI's owner thread; `w` read this frame.
unsafe fn lit_items(base: usize, w: &Wheel) -> usize {
    // SAFETY: the items of this frame's read; checked reads (`focus_state`).
    unsafe { w.items.iter().filter(|i| focus_state(base, i.widget).1 == 1).count() }
}

/// Puts the title's focus on `item` (see the module's text). `true`: the
/// item is the nav's focused one after the call.
///
/// # Safety
/// The UI's owner thread, the calls' bytes matched at install.
unsafe fn focus_item(base: usize, look: &mut Look, w: &Wheel, k: usize, cause: &str) -> bool {
    // SAFETY: `w` was read this look (validated nav and widgets); the title's functions whose
    // bytes matched at install, on the UI's owner thread.
    unsafe {
        let item = w.items[k];
        if w.ready == 0 {
            if look.lines < CLICK_LINES {
                look.lines += 1;
                tracing::info!(cause, index = k, "wheel pointer: the wheel's navigation is off ([nav + 0x1a8] = 0: modify mode); nothing focused");
            }
            return false;
        }
        // The y sign is measured on the open wheel (its items' centres
        // against their sectors); none that fits all: nothing is sent.
        if look.sign == 0.0 {
            if look.lines < CLICK_LINES {
                look.lines += 1;
                tracing::warn!(cause, index = k, "wheel pointer: no y sign fits the wheel's sectors (see the open line): nothing sent");
            }
            return false;
        }
        let Some([dx, dy]) = unit_towards(centre(&w.panel_rect), centre(&item.rect)) else {
            return false;
        };
        let message = AnalogInput {
            vtable: (base + ANALOG_INPUT_VTABLE) as u64,
            zero: 0,
            flag: 0,
            pad: [0; 3],
            x: dx,
            y: dy * look.sign,
            tail: [0; 0x28],
        };
        type StepFn = unsafe extern "C" fn(u64, *const AnalogInput) -> u32;
        // SAFETY: a validated nav (this frame); the message lives across the call. The title's
        // own step: 0x2330df0 -> 0x230b6e0 takes the focus off the item that had it
        // (0x230b540) and puts it on the new one (0x230b790), then 0x57ceda0 and the sound.
        let result = std::mem::transmute::<usize, StepFn>(base + NAV_STEP)(w.nav, &message);
        let now = focused_widget(base, w.nav);
        let ok = now == item.widget;
        let now_index = w.items.iter().position(|i| i.widget == now).map_or(-1, |i| i as i32);
        let lit = lit_items(base, w);
        if lit != 1 {
            LIT_WRONG.fetch_add(1, Ordering::Relaxed);
        }
        if look.lines < CLICK_LINES + HOVER_LINES || lit != 1 {
            look.lines += 1;
            tracing::info!(
                cause,
                way = "0x232fe90 + AnalogInput (the stick's path)",
                result,
                ok,
                index = k,
                name_index = item_name_index(item.widget).map_or(-1, |i| i as i32),
                focused_now = now_index,
                lit_items = lit,
                lit_ok = lit == 1,
                x = dx,
                y = dy * look.sign,
                sector = ?w.sectors[k],
                frame = larp_gpu::frame::current(),
                "wheel pointer: item focused with the title's functions (lit_items must be 1)"
            );
        }
        if ok {
            look.focused_index = k as i32;
        }
        ok
    }
}

/// The wheel's look, once per UI frame (`super::frame_update`, `IN_TICK` set).
///
/// # Safety
/// The UI's owner thread, after its queue drain; the calls' bytes matched at install.
pub(super) unsafe fn frame(base: usize) {
    // SAFETY: every address is a nav our thunks noted, validated before use, or read out of it
    // through the checked `rd`; the title's functions whose bytes matched at install, on the UI's
    // owner thread.
    unsafe {
        if !enabled() {
            return;
        }
        let Ok(mut look) = LOOK.try_lock() else {
            return;
        };
        let look = &mut *look;
        let context = context_on();
        // The wheel's context on: the mouse stays let go and the arrow shows,
        // whatever the panel does (the modify mode turns its navigation off).
        if context {
            OPEN_US.store(now_us().max(1), Ordering::Relaxed);
        }
        let navs = if context { radial_navs(base) } else { Vec::new() };
        let wheel = navs.first().and_then(|&n| read_wheel(base, n)).filter(|w| w.modify || !w.items.is_empty());
        let Some(w) = wheel else {
            if context {
                // Open, nothing to act on yet (the panel not built, another page).
                if !look.missing_logged {
                    look.missing_logged = true;
                    tracing::info!(
                        candidates = navs.len(),
                        "wheel pointer: the wheel's context (0x632DF0AF) is on but no live, visible radial panel navigation (vtable 0x6310820): the mouse stays let go, nothing focused"
                    );
                }
                LEFT_CLICKS.store(0, Ordering::Relaxed);
                RIGHT_CLICKS.store(0, Ordering::Relaxed);
                look.last_hit = 0;
                return;
            }
            // Closed: a button let go since then is the title's again.
            if crate::input_state::buttons_down() == 0 {
                HELD.store(false, Ordering::Relaxed);
            }
            if look.open {
                look.open = false;
                tracing::info!(
                    focused_index = look.focused_index,
                    hovers = look.hovers,
                    clicks = look.clicks,
                    lit_wrong = LIT_WRONG.swap(0, Ordering::Relaxed),
                    frame = larp_gpu::frame::current(),
                    "wheel pointer: wheel closed (Tab released equips the item focused last)"
                );
            }
            // Nothing of the closed wheel is kept (its nav and items may be freed):
            // each frame reads them again from the live navs.
            look.nav = 0;
            look.last_hit = 0;
            look.pinned = 0;
            look.last_pos = [f32::NAN; 2];
            look.modify = false;
            look.use_pending = None;
            look.last_focused = 0;
            look.open_focus = 0;
            LEFT_CLICKS.store(0, Ordering::Relaxed);
            RIGHT_CLICKS.store(0, Ordering::Relaxed);
            return;
        };
        look.missing_logged = false;
        // The modify mode (Space held on a weapon): the title's radial
        // navigation is off, so there is nothing to hover (the stick moves
        // nothing either); its choices are the focused item's selectables
        // (flashlight, suppressor, ammo: their keys). A right click is its
        // exit, as F: the item's `exitModifyPrompt` gets its message.
        if w.modify {
            if !look.modify {
                look.modify = true;
                look.use_pending = None;
                tracing::info!(
                    nav = format_args!("{:#x}", w.nav),
                    ready = w.ready,
                    items = w.items.len(),
                    frame = larp_gpu::frame::current(),
                    "wheel pointer: modify mode (the wheel's radial navigation is off: navigable.Enabled = !_isInModifyMode): mouse let go, no hover; right click = exit (exitModifyPrompt, as F)"
                );
            }
            LEFT_CLICKS.store(0, Ordering::Relaxed);
            look.last_hit = 0;
            look.last_pos = [f32::NAN; 2];
            if RIGHT_CLICKS.swap(0, Ordering::Relaxed) != 0 && !crate::modules::gameinput::mouse::mouse_captured() {
                let item = if w.focused != 0 {
                    w.focused
                } else if is_widget(look.last_focused) {
                    look.last_focused
                } else {
                    0
                };
                let sel = if item != 0 { selectable_for(base, item, EXIT_MODIFY_TYPE) } else { 0 };
                let result = if sel != 0 { hand_message(base, sel, EXIT_MODIFY_TYPE, 0) } else { None };
                tracing::info!(
                    item = format_args!("{item:#x}"),
                    nav_focused = format_args!("{:#x}", w.focused),
                    selectable = format_args!("{sel:#x}"),
                    result = ?result,
                    "wheel pointer: right click in the modify mode: the item's exitModifyPrompt gets uiInputMessageWheelExitModifyMode (its own handler, as F)"
                );
            }
            return;
        }
        if w.focused != 0 {
            look.last_focused = w.focused;
        }
        if look.modify {
            look.modify = false;
            tracing::info!(frame = larp_gpu::frame::current(), "wheel pointer: modify mode left: hover on again");
        }
        if !look.open || look.nav != w.nav {
            look.open = true;
            look.nav = w.nav;
            look.open_focus = w.focused;
            look.missing_logged = false;
            look.last_hit = 0;
            look.pinned = 0;
            look.last_pos = [f32::NAN; 2];
            look.hovers = 0;
            look.clicks = 0;
            let geometry: Vec<([f32; 2], f32, f32)> = w
                .items
                .iter()
                .zip(&w.sectors)
                .filter_map(|(i, s)| s.map(|(a, b)| (centre(&i.rect), a, b)))
                .collect();
            let fit = sector_fit(centre(&w.panel_rect), &geometry);
            look.sign = if geometry.len() == w.items.len() { sign_from_fit(fit, geometry.len()) } else { 0.0 };
            look.opens += 1;
            if look.opens <= OPEN_LINES {
                tracing::info!(
                    nav = format_args!("{:#x}", w.nav),
                    panel = format_args!("{:#x}", w.panel),
                    panel_rect = ?w.panel_rect,
                    canvas = ?w.canvas,
                    items = w.items.len(),
                    ready = w.ready,
                    candidates = navs.len(),
                    focused = w.items.iter().position(|i| i.widget == w.focused).map_or(-1, |i| i as i32),
                    fit_y_as_on_screen = fit.0,
                    fit_y_flipped = fit.1,
                    analog_sign = look.sign,
                    lit_items = lit_items(base, &w),
                    way = ?*WAY,
                    pin = *PIN,
                    frame = larp_gpu::frame::current(),
                    "wheel pointer: wheel open (mouse let go, buttons are the pointer's)"
                );
                for (k, (i, s)) in w.items.iter().zip(&w.sectors).enumerate() {
                    let c = centre(&i.rect);
                    let pc = centre(&w.panel_rect);
                    tracing::info!(
                        index = k,
                        name_index = item_name_index(i.widget).map_or(-1, |n| n as i32),
                        rect = ?i.rect,
                        sector = ?s,
                        centre_angle_y_as_on_screen = angle_deg(c[0] - pc[0], c[1] - pc[1]),
                        "wheel pointer: item"
                    );
                }
            }
        }
        if let Some(k) = w.items.iter().position(|i| i.widget == w.focused) {
            look.focused_index = k as i32;
        }
        let rects: Vec<[f32; 4]> = w.items.iter().map(|i| i.rect).collect();
        // Still captured (the first frames, before the window's thread let it
        // go): no cursor yet; the next free look starts from where it shows.
        if crate::modules::gameinput::mouse::mouse_captured() {
            LEFT_CLICKS.store(0, Ordering::Relaxed);
            RIGHT_CLICKS.store(0, Ordering::Relaxed);
            look.last_pos = [f32::NAN; 2];
            return;
        }
        // Clicks (left: focus and pin; right: nothing).
        let rights = RIGHT_CLICKS.swap(0, Ordering::Relaxed);
        if rights != 0 && look.lines < CLICK_LINES {
            look.lines += 1;
            tracing::info!(clicks = rights, "wheel pointer: right click over the wheel: nothing (not sent to the game)");
        }
        let lefts = LEFT_CLICKS.swap(0, Ordering::Relaxed);
        if lefts != 0 {
            look.clicks += lefts;
            let pos = [f32::from_bits(CLICK_X.load(Ordering::Relaxed)), f32::from_bits(CLICK_Y.load(Ordering::Relaxed))];
            let hit = ui_point(&w.canvas, pos).and_then(|p| item_at(&rects, p));
            match hit {
                Some(k) => {
                    let already = w.items[k].widget == w.focused;
                    let ok = already || focus_item(base, look, &w, k, "click");
                    if ok && *PIN {
                        look.pinned = w.items[k].widget;
                    }
                    if ok {
                        // The click chooses: on no item afterwards the focus comes back here.
                        look.open_focus = w.items[k].widget;
                        let settle = if already { 0 } else { USE_SETTLE_US };
                        look.use_pending = Some((w.items[k].widget, now_us(), settle));
                    }
                    look.last_hit = w.items[k].widget;
                    if look.lines < CLICK_LINES + HOVER_LINES {
                        look.lines += 1;
                        tracing::info!(
                            index = k,
                            already_focused = already,
                            ok,
                            pinned = ok && *PIN,
                            x = pos[0],
                            y = pos[1],
                            "wheel pointer: left click confirms the item (a weapon: Tab released equips it; an item: its use prompt is looked for)"
                        );
                    }
                }
                None => {
                    if look.lines < CLICK_LINES {
                        look.lines += 1;
                        tracing::info!(x = pos[0], y = pos[1], "wheel pointer: left click on no item: nothing");
                    }
                }
            }
        }
        // A clicked item whose "use" prompt is on (the items page: USAR, as
        // Space): the subscreen's `usePrompt` hotkey gets its message by its
        // own handler (`0x2331730`), as `crate::menupointer`'s map does with
        // its drillIn. Off within [`USE_WAIT_US`] (a weapon: Space is the
        // modify mode there): the click only pinned it, Tab released equips.
        if let Some((item, since, settle)) = look.use_pending {
            let waited = now_us().saturating_sub(since);
            let hotkey = if w.focused == item { hotkey_above(base, w.panel, QUICK_DOWN_TYPE) } else { 0 };
            let on = hotkey != 0 && rd::<u8>(hotkey + HOTKEY_ON) == 1;
            let step = use_step(w.focused == item, on, waited, settle);
            if step == UseStep::Use {
                look.use_pending = None;
                let result = hand_message(base, hotkey, QUICK_DOWN_TYPE, 0);
                if look.lines < CLICK_LINES + HOVER_LINES {
                    look.lines += 1;
                    tracing::info!(
                        index = w.items.iter().position(|i| i.widget == item).map_or(-1, |i| i as i32),
                        hotkey = format_args!("{hotkey:#x}"),
                        result = ?result,
                        waited_ms = waited / 1000,
                        "wheel pointer: left click uses the item: its usePrompt (USAR, Space) is on and gets uiInputMessageWheelQuickDown by its own handler"
                    );
                }
            } else if step == UseStep::GiveUp {
                look.use_pending = None;
                if look.lines < CLICK_LINES {
                    look.lines += 1;
                    tracing::info!(
                        hotkey = format_args!("{hotkey:#x}"),
                        focused_is_item = w.focused == item,
                        "wheel pointer: the clicked item has no use prompt on (a weapon): focused, Tab released equips it"
                    );
                }
            }
        }
        // Hover: the cursor entering an item focuses it.
        let pos = [f32::from_bits(POS_X.load(Ordering::Relaxed)), f32::from_bits(POS_Y.load(Ordering::Relaxed))];
        let moved = !look.last_pos[0].is_finite()
            || (pos[0] - look.last_pos[0]).abs() > MOVE_EPS
            || (pos[1] - look.last_pos[1]).abs() > MOVE_EPS;
        if !moved {
            return;
        }
        let first = !look.last_pos[0].is_finite();
        look.last_pos = pos;
        let Some(p) = ui_point(&w.canvas, pos) else {
            return;
        };
        let hit = item_at(&rects, p).map(|k| (k, w.items[k].widget));
        let entered = hit.map(|(_, wd)| wd).unwrap_or(0);
        if entered == look.last_hit {
            return;
        }
        look.last_hit = entered;
        // The first look of an opening only notes where the cursor is.
        if first || crate::nativekbm::pad_in_use() {
            return;
        }
        let index_of = |widget: u64| w.items.iter().position(|i| i.widget == widget);
        let open = if look.open_focus != 0 { index_of(look.open_focus) } else { None };
        let focused = index_of(w.focused);
        match hover_target(hit.map(|(k, _)| k), open, focused, look.pinned != 0) {
            Some(HoverMove::Enter(k)) => {
                look.hovers += 1;
                focus_item(base, look, &w, k, "hover");
            }
            Some(HoverMove::Leave(back_to)) => {
                if look.lines < CLICK_LINES + HOVER_LINES {
                    look.lines += 1;
                    tracing::info!(
                        chosen = open.map_or(-1, |i| i as i32),
                        focused_was = focused.map_or(-1, |i| i as i32),
                        refocus_first = back_to.is_some(),
                        "wheel pointer: cursor on no item: the script hears the item chosen (the wheel's opening's or the last clicked), then the focus is taken off: no highlight, Tab released keeps the chosen"
                    );
                }
                // The script hears the chosen item (its focus event), then nothing is lit.
                if let Some(k) = back_to {
                    focus_item(base, look, &w, k, "no item: the chosen first");
                }
                clear_focus(base, look, &w);
            }
            None => {}
        }
    }
}

/// What the hover does when the cursor moves to `entered` (an item, or none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HoverMove {
    /// The cursor came onto this item: it gets the focus.
    Enter(usize),
    /// The cursor is on no item: no highlight and no choice. The wheel's
    /// script learns the focus only from the items' "focused" script events
    /// (`0x1f6bd30`: event `0x984750e7` on the focus message `0xb7f411f5`; on
    /// its loss `0x7362bbad` only with `DispatchUnfocusEvent`, off in the
    /// prefab), so the chosen item (the opening's, or the last clicked) gets
    /// the focus first when another one had it (`Some(item)`), then the focus
    /// is taken off ([`clear_focus`]): Tab released equips the chosen one.
    Leave(Option<usize>),
}

/// The hover's move: `entered` the item under the cursor (none: on no item),
/// `chosen` the item chosen (the opening's or the last clicked), `focused`
/// the one focused now (none: nothing lit), `pinned` a click pinned its item
/// (`LARP_WHEEL_CURSOR_PIN=1`). Without a known chosen item the focus is
/// left as it is (the script would keep the last one hovered).
pub(super) fn hover_target(entered: Option<usize>, chosen: Option<usize>, focused: Option<usize>, pinned: bool) -> Option<HoverMove> {
    if pinned {
        return None;
    }
    match entered {
        Some(k) => (Some(k) != focused).then_some(HoverMove::Enter(k)),
        None => {
            let chosen = chosen?;
            focused.map(|f| HoverMove::Leave((f != chosen).then_some(chosen)))
        }
    }
}

/// Checks build 1.0.2.1's bytes of what the wheel's look calls.
///
/// # Safety
/// The mapped image; called from `super::install` (no title thread yet).
pub(super) unsafe fn install(base: usize) {
    // SAFETY: reads of the mapped image's code and `.rdata`/`.data` (the caller's promise).
    unsafe {
        if *WAY == Way::Off {
            return;
        }
        let ok = bytes_match(base, RADIAL_PICK, &RADIAL_PICK_CODE)
            && bytes_match(base, FOCUS_SET, &FOCUS_SET_CODE)
            && bytes_match(base, NAV_OWNER, &NAV_OWNER_CODE)
            && bytes_match(base, RADIAL_PANEL_VTABLE + RADIAL_PICK_SLOT * 8, &((base + RADIAL_PICK) as u64).to_le_bytes())
            && bytes_match(base, RAYCAST_GATE, &RAYCAST_GATE_CODE)
            && bytes_match(base, ANALOG_INPUT_TYPE_ID, &ANALOG_INPUT_TYPE.to_le_bytes())
            && ANALOG_INPUT_SLOTS.iter().enumerate().all(|(i, &f)| {
                bytes_match(base, ANALOG_INPUT_VTABLE + i * 8, &((base + f) as u64).to_le_bytes())
            });
        OK.store(ok, Ordering::Relaxed);
        tracing::info!(
            ok,
            way = ?*WAY,
            pin = *PIN,
            "wheel pointer (LARP_WHEEL_CURSOR): while the weapon wheel (0x632DF0AF) is open the mouse is let go, hover focuses an item, a left click confirms it, the buttons are not the game's; ok=false: not build 1.0.2.1's code, nothing done"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wheel's sectors as the prefab gives them (`000394`, `PRE_Item_0..7`).
    const SECTORS: [(f32, f32); 8] = [
        (247.5, 292.5),
        (292.5, 337.5),
        (337.5, 22.5),
        (22.5, 67.5),
        (67.5, 112.5),
        (112.5, 157.5),
        (157.5, 202.5),
        (202.5, 247.5),
    ];

    #[test]
    fn angles_are_the_titles() {
        assert!((angle_deg(1.0, 0.0) - 0.0).abs() < 1e-4);
        assert!((angle_deg(0.0, 1.0) - 90.0).abs() < 1e-4);
        assert!((angle_deg(-1.0, 0.0) - 180.0).abs() < 1e-4);
        assert!((angle_deg(0.0, -1.0) - 270.0).abs() < 1e-4);
    }

    #[test]
    fn sectors_wrap_through_zero() {
        assert!(in_sector(350.0, 337.5, 22.5));
        assert!(in_sector(10.0, 337.5, 22.5));
        assert!(!in_sector(30.0, 337.5, 22.5));
        assert!(in_sector(270.0, 247.5, 292.5));
        assert!(!in_sector(292.5, 247.5, 292.5));
        // Every angle is in exactly one of the eight sectors.
        for a in 0..360 {
            let n = SECTORS.iter().filter(|&&(s, e)| in_sector(a as f32 + 0.25, s, e)).count();
            assert_eq!(n, 1, "{a}");
        }
    }

    /// HYPOTHESIS (to be measured: the open wheel's `fit_y_*` line): item 0
    /// is the top one, so with screen coordinates (y down) every item's
    /// centre is in its own sector as is, and none flipped.
    #[test]
    fn a_ring_drawn_y_down_fits_as_on_screen() {
        let centre = [960.0, 540.0];
        let items: Vec<([f32; 2], f32, f32)> = SECTORS
            .iter()
            .map(|&(s, e)| {
                let mid = if s > e { ((s + e + 360.0) / 2.0) % 360.0 } else { (s + e) / 2.0 };
                let r = mid.to_radians();
                ([centre[0] + 400.0 * r.cos(), centre[1] + 400.0 * r.sin()], s, e)
            })
            .collect();
        // Item 0 is above the centre (smaller y on screen).
        assert!(items[0].0[1] < centre[1]);
        let fit = sector_fit(centre, &items);
        assert_eq!(fit, (8, 2));
        assert_eq!(sign_from_fit(fit, 8), 1.0);
        // The same ring drawn y up fits only flipped.
        let up: Vec<_> = items.iter().map(|&(c, s, e)| ([c[0], 2.0 * centre[1] - c[1]], s, e)).collect();
        let fit = sector_fit(centre, &up);
        assert_eq!(fit.1, 8);
        assert_eq!(sign_from_fit(fit, 8), -1.0);
        assert_eq!(sign_from_fit((3, 4), 8), 0.0);
        assert_eq!(sign_from_fit((0, 0), 0), 0.0);
    }

    /// The prompt shows `Space / (left click)` only for the "use" action, with
    /// the pointer on, in the weapon wheel: not outside it, not in the radio
    /// wheel (`0x2FA3A5A7`, the same action), not for another action.
    #[test]
    fn only_the_weapon_wheels_use_prompt_shows_the_click() {
        const ON_FOOT: u32 = 0xf5a6_38b9;
        const RADIO: u32 = 0x2fa3_a5a7;
        assert!(click_also_acts_with(QUICK_USE_RDOWN, true, &[ON_FOOT, WHEEL_CONTEXT]));
        assert!(!click_also_acts_with(QUICK_USE_RDOWN, true, &[ON_FOOT]), "outside the wheel");
        assert!(!click_also_acts_with(QUICK_USE_RDOWN, true, &[ON_FOOT, RADIO]), "the radio wheel");
        assert!(!click_also_acts_with(QUICK_USE_RDOWN, false, &[ON_FOOT, WHEEL_CONTEXT]), "the pointer off");
        let other = crate::namehash::joaat("INPUT_HUD_QUICK_SELECT_CHANGE_AMMO");
        assert!(!click_also_acts_with(other, true, &[WHEEL_CONTEXT]), "another action");
    }

    /// On no item there is no choice: the focus goes back to the item of the
    /// wheel's opening (Tab released changes nothing); onto an item it moves;
    /// nothing twice, nothing while pinned or without the opening's item.
    #[test]
    fn on_no_item_the_focus_goes_back_to_the_openings() {
        assert_eq!(hover_target(Some(3), Some(0), Some(0), false), Some(HoverMove::Enter(3)));
        assert_eq!(hover_target(Some(3), Some(0), None, false), Some(HoverMove::Enter(3)), "from nothing lit");
        assert_eq!(hover_target(Some(3), Some(0), Some(3), false), None, "already focused");
        // On no item: the chosen first (the script hears it), then nothing lit.
        assert_eq!(hover_target(None, Some(0), Some(3), false), Some(HoverMove::Leave(Some(0))));
        assert_eq!(hover_target(None, Some(0), Some(0), false), Some(HoverMove::Leave(None)), "the chosen had it: only off");
        assert_eq!(hover_target(None, Some(0), None, false), None, "nothing lit already");
        assert_eq!(hover_target(None, None, Some(3), false), None, "the chosen item unknown: left as it is");
        assert_eq!(hover_target(None, Some(0), Some(3), true), None, "pinned");
        assert_eq!(hover_target(Some(5), Some(0), Some(3), true), None, "pinned");
    }

    #[test]
    fn a_click_uses_the_item_only_once_its_prompt_is_on() {
        // Already focused (hovered first): its prompt on now = use at once.
        assert_eq!(use_step(true, true, 0, 0), UseStep::Use);
        // The click moved the focus: the prompt seen before it settles may be the old item's.
        assert_eq!(use_step(true, true, 50_000, USE_SETTLE_US), UseStep::Wait);
        assert_eq!(use_step(true, true, USE_SETTLE_US, USE_SETTLE_US), UseStep::Use);
        // The focus not on the item yet, or no prompt: wait, then give up (a weapon: pinned).
        assert_eq!(use_step(false, true, 200_000, 0), UseStep::Wait);
        assert_eq!(use_step(true, false, 200_000, 0), UseStep::Wait);
        assert_eq!(use_step(true, false, USE_WAIT_US + 1, 0), UseStep::GiveUp);
        // The message types the hotkey and the selectable wait for.
        assert_eq!(QUICK_DOWN_TYPE, 0x0248_eedf);
        assert_eq!(EXIT_MODIFY_TYPE, 0x242b_1ebd);
    }

    #[test]
    fn the_point_picks_the_rect_it_is_in() {
        let rects = [[0.0, 0.0, 10.0, 10.0], [20.0, 0.0, 10.0, 10.0]];
        assert_eq!(item_at(&rects, [5.0, 5.0]), Some(0));
        assert_eq!(item_at(&rects, [25.0, 9.9]), Some(1));
        assert_eq!(item_at(&rects, [15.0, 5.0]), None);
        assert_eq!(item_at(&rects, [30.0, 5.0]), None);
    }

    #[test]
    fn the_vector_is_unit_and_none_at_the_centre() {
        let v = unit_towards([0.0, 0.0], [3.0, -4.0]).unwrap();
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] + 0.8).abs() < 1e-6);
        assert!(unit_towards([1.0, 1.0], [1.0, 1.0]).is_none());
        // Longer than the title's dead zone (0.6, `RadialPanelParams + 0x20`).
        assert!((v[0] * v[0] + v[1] * v[1]).sqrt() > 0.6);
    }
}
