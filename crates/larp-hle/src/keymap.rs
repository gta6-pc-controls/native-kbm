//! The keyboard (and mouse buttons) by ACTION in the title's own input
//! mapper, as on the default PC layout
//! (build 1.0.2.1). Off by default: `LARP_NATIVE_KEYMAP=1`, with the engine's
//! keyboard+mouse device attached to the mapper (`LARP_NATIVE_KBM=1`,
//! `crate::nativekbm`).
//!
//! - The default table is data: `keymap_default.tsv` (made from the title's control data and the
//!   default PC QWERTY layout (common PC conventions for third-person action games)): per binding a group (the context it shows under),
//!   an id (`INPUT_JUMP`; `INPUT_MOVE_UD:UP` = the key pushes the stick up;
//!   `0x1234ABCD` = an action of the title without a name), two keys
//!   (`KEY_*`/`MOUSE_*`, the engine's names), where it came from (`title` our
//!   choice, `pcref`, `stick`, `role` = the key of the named actions on the
//!   same pad button in the same group, `-` none), the pad source and the
//!   contexts the action is on in.
//! - The user's file (`keymappings.xml`, `LARP_KEYMAP_FILE`) holds only the
//!   bindings that differ, in the default PC layout's `KeyMappings` layout (`<CustomMappings>
//!   <Actions><Item key="INPUT_SPRINT"><Item><Item>KEY_RSHIFT</Item></Item>
//!   <Item /></Item></Actions></CustomMappings>`: per action, two slots).
//! - Each binding slot is a named source of ours (`larp_kn_<id>_<slot>` ->
//!   `{key, INVALID_SOURCE}`) compiled as a source (`larp_ks_<id>_<slot>`),
//!   and a mapping `{action, sequence, source}` in our set `larp_keys`, put
//!   in after each compile of the title's control data by
//!   `crate::menumappings` (the mechanism of the `INPUT_CURSOR_*`). The
//!   sequence is the one(s) the title's own pad mapping of the action uses
//!   (hold, double press...). A stick direction gets the flags that make the
//!   key give what the stick gives that way with the pad mapping active now
//!   (the title's invert/southpaw sets; the engine's sticks are +1 right and
//!   down: `FRONTEND_NAV_DOWN` is the positive half of `PAD_LY`).
//! - The context is not written anywhere: the engine only lets an action be
//!   on where its context allows it (`E` can be `INPUT_INTERACT_LOCKON_ROB`
//!   locked on a person and the horn in a car). One exception, asked by the
//!   user: Esc. In menus it goes back one screen (`INPUT_FRONTEND_CANCEL`,
//!   `INPUT_GAME_MENU_CANCEL`), in the game it opens the pause
//!   (`INPUT_FRONTEND_PAUSE`, which the pause menu also takes as "close
//!   all"). So the pause bindings of `KEY_ESCAPE` get the unused key 0xE8,
//!   and `crate::nativekbm` sends Esc as 0xE8 while no menu context (with the
//!   cursor actions, `crate::contextprobe`) is on.
//! - A slot without a key (or a mouse key without the device's mouse,
//!   `LARP_NATIVE_KBM_MOUSE=1`) gets no mapping (a binding on
//!   `INVALID_SOURCE` is never updated and kept a stale "live" state); a
//!   rebind needs no layout switch, only a compile (`apply`).
//!
//! N5: once the keys reach the title's mapper (the device attached, our
//! mappings in), the virtual pad stops pressing anything for the keyboard
//! (`gameinput::mouse::mnk_pad`); it stays for the player's identity and the
//! physical pad. `LARP_LEGACY_PAD_KEYS=1` keeps the old binds (emergency).
//!
//! Routes by context (as on the classic PC layout, Q is the radio only in
//! a vehicle; on foot Q is only cover): a binding may carry a route (column
//! 15 (route): context hashes, any on, or `!` none on). Each (key, route) gets
//! an alias, a virtual key of [`ALIAS_CODES`] (Windows assigns none of
//! them, no keyboard sends one, the title's key table names none), as the
//! pause's Esc is 0xE8: the routed slot is mapped on the alias, an unrouted
//! slot of that key on the key AND on every alias of it. At the key's press
//! `crate::nativekbm` sends the alias of the first route that holds with the
//! contexts on now ([`route_param`]), else the key, and the release goes
//! where the press went ([`RouteMemory`]). The remapping screen and the
//! prompts still show the key (`larp_game::prompts::set_key_alias`).
//!
//! Routes by prompt ("F starts the door's lockpick, F enters the
//! car"): column 16 (route by prompt) = `KEY:MARKER` gives the binding's slot of
//! that key an EXCLUSIVE alias (only this action is on it). At the key's
//! press, when exactly one action with such a route has a prompt on screen
//! whose text has its marker (built by the title in the last
//! [`PROMPT_WINDOW_US`], `crate::promptroute` notes it, [`note_prompt_from`]),
//! the key goes as that action's alias; with none or two, the key goes as
//! itself (the table's own action: entering the vehicle) or by its context
//! route. Declared rule by rule in the table. `KEY:MARKER@MS` gives the rule
//! its own window; `KEY:MARKER@ctx=HASH[,HASH]` keeps the prompt on screen
//! while one of those contexts is on, once built since it came on (the
//! lock-on's taunt on F: built once, kept); `KEY:MARKER@shown` keeps it on
//! screen while the contexts it was built in (the base OnFoot/InVehicle left
//! out) all stay on, with no context named in the table (the lock-on's
//! prompts built while locked on or while aiming). A widget or world prompt
//! also ends when its own signal stops, including in a base context where
//! the signal keeps it alive beyond the window. Such rules win over a
//! second prompt of the same key on screen. `+KEY:MARKER` is a SHARED rule:
//! the slot is on the exclusive alias and also on its key as without the
//! rule, so only a prompt on screen changes where the key goes; `A|B` in the
//! marker = any of them. The shared rules go by the title's
//! `~INPUT_...|PromptId=CTX_*~` tags (the PromptId -> input pairs extracted by
//! btb_100): the fishing's right stick on W/A/S/D with `CTX_REEL`, the
//! species info on Q with `CTX_BACK`, the right button only aiming with
//! `CTX_AIM`/`CTX_GRIP`/`CTX_PROLO_AIM`.
//!
//! Routes by the player's state ("armed, the right button always
//! aims in the car; unarmed, it interacts"): column 15 (route) =
//! `[KEY:][!]state:NAME[;contexts]` ([`StateRoute`]; `armed` = the weapon
//! chosen for the main hand, `crate::playerstate`, read at each mapper
//! update while such a route exists). Only the named key of the binding is
//! routed; its alias is EXCLUSIVE (as a prompt route's). At the press the
//! first state route that holds (state and contexts) wins over the prompt
//! and context routes. Declared in the table.
//!
//! Public API for the remapping screen (K4): [`bindings`], [`bindable_keys`],
//! [`set_key`], [`reset`], [`reset_all`], [`conflicts`], [`save`], [`apply`].

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use crate::namehash::joaat;
use crate::inputnames;

const DEFAULT_TSV: &str = include_str!("keymap_default.tsv");

pub(crate) const KEY_ESCAPE: u32 = 0x1b;
/// The key Esc is sent as outside the menus (VK 0xE8 is unassigned).
pub(crate) const KEY_ESC_GAME: u32 = 0xe8;
const INVALID_SOURCE: u32 = 0xf000;
const SEQ_DIRECT: u32 = 0x96d0_4da8;
const MOUSE_FIRST: u32 = 0x1000;
const MOUSE_END: u32 = 0x100a;
/// The mouse's buttons (left, right, middle, 4, 5): they can be routed (the
/// right button is "interact" with `INTERACT_LOCKON_VEH`'s prompt on screen).
const MOUSE_BUTTONS_END: u32 = 0x1005;
/// The wheel (`MOUSE_WHEEL_UP`, `MOUSE_WHEEL_DOWN`): a press and a let go
/// per notch from the device's update (`crate::nativekbm`), so it can be
/// routed as the buttons: the radar's places on the wheel only outside the
/// weapon wheel (`!632DF0AF`), whose page items take the wheel too.
const MOUSE_WHEEL_FIRST: u32 = 0x1008;
const MOUSE_WHEEL_END: u32 = 0x100a;

/// A mouse source that can be routed (an alias in the mapper, as a key):
/// the buttons and the wheel; not the axes.
fn routable_mouse(key: u32) -> bool {
    (MOUSE_FIRST..MOUSE_BUTTONS_END).contains(&key) || (MOUSE_WHEEL_FIRST..MOUSE_WHEEL_END).contains(&key)
}

/// The pause actions: Esc there is "only outside the menus".
const PAUSE_ACTIONS: [u32; 2] = [joaat("INPUT_FRONTEND_PAUSE"), joaat("INPUT_FRONTEND_PAUSE_ALTERNATE")];
/// The aliases of the routes, in the order given: virtual keys Windows
/// assigns to no key (0x97..=0x9F "Unassigned", the first nine as before;
/// 0x3A..=0x40 "Undefined"; 0x0E..=0x0F "Unassigned"; since 09/12 0x5E,
/// 0xB8, 0xB9, 0xE0, 0xFC "Reserved" and 0xE9 "OEM specific", of no PC
/// layout: no keyboard or driver sends them; the title's key table,
/// `crate::inputnames`, names none of them; test `aliases_are_no_real_key`).
/// The list is `larp_game::prompts`' (the icon of each alias shows its key).
pub(crate) const ALIAS_CODES: [u32; 38] = larp_game::prompts::KEY_ALIAS_CODES;

/// `param` is one of the aliases.
pub(crate) fn is_alias(param: u32) -> bool {
    ALIAS_CODES.contains(&param)
}

/// Which way a binding moves its action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// A button (the key's value, 0 or 1).
    Button,
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    /// The stick's value that way: the engine's sticks are +1 right and down.
    fn stick_value(self) -> i32 {
        match self {
            Dir::Right | Dir::Down => 1,
            Dir::Left | Dir::Up => -1,
            Dir::Button => 1,
        }
    }
}

/// Where a binding's keys are live (column 15 (route)): `[KEY:]` for one key
/// of the binding (none: every key), then with any of these contexts of the
/// title on, or (`!`) with none of them on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub key: Option<u32>,
    pub not: bool,
    pub contexts: Vec<u32>,
    /// A route by prompt: the action whose prompt on screen picks the alias
    /// (the contexts are then empty and unused).
    pub prompt: Option<u32>,
    /// A route by the player's state (`crate::playerstate`): its contexts,
    /// when there are any, must hold too.
    pub state: Option<StateRoute>,
}

/// The state part of a route (column 15 `[KEY:][!]state:NAME[;contexts]`,
/// "armed, the right button aims in the car; unarmed, it interacts").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateRoute {
    /// The name in the table (`armed`).
    pub name: &'static str,
    /// Its bit of `crate::playerstate::bits`.
    pub bit: u32,
    /// `!state:...`: the bit off.
    pub not: bool,
    /// `KEY:state:...`: only that key of the binding is routed (the
    /// binding's other key stays everywhere: the d-pad's up arrow
    /// interacts armed or not).
    pub key: Option<u32>,
}

/// The states a route can name, and their bits.
const STATE_NAMES: [(&str, u32); 1] = [("armed", crate::input_state::ARMED)];

impl Route {
    /// `[KEY:]579FFAC8`, `[KEY:]!579FFAC8`, `A,B` (hashes in hex); a state route
    /// (see [`StateRoute`]); `None` for empty or malformed.
    fn parse(text: &str) -> Option<Route> {
        let t = text.trim();
        if t.contains("state:") {
            return Route::parse_state(t);
        }
        let (key, rest) = match t.split_once(':') {
            Some((k, c)) => (Some(parse_key(k.trim())?), c),
            None => (None, t),
        };
        let (not, contexts) = parse_contexts(rest);
        (!contexts.is_empty()).then_some(Route { key, not, contexts, prompt: None, state: None })
    }

    /// `[KEY:][!]state:NAME[;[!]HASH,HASH]`.
    fn parse_state(t: &str) -> Option<Route> {
        let at = t.find("state:")?;
        let (head, tail) = t.split_at(at);
        let (head, not) = match head.strip_suffix('!') {
            Some(h) => (h, true),
            None => (head, false),
        };
        let key = match head {
            "" => None,
            h => Some(parse_key(h.strip_suffix(':')?)?),
        };
        let rest = &tail["state:".len()..];
        let (name, contexts) = match rest.split_once(';') {
            Some((n, c)) => (n, Some(parse_contexts(c))),
            None => (rest, None),
        };
        let &(name, bit) = STATE_NAMES.iter().find(|(n, _)| *n == name.trim())?;
        let (ctx_not, contexts) = match contexts {
            Some((_, list)) if list.is_empty() => return None,
            Some(c) => c,
            None => (false, Vec::new()),
        };
        Some(Route { key: None, not: ctx_not, contexts, prompt: None, state: Some(StateRoute { name, bit, not, key }) })
    }

    /// Whether the route holds with these contexts on (none known: none on,
    /// so a `!` route holds and a plain one does not).
    pub(crate) fn holds(&self, on: &[u32]) -> bool {
        self.contexts.iter().any(|c| on.contains(c)) != self.not
    }

    /// A state route holds with these contexts on and the player's state
    /// `bits` (its contexts, if any, and its bit on or, `!`, off).
    pub(crate) fn holds_state(&self, on: &[u32], bits: u32) -> bool {
        let Some(s) = self.state else {
            return false;
        };
        (self.contexts.is_empty() || self.holds(on)) && ((bits & s.bit != 0) != s.not)
    }

    /// The route is for `key` (a context or state route may name one key of the binding).
    pub(crate) fn applies_to(&self, key: u32) -> bool {
        self.key.or_else(|| self.state.and_then(|s| s.key)).is_none_or(|k| k == key)
    }

    pub(crate) fn text(&self) -> String {
        if let Some(action) = self.prompt {
            return format!("prompt:{action:08X}");
        }
        let list = self.contexts.iter().map(|c| format!("{c:08X}")).collect::<Vec<_>>().join(",");
        let list = if self.not { format!("!{list}") } else { list };
        let Some(s) = self.state else {
            let key = self.key.map_or_else(String::new, |k| format!("{}:", key_name(k)));
            return format!("{key}{list}");
        };
        let key = s.key.map_or_else(String::new, |k| format!("{}:", key_name(k)));
        let not = if s.not { "!" } else { "" };
        let ctx = if self.contexts.is_empty() { String::new() } else { format!(";{list}") };
        format!("{key}{not}state:{}{ctx}", s.name)
    }
}

/// `579FFAC8`, `!579FFAC8`, `A,B`: (`!`, the hashes).
fn parse_contexts(text: &str) -> (bool, Vec<u32>) {
    let t = text.trim();
    let (not, rest) = match t.strip_prefix('!') {
        Some(r) => (true, r),
        None => (false, t),
    };
    (not, rest.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect())
}

/// One binding: an action (or a direction of an axis action) and two keys.
#[derive(Clone, Debug)]
pub struct Binding {
    /// The group it shows under (the context: `OnFoot`, `FrontendMenu`...).
    pub group: String,
    /// `INPUT_JUMP`, `INPUT_MOVE_UD:UP`, `0x1234ABCD`.
    pub id: String,
    /// `INPUT_JUMP` or `0x1234ABCD` (no name).
    pub action: String,
    /// The joaat of the lower-case name: what the control data holds.
    pub action_hash: u32,
    pub dir: Dir,
    /// The stick (`PAD_LX`...) of a direction, 0 for a button.
    pub axis: u32,
    /// Its flags in the default table (used while the title's are not known).
    pub default_flags: u8,
    /// The pad source in the title's data (`PAD_RDOWN`, `PAD_LY/2`).
    pub pad: String,
    /// Where the action is on (the groups of the table).
    pub contexts: Vec<String>,
    /// `title`, `classic`, `pcref`, `stick`, `role`, `-`.
    pub origin: String,
    pub note: String,
    /// The key follows the default PC layout (two such bindings on one key is what the default PC layout does):
    /// every key of the binding is the default PC layout's.
    pub pcref_like: bool,
    /// Where each key (slot order) comes from (column 9):
    /// `r` the default PC layout gives the action this key, `g` the classic PC layout's list does, `b`
    /// both, `0` another source. Two bindings share a key without a conflict
    /// only when it comes from the same layout in both (measured: the classic
    /// layout's F to enter and the default PC layout's F of the melee attack punched the car).
    pub key_from: [u8; 2],
    /// The title's contexts that have the action as their own (hash): two
    /// bindings are on together only if they share one.
    pub own_contexts: Vec<u32>,
    /// The pad sources of the action in the reference sets (hash of the
    /// mapping's source): "same pad button" only between bindings that
    /// share one of them.
    pub sources: Vec<u32>,
    /// The pad's digital buttons of all the action's sources, no axes
    /// (`botoes`, 14th column, optional): two bindings sharing one are the
    /// same pad button (the LB fires `TAB_LEFT` and `TAB_LEFT_ALT`).
    pub buttons: Vec<String>,
    /// The route of the binding's keys (column 15 (route)); `None`: everywhere.
    pub route: Option<Route>,
    /// The route by prompt (column 16 (route by prompt), `KEY:MARKER`): that key's
    /// slot goes only by the action's prompt on screen with the marker.
    pub prompt_route: Option<(u32, String)>,
    /// A SHARED route by prompt (column 16 `+KEY:MARKER`): with the prompt on
    /// screen the key goes only to this action, as any route by prompt; without
    /// it the slot stays on its key (and its context route) as if unrouted.
    /// The rules by the title's `PromptId=CTX_*` (data extracted by btb_100).
    pub prompt_shared: bool,
    /// The text the title drew with the action in a prompt (12th column): the display name of an action
    /// without an `INPUT_*` name; empty if none.
    pub prompt_name: String,
    /// The display label of an action without a name and without a prompt text
    /// (13th column).
    /// Display order: `prompt_name`, the `INPUT_*` name, then this.
    pub label: String,
    /// The table's keys and the keys in use (after the user's file).
    pub defaults: [Option<u32>; 2],
    pub keys: [Option<u32>; 2],
}

impl Binding {
    fn differs(&self) -> bool {
        self.keys != self.defaults
    }
}

/// A key on two bindings that are on together.
#[derive(Clone, Debug)]
pub struct Conflict {
    pub key: String,
    pub first: String,
    pub second: String,
    pub group: String,
}

struct Table {
    bindings: Vec<Binding>,
    by_id: HashMap<String, usize>,
    /// The bindings whose mappings went into the resolver (only grows).
    mapped: Vec<bool>,
    path: Option<PathBuf>,
}

/// `LARP_NATIVE_KEYMAP=1` with `LARP_NATIVE_KBM=1` (the keys reach the
/// mapper by the engine's keyboard device; `crate::input_gates` warns).
static ON: LazyLock<bool> = LazyLock::new(|| crate::input_gates::gates().keymap);
static LEGACY: LazyLock<bool> =
    LazyLock::new(|| larp_core::switch::on("LARP_LEGACY_PAD_KEYS"));
static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(|| Mutex::new(load()));
/// Our mappings went into a resolver at least once.
static INJECTED: AtomicBool = AtomicBool::new(false);
/// A compile is asked for (`apply`), done at the start of the mapper's update
/// (`crate::nativekbm`'s tick, before the title's update: ).
static RECOMPILE: AtomicBool = AtomicBool::new(false);
/// The keys of each binding as they last went into the mapper (a [`plan`]
/// whose mappings `crate::menumappings` found in the resolver: [`note_in_mapper`]), by id.
static IN_MAPPER: LazyLock<Mutex<HashMap<String, [Option<u32>; 2]>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Bindings whose keys differ from [`IN_MAPPER`] when `apply` was last asked.
static QUEUED_CHANGES: AtomicU32 = AtomicU32::new(0);
static PAD_KEYS_OFF_LOGGED: AtomicBool = AtomicBool::new(false);

/// `LARP_NATIVE_KEYMAP=1` (with `LARP_NATIVE_KBM=1`).
pub fn requested() -> bool {
    *ON
}

/// `LARP_LEGACY_PAD_KEYS=1`: the virtual pad keeps its keyboard binds.
pub fn legacy_pad_keys() -> bool {
    *LEGACY
}

/// The keys go to the title's mapper by action now (device attached, our
/// mappings in).
pub(crate) fn live() -> bool {
    *ON && INJECTED.load(Ordering::Relaxed) && crate::input_state::keyboard_attached()
}

/// N5: the virtual pad presses nothing for the keyboard (logged once when
/// it starts).
pub(crate) fn pad_keys_off() -> bool {
    let off = crate::input_gates::pad_keys_off(
        *ON,
        INJECTED.load(Ordering::Relaxed),
        crate::input_state::keyboard_attached(),
        *LEGACY,
    );
    if off && !PAD_KEYS_OFF_LOGGED.swap(true, Ordering::Relaxed) {
        tracing::info!(
            frame = larp_gpu::frame::current(),
            mouse_buttons_native = crate::input_state::delivers_mouse(),
            "keymap: the virtual pad's keyboard binds are off from now on: every key reaches the title's mapper by action only (LARP_LEGACY_PAD_KEYS=1 brings the old binds back)"
        );
    }
    off
}

pub(crate) fn note_injected() {
    INJECTED.store(true, Ordering::Relaxed);
}

/// Taken by `crate::menumappings` at the start of the mapper's update.
pub(crate) fn take_recompile() -> bool {
    RECOMPILE.swap(false, Ordering::AcqRel)
}

/// A compile is asked for and not done yet (not taken).
pub(crate) fn recompile_asked() -> bool {
    RECOMPILE.load(Ordering::Acquire)
}

/// Bindings with other keys than the mapper has, counted when `apply` was asked.
pub(crate) fn queued_changes() -> u32 {
    QUEUED_CHANGES.load(Ordering::Relaxed)
}

/// How many `bindings` have other keys than `before` (by id; one missing
/// from `before` counts if it has a key).
fn changed_since(before: &HashMap<String, [Option<u32>; 2]>, bindings: &[Binding]) -> usize {
    bindings
        .iter()
        .filter(|b| match before.get(&b.id) {
            Some(keys) => *keys != b.keys,
            None => b.keys.iter().any(Option::is_some),
        })
        .count()
}

/// The keys of `plan` are in the mapper: called by `crate::menumappings`
/// once its mappings went into the resolver (not by [`plan`]: an injection
/// that stops early, a source clash, leaves the mapper with the keys it had,
/// and [`apply`] must count against those). `true` when they differ from
/// what was noted before.
pub(crate) fn note_in_mapper(plan: &Plan) -> bool {
    let mut m = IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner());
    let same = m.len() == plan.keys.len() && plan.keys.iter().all(|(id, keys)| m.get(id) == Some(keys));
    if same {
        return false;
    }
    m.clear();
    m.extend(plan.keys.iter().cloned());
    drop(m);
    bump();
    true
}

fn table() -> std::sync::MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Routes by context: the aliases.
// ---------------------------------------------------------------------------

/// The aliases given so far: (key, route, alias), in the order given.
static ALIASES: Mutex<Vec<(u32, Route, u32)>> = Mutex::new(Vec::new());
static ALIASES_FULL_LOGGED: AtomicBool = AtomicBool::new(false);

/// The alias of `key` on `route`, given on the first ask; `None` when the
/// range is used up (the slot then stays on the key) or for the mouse's
/// axes and Esc (a mouse button or a wheel notch reaches the mapper as the
/// alias, a key).
fn alias_for(key: u32, route: &Route) -> Option<u32> {
    if (key >= 0x100 && !routable_mouse(key)) || key == KEY_ESCAPE || key == KEY_ESC_GAME || is_alias(key) {
        return None;
    }
    let mut list = ALIASES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, _, alias)) = list.iter().find(|(k, r, _)| *k == key && r == route) {
        return Some(alias);
    }
    let Some(&alias) = ALIAS_CODES.get(list.len()) else {
        if !ALIASES_FULL_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                key = %key_name(key),
                route = %route.text(),
                aliases = ALIAS_CODES.len(),
                "keymap: route: no alias left (all used up): the key stays on its own parameter"
            );
        }
        return None;
    };
    list.push((key, route.clone(), alias));
    drop(list);
    larp_game::prompts::set_key_alias(alias, key);
    tracing::info!(
        key = %key_name(key),
        route = %route.text(),
        alias = format_args!("{alias:#x}"),
        "keymap: route by context: the key reaches the mapper as this alias while the route holds"
    );
    Some(alias)
}

/// The actions each context alias carries by their route (column 15, not a
/// state route) and their own contexts (column 10), as the last
/// [`register_routes`] gave them: who owns what a context on top asks for
/// ([`overlay_route`]).
static ROUTE_OWNERS: LazyLock<Mutex<HashMap<u32, Vec<(u32, Vec<u32>)>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The aliases of the shared prompt routes (`+KEY:MARKER`) on a stick, per (key, the stick's pad
/// base: `PAD_RY`), as the last [`register_routes`] gave them: an unrouted half of the same stick on
/// that key goes on them too ([`slot_params`]). The pad moves both: tilting the right stick down
/// moves `INPUT_MINIGAME_FISHING_RIGHT_AXIS_Y` and `..._RIGHT_AXIS_DOWN_ONLY` together, and under
/// the reel's `CTX_REEL` prompt S went only to the first (13/12, family F5).
static SHARED_STICK_ALIASES: LazyLock<Mutex<HashMap<(u32, String), Vec<u32>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The stick of a pad source (`PAD_RY/0` -> `PAD_RY`), `None` for a button.
fn stick_base(pad: &str) -> Option<&str> {
    let base = pad.split('/').next()?;
    matches!(base, "PAD_LX" | "PAD_LY" | "PAD_RX" | "PAD_RY").then_some(base)
}

/// Gives the aliases of every routed key of `bindings` (before planning or
/// checking: an unrouted binding of a routed key goes on its context
/// aliases too) and notes the prompt routes' actions and markers.
fn register_routes(bindings: &[Binding]) {
    let mut owners: HashMap<u32, Vec<(u32, Vec<u32>)>> = HashMap::new();
    let mut sticks: HashMap<(u32, String), Vec<u32>> = HashMap::new();
    for b in bindings {
        if let Some(r) = &b.route {
            for &k in b.keys.iter().flatten().filter(|&&k| r.applies_to(k)) {
                let alias = alias_for(k, r);
                if let Some(alias) = alias.filter(|_| r.prompt.is_none() && r.state.is_none()) {
                    let list = owners.entry(alias).or_default();
                    if !list.iter().any(|(a, _)| *a == b.action_hash) {
                        list.push((b.action_hash, b.own_contexts.clone()));
                    }
                }
            }
        }
        if let Some((key, rule)) = &b.prompt_route {
            let alias = alias_for(*key, &prompt_route_of(b.action_hash));
            if let (true, Some(alias), Some(base)) = (b.prompt_shared, alias, stick_base(&b.pad)) {
                let list = sticks.entry((*key, base.to_owned())).or_default();
                if !list.contains(&alias) {
                    list.push(alias);
                }
            }
            // `MARKER@MS`: the rule's own window (a prompt the title rebuilds
            // less often than "Arrombar"); `MARKER@ctx=HASH[,HASH]`: on screen
            // while one of those contexts is on, once built since it came on
            // ([`prompt_shown_with`]); without either, the common window.
            let (marker, window, while_on) = parse_prompt_rule(rule);
            let shown = while_on.as_ref().is_some_and(Vec::is_empty);
            let while_on = while_on.filter(|c| !c.is_empty());
            PROMPT_RULES.lock().unwrap_or_else(|e| e.into_inner()).insert(b.action_hash, marker);
            let mut shown_rules = PROMPT_SHOWN.lock().unwrap_or_else(|e| e.into_inner());
            if shown {
                shown_rules.insert(b.action_hash);
            } else {
                shown_rules.remove(&b.action_hash);
            }
            drop(shown_rules);
            let mut own_windows = PROMPT_WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
            match window {
                Some(w) => own_windows.insert(b.action_hash, w),
                None => own_windows.remove(&b.action_hash),
            };
            let mut whiles = PROMPT_WHILE.lock().unwrap_or_else(|e| e.into_inner());
            match while_on {
                Some(c) => whiles.insert(b.action_hash, c),
                None => whiles.remove(&b.action_hash),
            };
        }
    }
    *ROUTE_OWNERS.lock().unwrap_or_else(|e| e.into_inner()) = owners;
    *SHARED_STICK_ALIASES.lock().unwrap_or_else(|e| e.into_inner()) = sticks;
}

/// Column 16's rule after the key: `MARKER`, `MARKER@MS` (its own window,
/// µs), `MARKER@ctx=HASH[,HASH]` (on screen while one of those contexts is
/// on) or `MARKER@shown` (on screen while the contexts it was built in stay
/// on: `Some(empty)`): (marker, window, contexts).
fn parse_prompt_rule(rule: &str) -> (String, Option<u64>, Option<Vec<u32>>) {
    let Some((marker, tail)) = rule.split_once('@') else {
        return (rule.trim().to_owned(), None, None);
    };
    let tail = tail.trim();
    if tail.eq_ignore_ascii_case("shown") {
        return (marker.trim().to_owned(), None, Some(Vec::new()));
    }
    if let Some(list) = tail.strip_prefix("ctx=") {
        let contexts: Vec<u32> = list.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect();
        return (marker.trim().to_owned(), None, (!contexts.is_empty()).then_some(contexts));
    }
    (marker.trim().to_owned(), tail.parse::<u64>().ok().map(|ms| ms * 1000), None)
}

/// A prompt built `ago` µs ago counts as on screen: with contexts of its own
/// (`@ctx=`), while one of them is on (`on`) and the prompt was built since
/// it came on (`on_for(context)`: how long it has been on), whatever the
/// time (the title builds the lock-on's prompt once and keeps it: 1.2 s
/// was not enough, 10/12); else within `window`.
fn prompt_shown_with(ago: u64, window: u64, while_on: Option<&[u32]>, on: &[u32], on_for: &dyn Fn(u32) -> Option<u64>) -> bool {
    match while_on {
        Some(contexts) => contexts.iter().any(|&c| context_held(c, ago, on, on_for)),
        None => ago <= window,
    }
}

/// `c` is on and has been since `ago` µs (no break since the prompt's build).
fn context_held(c: u32, ago: u64, on: &[u32], on_for: &dyn Fn(u32) -> Option<u64>) -> bool {
    on.contains(&c) && on_for(c).is_some_and(|d| ago <= d)
}

/// The base contexts (a slot's own: on foot, in a vehicle) are left out of
/// a prompt's build contexts (`@shown`): they hold whatever is on screen.
const BASE_CONTEXTS: [u32; 2] = [joaat("OnFoot"), joaat("InVehicle")];
const _: () = assert!(BASE_CONTEXTS[0] == 0xf5a6_38b9 && BASE_CONTEXTS[1] == 0x579f_fac8);

/// The contexts a prompt was built in, the base ones left out (`@shown`).
fn build_contexts(steady: &[u32]) -> Vec<u32> {
    steady.iter().copied().filter(|c| !BASE_CONTEXTS.contains(c)).collect()
}

/// A `@shown` prompt built `ago` µs ago in the contexts `built_in` (base
/// ones left out) counts as on screen while ALL of them are still on without
/// a break since the build, whatever the time (the title builds a lock-on's
/// or an aim's prompt once and keeps it while that interaction lasts); off
/// at once when one goes off. Built with none but the base contexts: the
/// common window, as a plain rule.
fn shown_while_built(ago: u64, window: u64, built_in: &[u32], on: &[u32], on_for: &dyn Fn(u32) -> Option<u64>) -> bool {
    if built_in.is_empty() {
        return ago <= window;
    }
    built_in.iter().all(|&c| context_held(c, ago, on, on_for))
}

/// A `@shown` prompt built with only the base contexts on, drawn in the world
/// (`0x47e480`'s `rcx`): the title stamps the world prompt at `+0xc78` with
/// its frame count every frame while it is on screen (13/12, VODKA 0.7.0,
/// the safe drill's "Try again (R)": `+0xc78` 0x23db3 -> 0x23db4 -> ... one
/// per update, `crate::promptlife`). The stamp standing still for
/// [`STAMP_STILL_GONE`] updates in a row (or the object unreadable) is the
/// prompt gone: no clock.
const WORLD_STAMP: usize = 0xc78;
const STAMP_STILL_GONE: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorldLife {
    at: usize,
    stamp: Option<u32>,
    still: u32,
}

impl WorldLife {
    const fn new(at: usize) -> Self {
        Self { at, stamp: None, still: 0 }
    }

    /// A read of the stamp at a mapper update (`None`: unreadable). `false`: the prompt is gone.
    fn observe(&mut self, stamp: Option<u32>) -> bool {
        match (stamp, self.stamp) {
            (None, _) => return false,
            (Some(s), Some(last)) if s == last => self.still += 1,
            (Some(s), _) => {
                self.stamp = Some(s);
                self.still = 0;
            }
        }
        self.still < STAMP_STILL_GONE
    }
}

/// In 1.0.2.1, 0xb1e8d0 copies the prompt id before calling 0xb1ea80,
/// but sets the live byte only on return. 0x6fc300 clears that byte by id,
/// then 0x6faf10 invalidates the id. Check both on subsequent mapper ticks:
/// an unchanged id is normal, and a live slot can have a different occupant.
const WIDGET_ID: usize = 0x2ec;
const WIDGET_LIVE: usize = 0x2f2;
/// The mapper can run while the UI thread is still inside 0xb1ea80.
/// A build that never publishes its live byte must also retire.
const WIDGET_START_TICKS: u8 = 2;

fn widget_state(at: usize) -> Option<(u32, bool)> {
    let mut bytes = [0; WIDGET_LIVE - WIDGET_ID + 1];
    // SAFETY: read-only guarded copy of the widget fields, including after retirement.
    unsafe { crate::memcheck::read_bytes(at.checked_add(WIDGET_ID)?, &mut bytes) }.then(|| {
        let [a, b, c, d, _, _, live] = bytes;
        (u32::from_le_bytes([a, b, c, d]), live == 1)
    })
}

/// One owner per action. Only a new build can revive an ended prompt,
/// never a reused slot or another test of the same action elsewhere.
enum Signal {
    World(WorldLife),
    Widget { at: usize, id: u32, seen_live: bool, pending: u8 },
    Interaction,
}

#[derive(Default)]
struct PromptLives {
    active: HashMap<u32, Signal>,
    ended: HashSet<u32>,
}

/// What is known of a `@shown` prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Life {
    /// Its signal says it is on screen.
    On,
    /// Its signal stopped: gone.
    Gone,
    /// No signal of its own (the common window rules).
    Unknown,
}

impl PromptLives {
    fn built_widget(&mut self, action: u32, at: usize) -> &'static str {
        if let Some((id, seen_live)) = widget_state(at) {
            self.ended.remove(&action);
            self.active.insert(action, Signal::Widget { at, id, seen_live, pending: 0 });
            "the widget's prompt id (+0x2ec) and live flag (+0x2f2)"
        } else {
            self.active.remove(&action);
            self.ended.insert(action);
            "widget unreadable at build"
        }
    }

    /// A world stamp applies inside a minigame too. A plain text pass
    /// must not displace an object already tracking this action.
    fn built(&mut self, action: u32, world: usize, base_only: bool, option_now: bool) -> Option<&'static str> {
        self.ended.remove(&action);
        if world >= 0x1_0000 {
            if matches!(self.active.get(&action), Some(Signal::World(w)) if w.at == world) {
                return None;
            }
            self.active.insert(action, Signal::World(WorldLife::new(world)));
            return Some("the world prompt's frame stamp (+0xc78)");
        }
        if matches!(self.active.get(&action), Some(Signal::World(_) | Signal::Widget { .. })) {
            return None;
        }
        if base_only && option_now {
            if self.active.insert(action, Signal::Interaction).is_none() {
                return Some("the title's test of its interaction option every frame");
            }
        } else {
            self.active.remove(&action);
        }
        None
    }

    /// A mapper update: `stamp(at)` reads a world prompt's stamp, `option(action)` says whether the
    /// title tested the action's option in the last frames. The prompts gone now, by which signal.
    fn tick(&mut self, stamp: impl Fn(usize) -> Option<u32>, option: impl Fn(u32) -> bool) -> Vec<(u32, &'static str)> {
        let mut gone = Vec::new();
        self.active.retain(|&action, signal| {
            let (alive, reason) = match signal {
                Signal::World(w) => (w.observe(stamp(w.at)), "the world prompt's frame stamp stopped"),
                Signal::Widget { at, id, seen_live, pending } => {
                    let alive = match widget_state(*at) {
                        Some((current, true)) if current == *id => {
                            *seen_live = true;
                            true
                        }
                        Some((current, false)) if current == *id && !*seen_live && *pending < WIDGET_START_TICKS => {
                            *pending += 1;
                            true
                        }
                        _ => false,
                    };
                    (alive, "widget hidden, replaced or unreadable")
                }
                Signal::Interaction => (option(action), "the title no longer tests its interaction option"),
            };
            if !alive {
                gone.push((action, reason));
            }
            alive
        });
        self.ended.extend(gone.iter().map(|&(a, _)| a));
        gone
    }

    fn life(&self, action: u32) -> Life {
        if self.ended.contains(&action) {
            Life::Gone
        } else if self.active.contains_key(&action) {
            Life::On
        } else {
            Life::Unknown
        }
    }
}

static PROMPT_LIVES: LazyLock<Mutex<PromptLives>> = LazyLock::new(|| Mutex::new(PromptLives::default()));
static PROMPT_WORLD_LINES: AtomicU32 = AtomicU32::new(0);
const PROMPT_WORLD_LINES_MAX: u32 = 40;

/// The frames an interaction option the title tests every frame may go untested and still
/// count as on screen (`crate::prompticons::option_tested_within`, rule R3's).
const OPTION_FRAMES: u64 = 3;

/// Only a matching prompt build may change its lifetime.
fn note_prompt_owner(action: u32, widget: usize, world: usize, base_only: bool) {
    let by = if widget >= 0x1_0000 {
        Some(PROMPT_LIVES.lock().unwrap_or_else(|e| e.into_inner()).built_widget(action, widget))
    } else {
        let option_now = base_only && world < 0x1_0000 && crate::prompticons::option_tested_within(action, OPTION_FRAMES);
        PROMPT_LIVES.lock().unwrap_or_else(|e| e.into_inner()).built(action, world, base_only, option_now)
    };
    if let Some(by) = by
        && PROMPT_WORLD_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_WORLD_LINES_MAX
    {
        tracing::info!(
            action = format_args!("{action:#010x}"),
            world = format_args!("{world:#x}"),
            widget = format_args!("{widget:#x}"),
            by,
            "keymap: route by prompt (@shown): it lasts while its own signal holds, and ends for good when it stops"
        );
    }
}

/// Every mapper update (`crate::nativekbm`'s tick): reads the prompts' signals.
pub(crate) fn prompt_world_tick() {
    let mut lives = PROMPT_LIVES.lock().unwrap_or_else(|e| e.into_inner());
    if lives.active.is_empty() {
        return;
    }
    let stamp = |at: usize| {
        let mut raw = [0u8; 4];
        // SAFETY: a world prompt of the title's heap that its builder worked on,
        // read through `crate::memcheck`'s guarded copy (a page gone fails the read).
        unsafe { crate::memcheck::read_bytes(at + WORLD_STAMP, &mut raw) }.then(|| u32::from_le_bytes(raw))
    };
    for (action, why) in lives.tick(stamp, |a| crate::prompticons::option_tested_within(a, OPTION_FRAMES)) {
        if PROMPT_WORLD_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_WORLD_LINES_MAX {
            tracing::info!(
                action = format_args!("{action:#010x}"),
                why,
                frame = larp_gpu::frame::current(),
                "keymap: route by prompt (@shown): the prompt is gone; its key goes as itself again until the prompt is built again"
            );
        }
    }
}

/// A `@shown` prompt: its own signal decides ([`Life`]); without one, [`shown_while_built`] (the
/// common window, or the contexts it was built in). Gone by its own signal: gone wherever it was
/// built (13/12, family F5); on by its signal with contexts of its build: while they stay on too.
fn shown_by_life(life: Life, ago: u64, window: u64, built_in: &[u32], on: &[u32], on_for: &dyn Fn(u32) -> Option<u64>) -> bool {
    match life {
        Life::On if built_in.is_empty() => true,
        Life::Gone => false,
        _ => shown_while_built(ago, window, built_in, on, on_for),
    }
}

/// Whether the active prompt itself owns the key until its signal ends.
pub(crate) fn shown_route(action: u32) -> bool {
    PROMPT_SHOWN.lock().unwrap_or_else(|e| e.into_inner()).contains(&action)
}

/// [`prompt_shown_with`] / [`shown_while_built`] with `action`'s rule and the
/// contexts' times (`crate::contextprobe::context_on_for`).
fn prompt_shown(action: u32, ago: u64, on: &[u32]) -> bool {
    let on_for = &crate::contextprobe::context_on_for;
    if shown_route(action) {
        let built_in = PROMPT_BUILT_IN.lock().unwrap_or_else(|e| e.into_inner()).get(&action).cloned().unwrap_or_default();
        let life = PROMPT_LIVES.lock().unwrap_or_else(|e| e.into_inner()).life(action);
        return shown_by_life(life, ago, *PROMPT_WINDOW, &built_in, on, on_for);
    }
    let while_on = PROMPT_WHILE.lock().unwrap_or_else(|e| e.into_inner()).get(&action).cloned();
    prompt_shown_with(ago, prompt_window(action), while_on.as_deref(), on, on_for)
}

/// `action`'s rule lasts while a context is on (`@ctx=`, `@shown`).
fn prompt_while(action: u32) -> bool {
    PROMPT_WHILE.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&action)
        || shown_route(action)
}

fn prompt_route_of(action: u32) -> Route {
    Route { key: None, not: false, contexts: Vec::new(), prompt: Some(action), state: None }
}

// ---------------------------------------------------------------------------
// Routes by prompt: the prompts on screen.
// ---------------------------------------------------------------------------

/// A prompt counts as on screen when the title built it this recently (it
/// rebuilds a shown prompt many times a second: 0x47496305 "Arrombar" 11-29
/// times a second). `LARP_PROMPT_ROUTE_MS` changes it.
pub(crate) const PROMPT_WINDOW_US: u64 = 250_000;
static PROMPT_WINDOW: LazyLock<u64> = LazyLock::new(|| {
    std::env::var("LARP_PROMPT_ROUTE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(PROMPT_WINDOW_US, |ms| ms * 1000)
});
/// The actions with a route by prompt and the marker their prompt's text must have.
static PROMPT_RULES: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// When each of those actions' prompt (with the marker) was last built.
static PROMPTS_SEEN: LazyLock<Mutex<HashMap<u32, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The rules with a window of their own (column 16 `KEY:MARKER@MS`, µs).
static PROMPT_WINDOWS: LazyLock<Mutex<HashMap<u32, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The rules on screen while a context is on (column 16 `KEY:MARKER@ctx=HASH`).
static PROMPT_WHILE: LazyLock<Mutex<HashMap<u32, Vec<u32>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The rules on screen while the contexts they were built in stay on (`@shown`).
static PROMPT_SHOWN: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// The steady contexts (base ones left out) at each `@shown` prompt's last build.
static PROMPT_BUILT_IN: LazyLock<Mutex<HashMap<u32, Vec<u32>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The largest gap seen between two builds of each watched prompt while it
/// stayed on screen (gaps under 2 s), for sizing the windows; logged when it grows.
static PROMPT_GAP_MAX: LazyLock<Mutex<HashMap<u32, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static PROMPT_GAP_LINES: AtomicU32 = AtomicU32::new(0);
const PROMPT_GAP_LINES_MAX: u32 = 40;

/// How long after its last build `action`'s prompt still counts as on
/// screen: its rule's own window, else the common one.
pub(crate) fn prompt_window(action: u32) -> u64 {
    PROMPT_WINDOWS.lock().unwrap_or_else(|e| e.into_inner()).get(&action).copied().unwrap_or(*PROMPT_WINDOW)
}

fn now_us() -> u64 {
    static START: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
    u64::try_from(START.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Some action of the table has a route by prompt (`crate::promptroute`
/// then notes the prompts).
pub(crate) fn prompt_routes_wanted() -> bool {
    requested() && table().bindings.iter().any(|b| b.prompt_route.is_some())
}

/// Some binding of the table has a route by the player's state
/// (`crate::playerstate` then reads the state at each mapper update even
/// without `LARP_PLAYER_STATE_PROBE=1`, which is only its log).
pub(crate) fn state_routes_wanted() -> bool {
    requested() && table().bindings.iter().any(|b| b.route.as_ref().is_some_and(|r| r.state.is_some()))
}

/// The prompt builder gave this action's token: a watched action (cheap check first).
pub(crate) fn prompt_watched(action: u32) -> bool {
    PROMPT_RULES.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&action)
}

/// A text-only build reported by the diagnostic prompt probe.
#[cfg(any(test, feature = "probes"))]
pub(crate) fn note_prompt(action: u32, text: &str) {
    note_prompt_from(action, text, (0, 0));
}

/// Record the build and its owner together only when the rule's marker matches.
pub(crate) fn note_prompt_from(action: u32, text: &str, (widget, world): (usize, usize)) {
    let rule = PROMPT_RULES.lock().unwrap_or_else(|e| e.into_inner()).get(&action).cloned();
    let ok = rule.as_deref().is_some_and(|marker| marker_matches(marker, text));
    if !ok && rule.as_deref().is_some_and(|m| m.contains("PromptId=")) {
        // The rules by `PromptId=CTX_*` (data extracted by btb_100) are a
        // hypothesis: does the prompt's text keep the input tag with its
        // PromptId? The first texts of a watched action without the marker say.
        if PROMPT_MISS_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_MISS_LINES_MAX {
            tracing::info!(
                action = format_args!("{action:#010x}"),
                marker = rule.as_deref().unwrap_or(""),
                text,
                "keymap: route by prompt: a prompt of a watched action without the rule's marker in its text"
            );
        }
    }
    if ok {
        let now = now_us();
        if shown_route(action) {
            let built_in = build_contexts(&crate::contextprobe::steady_contexts().unwrap_or_default());
            note_prompt_owner(action, widget, world, built_in.is_empty());
            let before = PROMPT_BUILT_IN.lock().unwrap_or_else(|e| e.into_inner()).insert(action, built_in.clone());
            if before.as_ref() != Some(&built_in) && PROMPT_BUILT_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_BUILT_LINES_MAX {
                tracing::info!(
                    action = format_args!("{action:#010x}"),
                    built_in = %built_in.iter().map(|c| format!("{c:#010x}")).collect::<Vec<_>>().join(","),
                    "keymap: route by prompt (@shown): the prompt was built in these contexts; it counts as on screen while they all stay on"
                );
            }
        }
        let before = PROMPTS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(action, now);
        if let Some(gap) = before.map(|at| now.saturating_sub(at)).filter(|&g| g < 2_000_000) {
            let mut max = PROMPT_GAP_MAX.lock().unwrap_or_else(|e| e.into_inner());
            let largest = max.entry(action).or_insert(0);
            if gap > *largest {
                *largest = gap;
                if PROMPT_GAP_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_GAP_LINES_MAX {
                    tracing::info!(
                        action = format_args!("{action:#010x}"),
                        gap_ms = gap / 1000,
                        window_ms = prompt_window(action) / 1000,
                        "keymap: route by prompt: the largest gap so far between two builds of the prompt on screen"
                    );
                }
            }
        }
    }
}

static PROMPT_MISS_LINES: AtomicU32 = AtomicU32::new(0);
static PROMPT_BUILT_LINES: AtomicU32 = AtomicU32::new(0);
const PROMPT_BUILT_LINES_MAX: u32 = 40;
const PROMPT_MISS_LINES_MAX: u32 = 20;

/// A rule's marker is in the prompt's text: empty = any text; `A|B` = any of
/// them (the `PromptId=` rules: `CTX_AIM|CTX_GRIP|CTX_PROLO_AIM` all aim).
fn marker_matches(marker: &str, text: &str) -> bool {
    marker.is_empty() || marker.split('|').map(str::trim).any(|m| !m.is_empty() && text.contains(m))
}

/// The watched prompts and how long ago each was built (µs).
pub(crate) fn prompts_seen() -> Vec<(u32, u64)> {
    let now = now_us();
    PROMPTS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(&a, &at)| (a, now.saturating_sub(at))).collect()
}

/// The alias of `action`'s route by prompt while its prompt is on screen
/// (built within the window): the key that does the action now, for its
/// icon (`crate::prompticons`: the lockpick prompt's F in front of the R).
pub(crate) fn prompt_alias_on_screen(action: u32) -> Option<u32> {
    let seen = PROMPTS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).get(&action).copied()?;
    let on = crate::contextprobe::active_contexts().unwrap_or_else(|| crate::contextprobe::contexts_now(250_000));
    if !prompt_shown(action, now_us().saturating_sub(seen), &on) {
        return None;
    }
    ALIASES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, r, _)| r.prompt == Some(action)).map(|&(_, _, a)| a)
}

static PROMPT_ROUTE_LINES: AtomicU32 = AtomicU32::new(0);
const PROMPT_ROUTE_LINES_MAX: u32 = 40;

/// The aliases of a key with their routes, in the order given (the first
/// route that holds wins at a press).
pub(crate) fn aliases_of_key(key: u32) -> Vec<(u32, Route)> {
    ALIASES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(k, _, _)| *k == key)
        .map(|(_, r, a)| (*a, r.clone()))
        .collect()
}

/// The key an alias stands for.
pub(crate) fn alias_key(param: u32) -> Option<u32> {
    ALIASES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, _, a)| *a == param).map(|(k, _, _)| *k)
}

/// Some route has this key.
pub(crate) fn has_routes(key: u32) -> bool {
    ALIASES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(k, _, _)| *k == key)
}

/// [`route_param_with`] with the player's state now (`crate::playerstate`,
/// read at each mapper update when a state route exists).
pub(crate) fn route_param(key: u32, on: &[u32], prompts: &[(u32, u64)]) -> u32 {
    route_param_with(key, on, prompts, crate::input_state::player_bits())
}

static STATE_ROUTE_LINES: AtomicU32 = AtomicU32::new(0);
const STATE_ROUTE_LINES_MAX: u32 = 40;

/// The parameter a press of `key` goes to the mapper as: the alias of the
/// first of its state routes that holds with the contexts `on` and the
/// player's state `bits` (armed always aims, even with a prompt on
/// screen), else the alias of the only action of its routes by prompt with
/// a prompt on screen (`prompts`: action, µs since built; none or two: no
/// prompt route), else the alias of the first of its context routes that
/// holds with the contexts `on` (unless a context on top owns an action a
/// base context's `!` route keeps off: [`overlay_route`]), else the key.
pub(crate) fn route_param_with(key: u32, on: &[u32], prompts: &[(u32, u64)], bits: u32) -> u32 {
    let aliases = aliases_of_key(key);
    if let Some((alias, r)) = aliases.iter().find(|(_, r)| r.holds_state(on, bits)) {
        if STATE_ROUTE_LINES.fetch_add(1, Ordering::Relaxed) < STATE_ROUTE_LINES_MAX {
            tracing::info!(
                "route by state: key={} -> {alias:#x} ({}; state {})",
                key_name(key),
                r.text(),
                crate::input_state::bits_text(bits)
            );
        }
        return *alias;
    }
    let shown: Vec<(u32, u32, u64)> = aliases
        .iter()
        .filter_map(|(alias, r)| {
            let action = r.prompt?;
            prompts.iter().find(|&&(a, ago)| a == action && prompt_shown(action, ago, on)).map(|&(_, ago)| (*alias, action, ago))
        })
        .collect();
    // Two prompts of the key on screen, one of them a rule that lasts while
    // its context is on (the lock-on's "taunt" on F, built once, and a
    // lockpick's F rebuilt many times a second near a door): the lock-on is
    // the interaction on now, its rule wins.
    let lasting: Vec<(u32, u32, u64)> = shown.iter().copied().filter(|&(_, a, _)| prompt_while(a)).collect();
    let shown = if shown.len() >= 2 && lasting.len() == 1 { lasting } else { shown };
    let logs = || PROMPT_ROUTE_LINES.fetch_add(1, Ordering::Relaxed) < PROMPT_ROUTE_LINES_MAX;
    match shown.as_slice() {
        &[(alias, action, ago)] => {
            if logs() {
                tracing::info!(
                    "route by prompt: key={} -> action={} (prompt seen {} ms ago)",
                    key_name(key),
                    crate::actionnames::action_by_hash(action).map_or_else(|| format!("{action:#010x}"), str::to_owned),
                    ago / 1000
                );
            }
            return alias;
        }
        [_, _, ..] => {
            if logs() {
                tracing::info!(
                    "route by prompt: key={} -> the table's own (prompts of {} actions on screen: {})",
                    key_name(key),
                    shown.len(),
                    shown.iter().map(|(_, a, ago)| format!("{a:#010x} {} ms ago", ago / 1000)).collect::<Vec<_>>().join(", ")
                );
            }
        }
        [] => {}
    }
    let contexts: Vec<(u32, Route)> = aliases.into_iter().filter(|(_, r)| r.prompt.is_none() && r.state.is_none()).collect();
    let chosen = contexts.iter().find(|(_, r)| r.holds(on)).map_or(key, |(alias, _)| *alias);
    overlay_route(key, chosen, &contexts, on).unwrap_or(chosen)
}

static OVERLAY_ROUTE_LINES: AtomicU32 = AtomicU32::new(0);
const OVERLAY_ROUTE_LINES_MAX: u32 = 40;

/// A context on top wins over a route of the base (10/12, the partner's
/// menu in the car): the title asks for a context outside the group `MAIN`
/// (`crate::inputrules::is_main`: on foot, in a vehicle...) on top of the
/// base one, and that context owns an action whose route is `!` only of base
/// contexts (`INPUT_SWITCH_CHARACTER` on Q, `!579FFAC8`: "not the radio's
/// car"). The route fails only because of the base context under it, but
/// the action is live (the pad has it on RB, the radio on the d-pad; the
/// menu itself disallows the radio's `0xFCCCCBD8`) and the HUD draws its
/// key: the key goes to that alias. Only when the alias chosen by the
/// routes (`chosen`, or the key itself) carries no action of a context on
/// top, and only one such alias exists (two: the routes decide, as before).
/// A plain route (contexts named) is a choice of the table and is never
/// overridden (`INPUT_PING_SP` on the left button is only for the radar's
/// mode `3053AF51`, though aiming's `99143149` owns it too). Unrouted
/// bindings of the key are on every context alias, so they keep it.
fn overlay_route(key: u32, chosen: u32, contexts: &[(u32, Route)], on: &[u32]) -> Option<u32> {
    let tops: Vec<u32> = on.iter().copied().filter(|&c| !crate::inputrules::is_main(c)).collect();
    if tops.is_empty() {
        return None;
    }
    let owners = ROUTE_OWNERS.lock().unwrap_or_else(|e| e.into_inner());
    // (action, context on top that owns it) of an alias's routed actions.
    let owned = |alias: u32| -> Option<(u32, u32)> {
        let list = owners.get(&alias)?;
        tops.iter().find_map(|&c| list.iter().find(|(_, own)| own.contains(&c)).map(|&(a, _)| (a, c)))
    };
    if owned(chosen).is_some() {
        return None;
    }
    let base_only = |r: &Route| r.not && r.contexts.iter().all(|&c| crate::inputrules::is_main(c));
    let found: Vec<(u32, &Route, (u32, u32))> = contexts
        .iter()
        .filter(|(_, r)| base_only(r) && !r.holds(on))
        .filter_map(|(alias, r)| owned(*alias).map(|w| (*alias, r, w)))
        .collect();
    drop(owners);
    let &[(alias, route, (action, context))] = found.as_slice() else {
        return None;
    };
    if OVERLAY_ROUTE_LINES.fetch_add(1, Ordering::Relaxed) < OVERLAY_ROUTE_LINES_MAX {
        tracing::info!(
            "keymap: route by overlay: key={} -> {alias:#x} (route {} kept off only by a base context; {} is owned by {context:#010x}, on top) instead of {}",
            key_name(key),
            route.text(),
            crate::actionnames::action_by_hash(action).map_or_else(|| format!("{action:#010x}"), str::to_owned),
            key_name(chosen)
        );
    }
    Some(alias)
}

/// The routed parameter of a binding's key (`None`: the key goes as itself):
/// by prompt first, then by its route (context or state) if it is for that key.
pub(crate) fn routed_param(b: &Binding, key: u32) -> Option<u32> {
    prompt_param(b, key).or_else(|| b.route.as_ref().filter(|r| r.applies_to(key)).and_then(|r| alias_for(key, r)))
}

/// The parameter chosen at each key's press, for its release (as Esc's
/// route): a key held while the contexts change (into the car with Q held)
/// is released where it was pressed.
/// Cells: the 256 keys, then the buttons, then the wheel's two notches.
const ROUTE_CELLS: usize = 0x100 + (MOUSE_BUTTONS_END - MOUSE_FIRST) as usize + (MOUSE_WHEEL_END - MOUSE_WHEEL_FIRST) as usize;
pub(crate) struct RouteMemory([AtomicU32; ROUTE_CELLS]);

impl RouteMemory {
    pub(crate) const fn new() -> Self {
        Self([const { AtomicU32::new(0) }; ROUTE_CELLS])
    }

    /// The parameter of this press (chosen now, kept) or release (the kept
    /// one; the key if no press was seen) of `key` (a key, or a mouse button
    /// or a wheel notch after the 256 keys).
    pub(crate) fn param(&self, key: u32, pressed: bool, on: &[u32], prompts: &[(u32, u64)]) -> u32 {
        let index = match key {
            0..0x100 => key,
            MOUSE_FIRST..MOUSE_BUTTONS_END => 0x100 + (key - MOUSE_FIRST),
            MOUSE_WHEEL_FIRST..MOUSE_WHEEL_END => 0x100 + (MOUSE_BUTTONS_END - MOUSE_FIRST) + (key - MOUSE_WHEEL_FIRST),
            _ => return key,
        };
        let Some(cell) = usize::try_from(index).ok().and_then(|i| self.0.get(i)) else {
            return key;
        };
        if pressed {
            // A repeated key-down after a hold prompt closes still belongs
            // to the original press. Wheel notches are separate events.
            let held = cell.load(Ordering::Relaxed);
            if key < 0x100 && held != 0 {
                return held;
            }
            let p = route_param(key, on, prompts);
            cell.store(p, Ordering::Relaxed);
            p
        } else {
            match cell.swap(0, Ordering::Relaxed) {
                0 => key,
                p => p,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Names.
// ---------------------------------------------------------------------------

/// The key's name for files and logs (`KEY_SPACE`, `MOUSE_LEFT`).
pub fn key_name(param: u32) -> String {
    if param == KEY_ESC_GAME {
        return "KEY_ESC_GAME(0xe8)".to_owned();
    }
    if is_alias(param)
        && let Some((key, route)) = ALIASES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(_, _, a)| *a == param)
            .map(|(k, r, _)| (*k, r.clone()))
    {
        return format!("{}@{}({param:#x})", key_name(key), route.text());
    }
    inputnames::first_name(param).map_or_else(|| format!("{param:#x}"), str::to_owned)
}

/// A key from a name: `KEY_SPACE`, `SPACE`, `Space`, `MOUSE_LEFT`, `W`.
pub fn parse_key(name: &str) -> Option<u32> {
    let n = name.trim();
    if n.is_empty() {
        return None;
    }
    let p = inputnames::param_by_name(n).or_else(|| inputnames::param_by_name(&format!("KEY_{n}")))?;
    (p < 0x100 || (MOUSE_FIRST..MOUSE_END).contains(&p)).then_some(p)
}

/// The keys a binding can take (the remapping screen's list).
pub fn bindable_keys() -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = (0u32..0x100)
        .chain(MOUSE_FIRST..MOUSE_END)
        .filter(|&p| p != KEY_ESC_GAME && !is_alias(p))
        .filter_map(|p| inputnames::first_name(p).map(|n| (p, n.to_owned())))
        .collect();
    out.dedup_by_key(|(p, _)| *p);
    out
}

// ---------------------------------------------------------------------------
// The default table and the user's file.
// ---------------------------------------------------------------------------

fn parse_default(text: &str) -> (Vec<Binding>, Vec<String>) {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 8 {
            bad.push(format!("line {}: {} columns", n + 1, f.len()));
            continue;
        }
        let id = f[1].trim();
        let (action, dir) = match id.split_once(':') {
            Some((a, "UP")) => (a, Dir::Up),
            Some((a, "DOWN")) => (a, Dir::Down),
            Some((a, "LEFT")) => (a, Dir::Left),
            Some((a, "RIGHT")) => (a, Dir::Right),
            Some(_) => {
                bad.push(format!("line {}: id {id}", n + 1));
                continue;
            }
            None => (id, Dir::Button),
        };
        let action_hash = match action.strip_prefix("0x") {
            Some(hex) => match u32::from_str_radix(hex, 16) {
                Ok(h) => h,
                Err(_) => {
                    bad.push(format!("line {}: hash {action}", n + 1));
                    continue;
                }
            },
            None => joaat(action),
        };
        let pad = f[5].trim().to_owned();
        let (axis, default_flags) = match pad.split_once('/') {
            Some((a, fl)) => (inputnames::param_by_name(a).unwrap_or(0), fl.parse::<u8>().unwrap_or(2)),
            None => (0, 0),
        };
        if dir != Dir::Button && !(0x3010..=0x3013).contains(&axis) {
            bad.push(format!("line {}: {id} has no stick ({pad})", n + 1));
            continue;
        }
        let mut key = |s: &str| -> Option<u32> {
            let s = s.trim();
            if s.is_empty() {
                return None;
            }
            let k = parse_key(s);
            if k.is_none() {
                bad.push(format!("line {}: key {s}", n + 1));
            }
            k
        };
        let defaults = [key(f[2]), key(f[3])];
        out.push(Binding {
            group: f[0].trim().to_owned(),
            id: id.to_owned(),
            action: action.to_owned(),
            action_hash,
            dir,
            axis: if dir == Dir::Button { 0 } else { axis },
            default_flags,
            pad,
            contexts: f[6].split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            origin: f[4].trim().to_owned(),
            note: f[7].trim().to_owned(),
            pcref_like: f.get(8).is_some_and(|v| {
                let v = v.trim();
                v == "1" || (!v.is_empty() && v.bytes().all(|c| c == b'r' || c == b'b'))
            }),
            key_from: f.get(8).map_or([b'0'; 2], |v| {
                let v = v.trim().as_bytes();
                if v == b"1" {
                    [b'r'; 2]
                } else {
                    [v.first().copied().unwrap_or(b'0'), v.get(1).copied().unwrap_or(b'0')]
                }
            }),
            own_contexts: f
                .get(9)
                .map(|v| v.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect())
                .unwrap_or_default(),
            prompt_name: f.get(11).map(|v| v.trim().to_owned()).unwrap_or_default(),
            label: f.get(12).map(|v| v.trim().to_owned()).unwrap_or_default(),
            sources: f
                .get(10)
                .map(|v| v.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect())
                .unwrap_or_default(),
            buttons: f
                .get(13)
                .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
                .unwrap_or_default(),
            route: f.get(14).and_then(|v| Route::parse(v)),
            prompt_route: f.get(15).and_then(|v| {
                let (key, marker) = v.trim().split_once(':')?;
                Some((parse_key(key.strip_prefix('+').unwrap_or(key))?, marker.trim().to_owned()))
            }),
            prompt_shared: f.get(15).is_some_and(|v| v.trim().starts_with('+')),
            defaults,
            keys: defaults,
        });
    }
    (out, bad)
}

/// Where the user's file is: `LARP_KEYMAP_FILE`, else `keymappings.xml` in
/// the larp folder (the one above `bin\`, where `controls.ini` goes).
fn user_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("LARP_KEYMAP_FILE") {
        let p = p.trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?.parent()?;
    Some(root.join("keymappings.xml"))
}

/// The `<Item key="...">` entries of a `CustomMappings` file: id -> two slots.
fn parse_user(text: &str) -> Result<Vec<(String, [Option<String>; 2])>, String> {
    /// The tags and texts of the file (no entities, no comments: what a `CustomMappings` file holds).
    #[derive(Debug, PartialEq)]
    enum Tok {
        Open(String, Option<String>),
        Empty(String),
        Close(String),
        Text(String),
    }
    let mut toks = Vec::new();
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        let txt = rest[..lt].trim();
        if !txt.is_empty() {
            toks.push(Tok::Text(txt.to_owned()));
        }
        let gt = rest[lt..].find('>').ok_or("unterminated tag")? + lt;
        let tag = rest[lt + 1..gt].trim();
        rest = &rest[gt + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            toks.push(Tok::Close(name.trim().to_owned()));
            continue;
        }
        let (body, empty) = match tag.strip_suffix('/') {
            Some(b) => (b.trim(), true),
            None => (tag, false),
        };
        let name = body.split_whitespace().next().unwrap_or("").to_owned();
        let key = body
            .find("key=\"")
            .and_then(|at| body[at + 5..].split('"').next())
            .map(str::to_owned);
        toks.push(if empty { Tok::Empty(name) } else { Tok::Open(name, key) });
    }
    let start = toks
        .iter()
        .position(|t| matches!(t, Tok::Open(n, _) | Tok::Empty(n) if n == "Actions"))
        .ok_or("no <Actions>")?;
    if matches!(toks[start], Tok::Empty(_)) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut i = start + 1;
    let item = |t: Option<&Tok>| matches!(t, Some(Tok::Open(n, None)) if n == "Item");
    let close = |t: Option<&Tok>| matches!(t, Some(Tok::Close(n)) if n == "Item");
    while let Some(tok) = toks.get(i) {
        let id = match tok {
            Tok::Close(n) if n == "Actions" => break,
            Tok::Open(n, Some(key)) if n == "Item" => key.clone(),
            other => return Err(format!("unexpected {other:?} in <Actions>")),
        };
        i += 1;
        let mut slots: [Option<String>; 2] = [None, None];
        for slot in &mut slots {
            match toks.get(i) {
                Some(Tok::Empty(n)) if n == "Item" => i += 1,
                t if item(t) => {
                    i += 1;
                    // `<Item>KEY</Item>` entries; the first is the key (more = a chord).
                    while item(toks.get(i)) {
                        if let (Some(Tok::Text(k)), true) = (toks.get(i + 1), close(toks.get(i + 2))) {
                            if slot.is_none() {
                                *slot = Some(k.clone());
                            }
                            i += 3;
                        } else {
                            return Err(format!("{id}: a key is not <Item>KEY</Item>"));
                        }
                    }
                    if !close(toks.get(i)) {
                        return Err(format!("{id}: slot not closed"));
                    }
                    i += 1;
                }
                other => return Err(format!("{id}: slot is {other:?}")),
            }
        }
        if !close(toks.get(i)) {
            return Err(format!("{id}: not two slots"));
        }
        i += 1;
        out.push((id, slots));
    }
    Ok(out)
}

fn render_user(bindings: &[Binding]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\r\n<CustomMappings>\r\n");
    let diffs: Vec<&Binding> = bindings.iter().filter(|b| b.differs()).collect();
    if diffs.is_empty() {
        s.push_str("  <Actions />\r\n");
    } else {
        s.push_str("  <Actions>\r\n");
        for b in diffs {
            s.push_str(&format!("    <Item key=\"{}\">\r\n", b.id));
            for k in b.keys {
                match k {
                    Some(k) => s.push_str(&format!("      <Item>\r\n        <Item>{}</Item>\r\n      </Item>\r\n", key_name(k))),
                    None => s.push_str("      <Item />\r\n"),
                }
            }
            s.push_str("    </Item>\r\n");
        }
        s.push_str("  </Actions>\r\n");
    }
    s.push_str("</CustomMappings>\r\n");
    s
}

/// The user's entries (`parse_user`) into the bindings, by id: the keys
/// only (where each key comes from is the table's, see [`from_of`]). The
/// count used and the ids the table does not have.
fn apply_user(
    bindings: &mut [Binding],
    by_id: &HashMap<String, usize>,
    entries: Vec<(String, [Option<String>; 2])>,
) -> (usize, Vec<String>) {
    let mut used = 0usize;
    let mut unknown = Vec::new();
    for (id, slots) in entries {
        let Some(&i) = by_id.get(&id) else {
            unknown.push(id);
            continue;
        };
        bindings[i].keys = slots.map(|s| s.and_then(|n| parse_key(&n)));
        used += 1;
    }
    (used, unknown)
}

fn load() -> Table {
    let (bindings, bad) = parse_default(DEFAULT_TSV);
    if !bad.is_empty() {
        tracing::warn!(count = bad.len(), first = %bad.iter().take(6).cloned().collect::<Vec<_>>().join("; "), "keymap: lines of the default table not used");
    }
    let by_id: HashMap<String, usize> = bindings.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
    let mut t = Table {
        mapped: vec![false; bindings.len()],
        bindings,
        by_id,
        path: user_path(),
    };
    let with_keys = t.bindings.iter().filter(|b| b.keys.iter().any(Option::is_some)).count();
    let mut origins: HashMap<&str, usize> = HashMap::new();
    for b in &t.bindings {
        *origins.entry(b.origin.as_str()).or_default() += 1;
    }
    let mut origins: Vec<String> = origins.into_iter().map(|(o, n)| format!("{o}={n}")).collect();
    origins.sort();
    tracing::info!(
        bindings = t.bindings.len(),
        with_keys,
        origins = %origins.join(","),
        "keymap: default table (keymap_default.tsv: the default PC layout keys by action, the title's choices, sticks, pad roles)"
    );
    if let Some(path) = t.path.clone() {
        match std::fs::read_to_string(&path) {
            Ok(text) => match parse_user(text.trim_start_matches('\u{feff}')) {
                Ok(entries) => {
                    let (used, unknown) = apply_user(&mut t.bindings, &t.by_id, entries);
                    tracing::info!(
                        path = %path.display(),
                        differences = used,
                        unknown = %unknown.join(","),
                        "keymap: user key mappings read (only what differs from the table)"
                    );
                }
                Err(why) => tracing::warn!(path = %path.display(), why, "keymap: the user key mappings file is not as the default PC layout's CustomMappings: not used"),
            },
            Err(_) => tracing::info!(path = %path.display(), "keymap: no user key mappings file (the table as is)"),
        }
    }
    register_routes(&t.bindings);
    let c = conflicts_of(&t.bindings);
    {
        tracing::info!(
            real_conflicts = c.len(),
            sample = %c.iter().take(12).map(|c| format!("{} {} x {} ({})", c.key, c.first, c.second, c.group)).collect::<Vec<_>>().join("; "),
            "keymap: REAL conflicts (keys on two actions a context of the title has together, different pad buttons, not the default PC layout's own sharing; 0 with the table as is)"
        );
    }
    log_native_candidates(&t.bindings);
    t
}

// ---------------------------------------------------------------------------
// The API for the remapping screen.
// ---------------------------------------------------------------------------

/// The bindings, in the table's order (group by group).
pub fn bindings() -> Vec<Binding> {
    table().bindings.clone()
}

/// The bindings with the keys the mapper has ([`note_in_mapper`]), not the
/// ones edited since (`set_key` takes effect with [`apply`]); before any
/// injection, the table's (with the user's file). What the prompts show
/// (`crate::prompticons`) and where Esc goes (`crate::contextprobe`) follow
/// the mapper.
pub(crate) fn bindings_in_mapper() -> Vec<Binding> {
    let t = table();
    let m = IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner());
    with_keys_of(&t.bindings, &m)
}

/// `bindings` with the keys of `in_mapper` where it has the id.
fn with_keys_of(bindings: &[Binding], in_mapper: &HashMap<String, [Option<u32>; 2]>) -> Vec<Binding> {
    bindings
        .iter()
        .map(|b| {
            let mut b = b.clone();
            if let Some(keys) = in_mapper.get(&b.id) {
                b.keys = *keys;
            }
            b
        })
        .collect()
}

/// Puts `key` (`None`: none) in `slot` (0 or 1) of binding `id`. Takes
/// effect with [`apply`]; kept with [`save`].
pub fn set_key(id: &str, slot: usize, key: Option<u32>) -> Result<(), String> {
    if slot > 1 {
        return Err(format!("slot {slot}: 0 or 1"));
    }
    if let Some(k) = key
        && !(k < 0x100 && k != KEY_ESC_GAME && !is_alias(k) || (MOUSE_FIRST..MOUSE_END).contains(&k))
    {
        return Err(format!("{k:#x} is not a key or a mouse button"));
    }
    let mut t = table();
    let i = *t.by_id.get(id).ok_or_else(|| format!("no binding {id}"))?;
    if let Some(k) = key
        && reserved_key(k)
        && t.bindings[i].defaults[slot] != Some(k)
    {
        return Err(format!("{} cannot be a binding's key (the key page's clear and default keys)", key_name(k)));
    }
    t.bindings[i].keys[slot] = key;
    tracing::debug!(id, slot, key = %key.map_or_else(|| "none".to_owned(), key_name), "keymap: key changed (apply() puts it in the mapper)");
    Ok(())
}

/// Backspace and Delete: the key page's "default" and "clear" keys, also
/// while it waits for a key, so they are not given to a binding (a binding
/// keeps them only where the table has them).
pub fn reserved_key(k: u32) -> bool {
    matches!(k, 0x08 | 0x2e)
}

/// Back to the table's keys for `id`.
pub fn reset(id: &str) -> Result<(), String> {
    let mut t = table();
    let i = *t.by_id.get(id).ok_or_else(|| format!("no binding {id}"))?;
    t.bindings[i].keys = t.bindings[i].defaults;
    Ok(())
}

/// Every binding back to the table's keys.
pub fn reset_all() {
    for b in &mut table().bindings {
        b.keys = b.defaults;
    }
}

/// Not a player's action (scripts read the raw pad; minigames, replay,
/// multiplayer, touch, creator have contexts of their own).
fn not_player(name: &str) -> bool {
    [
        "SCRIPT", "REPLAY", "DEBUG", "_MP_", "MULTIPLAYER", "CREATOR", "TOUCH", "SPECTATE", "CHEAT", "DEPRECATED",
        "MINIGAME_", "HORSE", "CAMP_", "BENCHMARK", "LEADERBOARD", "SOCIAL_CLUB", "PUSH_TO_TALK", "TEXT_CHAT",
        "ENDSCREEN", "CELLPHONE_CAMERA",
    ]
    .iter()
    .any(|w| name.contains(w))
}

/// The vehicle kind of a `INPUT_VEH_*` action (`""` = any vehicle), `None`
/// for the rest.
fn vehicle_kind(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("INPUT_VEH_")?;
    let kind = rest.split('_').next().unwrap_or("");
    Some(
        if ["CAR", "BOAT", "FLY", "PUSHBIKE", "SUB", "DRAFT", "HANDCART", "BIKE", "PASSENGER", "HELI", "PLANE"].contains(&kind) {
            kind
        } else {
            ""
        },
    )
}

/// The way a menu's list scroll goes (`UP`/`DOWN`), for the bindings that
/// scroll a menu's list or text: the wheel is on both, as the default PC layout scrolls
/// its menus by the wheel.
fn menu_scroll(id: &str) -> Option<&'static str> {
    match id {
        "INPUT_GAME_MENU_RIGHT_AXIS_Y:UP"
        | "INPUT_GAME_MENU_SCROLL_FORWARD"
        | "INPUT_FRONTEND_RIGHT_AXIS_Y:UP"
        | "INPUT_HUD_QUICK_SELECT_STICK_UP" => Some("UP"),
        "INPUT_GAME_MENU_RIGHT_AXIS_Y:DOWN"
        | "INPUT_GAME_MENU_SCROLL_BACKWARD"
        | "INPUT_FRONTEND_RIGHT_AXIS_Y:DOWN"
        | "INPUT_HUD_QUICK_SELECT_STICK_DOWN" => Some("DOWN"),
        _ => None,
    }
}

/// The sets of the title's contexts MEASURED on together (the slots' tops,
/// read from the logs of test runs): hashes per line, before the first tab.
const MEASURED_TSV: &str = include_str!("keymap_contexts.tsv");

fn measured_sets() -> &'static [Vec<u32>] {
    static SETS: std::sync::LazyLock<Vec<Vec<u32>>> = std::sync::LazyLock::new(|| {
        MEASURED_TSV
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                l.split('\t')
                    .next()
                    .unwrap_or("")
                    .split(',')
                    .filter_map(|h| u32::from_str_radix(h.trim(), 16).ok())
                    .collect()
            })
            .collect()
    });
    &SETS
}

/// The pairs of actions MEASURED on together (`keymap_pairs.tsv`, read from
/// test-run logs: one key's press gave both
/// `just_pressed` in the same frame): the direct proof, also where the
/// contexts on top do not show it (OnFoot inherits entering and the melee
/// attack from its children).
const PAIRS_TSV: &str = include_str!("keymap_pairs.tsv");

fn measured_pairs() -> &'static HashSet<(u32, u32)> {
    static PAIRS: std::sync::LazyLock<HashSet<(u32, u32)>> = std::sync::LazyLock::new(|| {
        PAIRS_TSV
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut f = l.split('\t');
                let a = u32::from_str_radix(f.next()?.trim(), 16).ok()?;
                let b = u32::from_str_radix(f.next()?.trim(), 16).ok()?;
                Some(if a < b { (a, b) } else { (b, a) })
            })
            .collect()
    });
    &PAIRS
}

/// Where `key` comes from in a binding: the `key_from` of the table's slot
/// that has it, so only while the binding has that key as the table gives
/// it (column 9 tells where the TABLE's keys of the action come from). A
/// key the user put there (`set_key`, `keymappings.xml`) comes from no
/// layout (`0`), whatever slot it is in: the slot's origin was its old key's.
fn from_of(b: &Binding, key: u32) -> u8 {
    if !b.keys.contains(&Some(key)) {
        return b'0';
    }
    b.defaults.iter().position(|&k| k == Some(key)).map_or(b'0', |i| b.key_from[i])
}

/// Whether two bindings are on AT THE SAME TIME: a context of the title both have as
/// their own, or one own context of each in a set measured on together.
/// Inheritance without a measurement does not count (planes, bikes,
/// parachute: to be measured).
fn on_together(a: &Binding, b: &Binding) -> bool {
    let pair = if a.action_hash < b.action_hash { (a.action_hash, b.action_hash) } else { (b.action_hash, a.action_hash) };
    if measured_pairs().contains(&pair) {
        return true;
    }
    if a.own_contexts.iter().any(|c| b.own_contexts.contains(c)) {
        return true;
    }
    measured_sets()
        .iter()
        .any(|set| a.own_contexts.iter().any(|c| set.contains(c)) && b.own_contexts.iter().any(|c| set.contains(c)))
}

/// Why two bindings on the same key are never on together (`None`: a real
/// conflict).
fn apparent(a: &Binding, b: &Binding, key: u32) -> Option<&'static str> {
    if let Some(why) = same_pad_button(a, b) {
        return Some(why);
    }
    if !on_together(a, b) {
        return Some("never on at the same time (own contexts, measured sets)");
    }
    apparent_together(a, b, key)
}

/// The two bindings are the same pad button (`None`: different buttons).
fn same_pad_button(a: &Binding, b: &Binding) -> Option<&'static str> {
    let pad = |x: &Binding| x.pad.split('/').next().unwrap_or("").to_owned();
    let (pa, pb) = (pad(a), pad(b));
    if !pa.is_empty() && pa == pb && a.sources.iter().any(|s| b.sources.contains(s)) {
        return Some("same pad button (the same named source of the pad)");
    }
    // The same digital button among the sources: the
    // pad fires both (LB: `TAB_LEFT` and `TAB_LEFT_ALT`), the key mirrors it.
    if a.buttons.iter().any(|x| b.buttons.contains(x)) {
        return Some("same pad button (a digital button both actions' sources have)");
    }
    None
}

/// The reasons of [`apparent`] for two bindings that are on together.
fn apparent_together(a: &Binding, b: &Binding, key: u32) -> Option<&'static str> {
    let pad = |x: &Binding| x.pad.split('/').next().unwrap_or("").to_owned();
    let (pa, pb) = (pad(a), pad(b));
    if menu_scroll(&a.id).is_some() && menu_scroll(&a.id) == menu_scroll(&b.id) {
        return Some("the same menu scroll, same way (the wheel scrolls the list, as the default PC layout)");
    }
    match (vehicle_kind(&a.action), vehicle_kind(&b.action)) {
        (Some(x), Some(y)) if (!x.is_empty() || !y.is_empty()) && x != y => return Some("other vehicle kinds"),
        _ => {}
    }
    // 09/12 (context review of the data extracted by btb_100): a per-context exemption (two
    // MINIGAME_ actions of one own context = real) was tried; it fails the default table on the
    // fishing's two sticks on W/A/S/D (LEFT_AXIS_* x RIGHT_AXIS_*, MinigameFishing E12BDD1B), which the
    // shared CTX_REEL rule leaves on the keys without the prompt. The name exemption stays.
    if a.action.contains("SCRIPTED_FLY") || b.action.contains("SCRIPTED_FLY") || not_player(&a.action) || not_player(&b.action) {
        return Some("script or minigame action");
    }
    // Sharing a key is proven only by the game the key comes from in BOTH.
    let (fa, fb) = (from_of(a, key), from_of(b, key));
    if matches!(fa, b'r' | b'b') && matches!(fb, b'r' | b'b') {
        return Some("The default PC layout has both on the key");
    }
    if matches!(fa, b'g' | b'b') && matches!(fb, b'g' | b'b') {
        return Some("the classic PC layout has both on the key");
    }
    let stick = |p: &str| p == "PAD_LX" || p == "PAD_LY";
    let trigger = |p: &str| p == "PAD_R2" || p == "PAD_L2";
    if (stick(&pa) && trigger(&pb)) || (stick(&pb) && trigger(&pa)) {
        return Some("walking stick and a trigger (W walks and accelerates, as on the classic PC layout)");
    }
    if (pa == "PAD_LX" || pa == "PAD_LY") && (pb == "PAD_LX" || pb == "PAD_LY") {
        return Some("the same way of the left stick (the pad moves both)");
    }
    if a.action.starts_with("0x") && b.action.starts_with("0x") && a.origin == "role" && b.origin == "role" {
        return Some("both by the pad button's role");
    }
    None
}

/// The classic PC layout: E is the
/// car's horn and "interact" on foot (the actions that had E before that
/// layout, out of the vehicles): never a conflict between the two.
fn horn_and_interact(a: &Binding, b: &Binding, key: u32) -> bool {
    const KEY_E: u32 = 0x45;
    let interact = |x: &Binding| x.origin != "classic" && !x.action.starts_with("INPUT_VEH_") && x.group != "InVehicle";
    key == KEY_E && ((a.action == "INPUT_VEH_HORN" && interact(b)) || (b.action == "INPUT_VEH_HORN" && interact(a)))
}

// ---------------------------------------------------------------------------
// The native "on together" rule: LOG ONLY.
// ---------------------------------------------------------------------------

/// The title's input contexts as a tree (`keymap_context_tree.tsv`: context,
/// type, children, own = Actions - Disallowed, disallowed, allowed; only the
/// table's actions). The hierarchy was cross-checked with data extracted by
/// btb_100 (508 contexts, 693 parent-child links, 0 differences). Read only
/// for the log of [`native_candidates`]: the conflict test and the mapper
/// keep [`on_together`].
const CONTEXT_TREE_TSV: &str = include_str!("keymap_context_tree.tsv");

/// One context of the tree.
struct ContextNode {
    children: Vec<u32>,
    own: Vec<u32>,
    disallowed: Vec<u32>,
}

fn context_tree() -> &'static HashMap<u32, ContextNode> {
    static TREE: LazyLock<HashMap<u32, ContextNode>> = LazyLock::new(|| {
        let list = |v: Option<&str>| -> Vec<u32> {
            v.unwrap_or("").split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).collect()
        };
        CONTEXT_TREE_TSV
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let hash = u32::from_str_radix(f.first()?.trim(), 16).ok()?;
                Some((hash, ContextNode { children: list(f.get(2).copied()), own: list(f.get(3).copied()), disallowed: list(f.get(4).copied()) }))
            })
            .collect()
    });
    &TREE
}

/// Per action, the contexts whose effective actions have it:
/// `eff(c) = own(c) + eff(children of c) - disallowed(c)` (RE\tang\revisao-contextos.md 2.1:
/// it explains all 344 measured pairs; `Allowed` is not a white list).
fn native_contexts_of() -> &'static HashMap<u32, Vec<u32>> {
    static OF: LazyLock<HashMap<u32, Vec<u32>>> = LazyLock::new(|| {
        fn eff(c: u32, tree: &HashMap<u32, ContextNode>, memo: &mut HashMap<u32, HashSet<u32>>, path: &mut Vec<u32>) -> HashSet<u32> {
            if let Some(s) = memo.get(&c) {
                return s.clone();
            }
            let Some(node) = tree.get(&c) else { return HashSet::new() };
            if path.contains(&c) {
                return HashSet::new();
            }
            path.push(c);
            let mut s: HashSet<u32> = node.own.iter().copied().collect();
            for &ch in &node.children {
                s.extend(eff(ch, tree, memo, path));
            }
            for d in &node.disallowed {
                s.remove(d);
            }
            path.pop();
            memo.insert(c, s.clone());
            s
        }
        let tree = context_tree();
        let mut memo = HashMap::new();
        let mut out: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut contexts: Vec<u32> = tree.keys().copied().collect();
        contexts.sort_unstable();
        for c in contexts {
            for a in eff(c, tree, &mut memo, &mut Vec::new()) {
                out.entry(a).or_default().push(c);
            }
        }
        out
    });
    &OF
}

/// A context of the tree in which both actions are effective (`None`: none).
fn native_together(a: u32, b: u32) -> Option<u32> {
    let of = native_contexts_of();
    let (ca, cb) = (of.get(&a)?, of.get(&b)?);
    ca.iter().find(|c| cb.contains(c)).copied()
}

/// Candidate conflicts by the native rule: pairs on the same key (as it
/// reaches the mapper, with the routes) that the table's rule calls "never
/// on at the same time" but the tree has effective in one context, with no
/// other reason of [`apparent`]. A list to triage in the game, not a rule.
fn native_candidates(bindings: &[Binding]) -> Vec<(String, String, String, u32)> {
    register_routes(bindings);
    let mut by_key: HashMap<u32, Vec<&Binding>> = HashMap::new();
    for b in bindings {
        for &k in &b.keys {
            for p in slot_params(b, k, true) {
                by_key.entry(p).or_default().push(b);
            }
        }
    }
    let mut keys: Vec<u32> = by_key.keys().copied().collect();
    keys.sort_unstable();
    let mut out = Vec::new();
    for k in keys {
        let list = &by_key[&k];
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                let physical = if k == KEY_ESC_GAME { KEY_ESCAPE } else { alias_key(k).unwrap_or(k) };
                if k == KEY_ESC_GAME
                    || a.action_hash == b.action_hash
                    || same_pad_button(a, b).is_some()
                    || on_together(a, b)
                    || horn_and_interact(a, b, physical)
                {
                    continue;
                }
                let Some(c) = native_together(a.action_hash, b.action_hash) else { continue };
                if apparent_together(a, b, physical).is_none() {
                    out.push((key_name(k), a.id.clone(), b.id.clone(), c));
                }
            }
        }
    }
    out
}

/// `LARP_KEYMAP_NATIVE_CONFLICTS=1`: logs [`native_candidates`] once, at the
/// table's load (each pair with the context of the tree that has both).
fn log_native_candidates(bindings: &[Binding]) {
    if !std::env::var("LARP_KEYMAP_NATIVE_CONFLICTS").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    let list = native_candidates(bindings);
    tracing::info!(
        candidates = list.len(),
        contexts = context_tree().len(),
        "keymap: native rule (log only, LARP_KEYMAP_NATIVE_CONFLICTS): pairs on one key the table calls never on together but the title's context tree (hierarchy, Disallowed as a block; cross-checked with data extracted by btb_100) has in one context; the conflict test and the mapper are unchanged"
    );
    for (key, a, b, c) in list.iter().take(2000) {
        tracing::info!("keymap: native candidate: {key} {a} x {b} (both in context {c:08X})");
    }
}

fn conflicts_of(bindings: &[Binding]) -> Vec<Conflict> {
    // By the key as it reaches the mapper (Esc of the game and of the menus
    // differ; a routed key: by its aliases, the unrouted bindings on all).
    register_routes(bindings);
    let mut by_key: HashMap<u32, Vec<&Binding>> = HashMap::new();
    for b in bindings {
        for &k in &b.keys {
            for p in slot_params(b, k, true) {
                by_key.entry(p).or_default().push(b);
            }
        }
    }
    let mut out = Vec::new();
    let mut keys: Vec<u32> = by_key.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        let list = &by_key[&k];
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                // Esc of the game: every binding there opens the pause.
                let physical = if k == KEY_ESC_GAME { KEY_ESCAPE } else { alias_key(k).unwrap_or(k) };
                if k == KEY_ESC_GAME
                    || a.action_hash == b.action_hash
                    || apparent(a, b, physical).is_some()
                    || horn_and_interact(a, b, physical)
                    || mirror_pairs_as_its_twin(list, a, b, physical)
                {
                    continue;
                }
                out.push(Conflict {
                    key: key_name(k),
                    first: a.id.clone(),
                    second: b.id.clone(),
                    group: a.group.clone(),
                });
            }
        }
    }
    out
}

/// A pad mirror (origin `mirror`: an action without a name given the key of the named action on its
/// pad source) pairs with what its twin pairs with: the twin is a named binding on the same key and
/// the same pad button (the pad presses both with one button), and the twin and the other binding
/// are apparent on the key (the reference layout's pair, a stick's way...). 13/12, family F4: the
/// hunter arcade's RT 0x17DA4117 on the left button, twin INPUT_CONTEXT_RT, against
/// INPUT_CONTEXT_ACTION (both `r`).
fn mirror_pairs_as_its_twin(on_key: &[&Binding], a: &Binding, b: &Binding, key: u32) -> bool {
    let twin_of = |m: &Binding| {
        on_key
            .iter()
            .copied()
            .find(|t| t.origin != "mirror" && t.action_hash != m.action_hash && same_pad_button(m, t).is_some())
    };
    let check = |m: &Binding, other: &Binding| {
        m.origin == "mirror" && twin_of(m).is_some_and(|t| t.action_hash != other.action_hash && apparent(t, other, key).is_some())
    };
    check(a, b) || check(b, a)
}

/// Real conflicts: keys on two bindings of different actions and pad
/// buttons that a context of the title has together, with none of the
/// reasons of [`apparent`].
pub fn conflicts() -> Vec<Conflict> {
    conflicts_of(&table().bindings)
}

/// Writes the user's file (only what differs; `.new` then renamed).
pub fn save() -> Result<PathBuf, String> {
    let t = table();
    let path = t.path.clone().ok_or("no place for keymappings.xml")?;
    let text = render_user(&t.bindings);
    drop(t);
    let tmp = path.with_extension("xml.new");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    tracing::info!(path = %path.display(), "keymap: user key mappings written (only what differs)");
    Ok(path)
}

/// Asks for the title's compile of its control data (in the mapper's next
/// update), which puts the keys in use into the mapper. `false`: the
/// keymap is not live (nothing to do).
pub fn apply() -> bool {
    if !*ON {
        return false;
    }
    let changed = {
        let t = table();
        let before = IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner());
        changed_since(&before, &t.bindings)
    };
    let Some(again) = queue_compile(changed) else {
        tracing::info!(
            "keymap: apply: the mapper has these keys already (0 bindings differ): no compile asked (a compile already asked stays asked)"
        );
        return true;
    };
    tracing::info!(
        changed,
        already_queued = again,
        "keymap: apply queued: {changed} bindings differ from what the mapper has; compiled at the start of the mapper's next update, under its lock, before the title's update rebuilds the action bindings"
    );
    true
}

/// [`apply`]'s step once the bindings that differ from the mapper are
/// counted: none, no compile asked (`None`; the plan would be the mapper's
/// own keys, and a compile rebuilds every action binding of the title);
/// else the compile asked, `Some(already asked)`.
fn queue_compile(changed: usize) -> Option<bool> {
    QUEUED_CHANGES.store(u32::try_from(changed).unwrap_or(u32::MAX), Ordering::Relaxed);
    (changed != 0).then(|| RECOMPILE.swap(true, Ordering::AcqRel))
}

// ---------------------------------------------------------------------------
// What `crate::menumappings` puts in the resolver.
// ---------------------------------------------------------------------------

/// One slot of ours: its named source and compiled source, the parameter
/// and the flags.
pub(crate) struct Slot {
    pub named: u32,
    pub source: u32,
    pub param: u32,
    pub flags: u8,
}

/// What goes in: the slots (named + compiled sources) and the mappings.
pub(crate) struct Plan {
    pub slots: Vec<Slot>,
    /// `{action, sequence, source}`, with the binding's index.
    pub mappings: Vec<(u32, u32, u32, usize)>,
    /// Per group: slots with a key, a sample.
    pub groups: Vec<(String, usize, String)>,
    pub with_key: usize,
    pub stick_flags_from_title: usize,
    pub esc_game: usize,
    /// The sign check of the sticks: `binding: pad flags -> key flags -> value`.
    pub stick_check: Vec<String>,
    /// Rows of the pad mirror (origin `mirror`) left out: no pad pair in the active resolver.
    pub mirror_without_pad: usize,
    /// The keys of every binding this plan was made from, by id: what the
    /// mapper has once the plan is in ([`note_in_mapper`]).
    pub keys: Vec<(String, [Option<u32>; 2])>,
}

pub(crate) fn named_key(id: &str, slot: usize) -> u32 {
    joaat(&format!("larp_kn_{id}_{slot}"))
}
pub(crate) fn source_key(id: &str, slot: usize) -> u32 {
    joaat(&format!("larp_ks_{id}_{slot}"))
}

/// The flags that make a key (value 1) give what the stick gives at `dir`
/// with the pad mapping's flags `pad` (`0xee9030`: bit 0 inverts, then
/// without bit 1 `max(0, v)`).
fn key_flags(pad: u8, dir: Dir) -> u8 {
    let v = dir.stick_value();
    let v = if pad & 1 != 0 { -v } else { v };
    let v = if pad & 2 != 0 { v } else { v.max(0) };
    match v {
        1 => 0,
        -1 => 3,
        // A key that must give 0 (this way does not move the action now).
        _ => 1,
    }
}

/// The parameter a slot's key goes in as.
fn slot_param(b: &Binding, key: Option<u32>, mouse: bool) -> u32 {
    match key {
        None => INVALID_SOURCE,
        Some(k) if (MOUSE_FIRST..MOUSE_END).contains(&k) && !mouse => INVALID_SOURCE,
        Some(KEY_ESCAPE) if PAUSE_ACTIONS.contains(&b.action_hash) || b.pad == "PAD_START" => KEY_ESC_GAME,
        Some(k) => routed_param(b, k).unwrap_or(k),
    }
}

/// The alias of a binding's key routed by prompt (only that action is on it).
fn prompt_param(b: &Binding, key: u32) -> Option<u32> {
    match &b.prompt_route {
        Some((k, _)) if *k == key => alias_for(key, &prompt_route_of(b.action_hash)),
        _ => None,
    }
}

/// Every parameter a binding's key reaches the mapper as: its own (the
/// alias if routed) and, for an unrouted key that other bindings route,
/// each alias of that key (the key is live there too).
fn slot_params(b: &Binding, key: Option<u32>, mouse: bool) -> Vec<u32> {
    let p = slot_param(b, key, mouse);
    if p == INVALID_SOURCE {
        return Vec::new();
    }
    let mut out = vec![p];
    // A shared route by prompt (`+KEY:MARKER`): the slot is on the prompt's
    // alias AND where it would be without the rule (its key, or its context
    // route's alias), so without the prompt nothing changes.
    let p = match key {
        Some(k) if b.prompt_shared && prompt_param(b, k) == Some(p) => {
            let own = b.route.as_ref().filter(|r| r.applies_to(k)).and_then(|r| alias_for(k, r)).unwrap_or(k);
            out.push(own);
            own
        }
        _ => p,
    };
    // The context aliases only: a prompt route's alias is its action's alone,
    // and so is a state route's (it replaces the right button's prompt route,
    // only the aims armed, only the interaction unarmed). A binding
    // whose state route names its other key is unrouted on this one.
    let unrouted = b.route.as_ref().is_none_or(|r| key.is_some_and(|k| !r.applies_to(k)));
    // Keys and the wheel's notches alike (10/12: the wheel's notch went as the
    // radar's alias `!632DF0AF` outside the weapon wheel, and the scope /
    // accurate aim on the same wheel, unrouted, were only on the wheel itself:
    // the wheel no longer aimed). The buttons keep their routes exclusive (the
    // left button only pings in the radar mode `3053AF51`, as before).
    if unrouted && (p < 0x100 || (MOUSE_WHEEL_FIRST..MOUSE_WHEEL_END).contains(&p)) {
        out.extend(
            aliases_of_key(p)
                .into_iter()
                .filter(|(_, r)| r.prompt.is_none() && r.state.is_none())
                .map(|(a, _)| a),
        );
    }
    // A half of a stick with no prompt route of its own rides its stick's shared prompt alias on the
    // same key ([`SHARED_STICK_ALIASES`]: the pad moves both halves).
    if b.prompt_route.is_none()
        && let (Some(k), Some(base)) = (key, stick_base(&b.pad))
        && let Some(aliases) = SHARED_STICK_ALIASES.lock().unwrap_or_else(|e| e.into_inner()).get(&(k, base.to_owned()))
    {
        for &a in aliases {
            if !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

/// The slots and mappings for a resolver: `sequences(action)` are the
/// sequences of the title's own mappings of the action (none: `NONZERO`),
/// `stick(action, axis)` the flags of its active pad mapping on that stick.
pub(crate) fn plan(sequences: &dyn Fn(u32) -> Vec<u32>, stick: &dyn Fn(u32, u32) -> Option<u8>) -> Plan {
    let mouse = crate::input_gates::gates().kbm_mouse;
    let mut t = table();
    register_routes(&t.bindings);
    #[cfg(any(test, feature = "probes"))]
    let mut planned = PLANNED.lock().unwrap_or_else(|e| e.into_inner());
    let mut plan = Plan {
        slots: Vec::new(),
        mappings: Vec::new(),
        groups: Vec::new(),
        with_key: 0,
        stick_flags_from_title: 0,
        esc_game: 0,
        stick_check: Vec::new(),
        mirror_without_pad: 0,
        keys: t.bindings.iter().map(|b| (b.id.clone(), b.keys)).collect(),
    };
    let mut groups: Vec<(String, usize, Vec<String>)> = Vec::new();
    let mut seq_cache: HashMap<u32, Vec<u32>> = HashMap::new();
    for i in 0..t.bindings.len() {
        if t.bindings[i].keys.iter().any(Option::is_some) {
            t.mapped[i] = true;
        }
        if !t.mapped[i] {
            continue;
        }
        let b = &t.bindings[i];
        let flags = if b.dir == Dir::Button {
            0
        } else {
            let pad = stick(b.action_hash, b.axis);
            if pad.is_some() {
                plan.stick_flags_from_title += 1;
            }
            let f = pad.unwrap_or(b.default_flags);
            let g = key_flags(f, b.dir);
            if matches!(b.id.as_str(), "INPUT_MOVE_UD:UP" | "INPUT_MOVE_UD:DOWN" | "INPUT_MOVE_LR:RIGHT" | "INPUT_MOVE_UP_ONLY" | "INPUT_FRONTEND_NAV_DOWN") {
                let v = if g & 1 != 0 { -1 } else { 1 };
                let v = if g & 2 != 0 { v } else { v.max(0) };
                plan.stick_check.push(format!(
                    "{}={}: pad flags {f} ({}) -> key flags {g} -> {v:+}",
                    b.id,
                    b.keys[0].map_or_else(|| "-".to_owned(), key_name),
                    if pad.is_some() { "the title's active mapping" } else { "table default" }
                ));
            }
            g
        };
        let mut seqs = seq_cache
            .entry(b.action_hash)
            .or_insert_with(|| {
                let mut s = sequences(b.action_hash);
                s.dedup();
                s
            })
            .clone();
        if seqs.is_empty() {
            // The pad mirror (origin "mirror"): the key only counts with the action's
            // pad pair in the ACTIVE resolver. Without it (the pad only in an option set that is
            // off: 0x744AEDD7 in a test run, M zoomed the camera) the row gets no mapping: no NONZERO
            // stand-in.
            if b.origin == "mirror" {
                plan.mirror_without_pad += 1;
                continue;
            }
            seqs.push(SEQ_DIRECT);
        }
        // The value the key gives the action (`key_flags`: 0 = +1, 3 = -1, 1 = 0).
        #[cfg(any(test, feature = "probes"))]
        {
            let value = match flags & 3 {
                0 => 1,
                3 => -1,
                _ => 0,
            };
            planned.insert(b.id.clone(), (seqs.clone(), value));
        }
        for slot in 0..2 {
            let params = slot_params(b, b.keys[slot], mouse);
            let param = params.first().copied().unwrap_or(INVALID_SOURCE);
            if param != INVALID_SOURCE {
                plan.with_key += 1;
                if param == KEY_ESC_GAME {
                    plan.esc_game += 1;
                }
                match groups.iter_mut().find(|g| g.0 == b.group) {
                    Some(g) => {
                        g.1 += 1;
                        if g.2.len() < 4 {
                            g.2.push(format!("{}={}", b.id, key_name(param)));
                        }
                    }
                    None => groups.push((b.group.clone(), 1, vec![format!("{}={}", b.id, key_name(param))])),
                }
            }
            // A slot without a key gets no mapping: an INVALID_SOURCE
            // binding is never updated by the mapper, so it stayed "live,
            // state 4" when the action's other bindings went off with their
            // context (measured in a test run: `INPUT_ENTER [2] none state=4` while
            // the pad's and E's were `not live, state 0`), and the title's
            // checks of an action's first binding (`0x50c3c0`: not live and
            // state < 4 = the action is off) could be given it. A rebind
            // compiles again (`apply`), so the slot comes back with its key.
            if param == INVALID_SOURCE {
                continue;
            }
            // The slot's own parameter, then (an unrouted key that other
            // bindings route) one more named source per alias of the key.
            for (n, &param) in params.iter().enumerate() {
                let (named, source) = if n == 0 {
                    (named_key(&b.id, slot), source_key(&b.id, slot))
                } else {
                    (
                        joaat(&format!("larp_kn_{}_{slot}_{param:x}", b.id)),
                        joaat(&format!("larp_ks_{}_{slot}_{param:x}", b.id)),
                    )
                };
                plan.slots.push(Slot {
                    named,
                    source,
                    param,
                    flags,
                });
                for &seq in &seqs {
                    plan.mappings.push((b.action_hash, seq, source, i));
                }
            }
        }
    }
    plan.groups = groups.into_iter().map(|(g, n, s)| (g, n, s.join(","))).collect();
    plan
}

/// Per binding id, what the last plan put in: the sequences of its
/// mappings (the title's pad mapping's) and the value its key gives the
/// action (+1, -1, or 0 = this way does not move it now). For
/// `crate::keyautotest`.
#[cfg(any(test, feature = "probes"))]
static PLANNED: LazyLock<Mutex<HashMap<String, (Vec<u32>, i8)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(any(test, feature = "probes"))]
pub(crate) fn planned(id: &str) -> Option<(Vec<u32>, i8)> {
    PLANNED.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
}

/// The parameter a binding's key reaches the mapper as (Esc of the pause:
/// 0xE8), `None` when it gets no mapping (a mouse key without the device's
/// mouse).
#[cfg(any(test, feature = "probes"))]
pub(crate) fn mapped_param(b: &Binding, key: u32) -> Option<u32> {
    let p = slot_param(b, Some(key), crate::input_gates::gates().kbm_mouse);
    (p != INVALID_SOURCE).then_some(p)
}

/// The binding's id for a mapping's index (logs).
pub(crate) fn id_of(index: usize) -> String {
    table().bindings.get(index).map_or_else(String::new, |b| b.id.clone())
}

/// The bindings a key (as it reaches the mapper) is in, by id.
pub(crate) fn bindings_on(param: u32) -> Vec<String> {
    let mouse = crate::input_gates::gates().kbm_mouse;
    table()
        .bindings
        .iter()
        .filter(|b| b.keys.iter().any(|&k| k.is_some() && slot_params(b, k, mouse).contains(&param)))
        .map(|b| b.id.clone())
        .collect()
}

/// Some binding has this key (as it reaches the mapper).
pub(crate) fn has_binding(param: u32) -> bool {
    let mouse = crate::input_gates::gates().kbm_mouse;
    table().bindings.iter().any(|b| b.keys.iter().any(|&k| k.is_some() && slot_params(b, k, mouse).contains(&param)))
}

/// Bumped when other keys went into the mapper ([`note_in_mapper`]), not
/// when the table is edited (`set_key`, `reset`, `reset_all`: they take
/// effect with [`apply`] and the compile): who caches what the mapper has
/// (the Esc actions of `crate::contextprobe`) reads it again then, so Esc is
/// never routed to a "back" the mapper has not compiled yet.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn bump() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// The key or button is bound, in a minigame's context that is on, to an action of a
/// pad trigger (`PAD_L2` / `PAD_R2`) that the scripts read as a value ([`read_as_value`]):
/// `crate::nativekbm` sends it as a value (`crate::triggerpressure`), the trigger's partial
/// pressure.
pub(crate) fn analog_trigger_on(param: u32, on: &[u32]) -> bool {
    analog_trigger_of(&table().bindings, param, on)
}

/// The actions of a pad trigger the key or button reaches in a minigame's context that is on
/// ([`analog_trigger_on`]): what the title must read from it (`crate::triggerpressure::Rearm`).
pub(crate) fn analog_trigger_actions(param: u32, on: &[u32]) -> Vec<u32> {
    analog_trigger_actions_of(&table().bindings, param, on)
}

/// A pad trigger's action that the minigames' scripts read as a VALUE, the only ones the
/// partial pressure of `crate::triggerpressure` is for: the script's pad mirror and the
/// minigames' own actions (`INPUT_SCRIPT_*`, `INPUT_MINIGAME_*`). The game's own actions on a
/// trigger (aim, attack, lock-on, context, zoom, draw) are read pressed / just pressed even in a
/// minigame's context: as a ramp they stayed pressed up to 1/FALL s after the release, a second
/// click before 0 was no new press, and the wheel went to the ramp while aiming (13/12, family F2
/// of `RE\minigames\certificacao`; log 19:32:06 of the drill: pressed=true at 0.14 let go,
/// just_pressed=false on the press again at 0.11).
fn read_as_value(b: &Binding) -> bool {
    b.action.starts_with("INPUT_SCRIPT_") || b.action.starts_with("INPUT_MINIGAME_")
}

fn analog_trigger_actions_of(bindings: &[Binding], param: u32, on: &[u32]) -> Vec<u32> {
    let minigames: Vec<u32> = on.iter().copied().filter(|&c| crate::inputrules::is_minigame(c)).collect();
    bindings
        .iter()
        .filter(|b| {
            b.keys.contains(&Some(param))
                && matches!(b.pad.split('/').next(), Some("PAD_L2" | "PAD_R2"))
                && read_as_value(b)
                && b.own_contexts.iter().any(|c| minigames.contains(c))
        })
        .map(|b| b.action_hash)
        .collect()
}

fn analog_trigger_of(bindings: &[Binding], param: u32, on: &[u32]) -> bool {
    let minigames: Vec<u32> = on.iter().copied().filter(|&c| crate::inputrules::is_minigame(c)).collect();
    !minigames.is_empty()
        && bindings.iter().any(|b| {
            b.keys.contains(&Some(param))
                && matches!(b.pad.split('/').next(), Some("PAD_L2" | "PAD_R2"))
                && read_as_value(b)
                && b.own_contexts.iter().any(|c| minigames.contains(c))
        })
}

/// A script's pad mirror (`INPUT_SCRIPT_*`, the pad buttons the scripts read in
/// their minigames): on Esc it is a "back" only in a minigame's context
/// (`crate::inputrules::esc_route`).
pub(crate) fn script_pad_action(action: u32) -> bool {
    static SCRIPT: LazyLock<HashSet<u32>> = LazyLock::new(|| {
        parse_default(DEFAULT_TSV)
            .0
            .iter()
            .filter(|b| b.action.starts_with("INPUT_SCRIPT_"))
            .map(|b| b.action_hash)
            .collect()
    });
    SCRIPT.contains(&action)
}

/// The actions Esc is a "back" of (rule R2, `crate::inputrules::esc_route`):
/// a binding with `KEY_ESCAPE` that does not reach the mapper as the
/// pause's 0xE8. From the keys in the mapper ([`bindings_in_mapper`]), so a
/// rebind follows once it is compiled, not before.
pub(crate) fn esc_cancel_actions() -> Vec<u32> {
    esc_cancel_actions_of(&bindings_in_mapper())
}

fn esc_cancel_actions_of(bindings: &[Binding]) -> Vec<u32> {
    let mut out: Vec<u32> = bindings
        .iter()
        .filter(|b| b.keys.iter().any(|&k| k == Some(KEY_ESCAPE) && slot_param(b, k, true) == KEY_ESCAPE))
        .map(|b| b.action_hash)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The ids in the table (each once), for checks.
#[allow(dead_code)]
pub(crate) fn ids() -> HashSet<String> {
    table().bindings.iter().map(|b| b.id.clone()).collect()
}

/// What the offline minigame simulation (`crate::minigamesim`) reads of the table and its rules:
/// the real functions of this module, not copies.
#[cfg(test)]
pub(crate) mod sim {
    use super::*;

    /// The default table, its routes registered (as at the table's load).
    pub(crate) fn default_bindings() -> Vec<Binding> {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        bindings
    }

    /// The parameter a press of `key` reaches the mapper as, with the contexts `on`, the prompts on
    /// screen and the player's state (`crate::nativekbm`): Esc by rule R2 (`esc_back` = a "back"
    /// holds), a mouse button sent as a trigger's value as itself, a routed key by its route.
    pub(crate) fn press_param(bindings: &[Binding], key: u32, on: &[u32], prompts: &[(u32, u64)], bits: u32, esc_back: bool) -> u32 {
        if key == KEY_ESCAPE {
            return if esc_back { KEY_ESCAPE } else { KEY_ESC_GAME };
        }
        if (MOUSE_FIRST..MOUSE_BUTTONS_END).contains(&key) && analog_trigger_of(bindings, key, on) {
            return key;
        }
        if has_routes(key) { route_param_with(key, on, prompts, bits) } else { key }
    }

    /// The binding's slot of `key` is on `param` in the mapper.
    pub(crate) fn listens(b: &Binding, key: u32, param: u32) -> bool {
        slot_params(b, Some(key), true).contains(&param)
    }

    /// The two bindings are the same pad button (the pad fires both).
    pub(crate) fn same_button(a: &Binding, b: &Binding) -> bool {
        same_pad_button(a, b).is_some()
    }

    /// Why two bindings on one key that are on together are not a conflict for the table
    /// ([`apparent_together`]), `None`: a real one.
    pub(crate) fn why_together(a: &Binding, b: &Binding, key: u32) -> Option<&'static str> {
        apparent_together(a, b, key)
    }

    /// Both bindings have the key from the same reference PC layout (`from_of`, column 9).
    pub(crate) fn same_layout(a: &Binding, b: &Binding, key: u32) -> bool {
        let (fa, fb) = (from_of(a, key), from_of(b, key));
        (matches!(fa, b'r' | b'b') && matches!(fb, b'r' | b'b')) || (matches!(fa, b'g' | b'b') && matches!(fb, b'g' | b'b'))
    }

    /// The actions Esc is a "back" of (rule R2's list).
    pub(crate) fn esc_actions(bindings: &[Binding]) -> Vec<u32> {
        esc_cancel_actions_of(bindings)
    }

    /// The button goes as a pad trigger's value with the contexts `on` (`crate::triggerpressure`).
    pub(crate) fn analog_trigger(bindings: &[Binding], param: u32, on: &[u32]) -> bool {
        analog_trigger_of(bindings, param, on)
    }

    /// The trigger actions a button reaches as a value with the contexts `on` (the re-arm's list).
    pub(crate) fn analog_trigger_actions(bindings: &[Binding], param: u32, on: &[u32]) -> Vec<u32> {
        analog_trigger_actions_of(bindings, param, on)
    }

    /// The sets of contexts measured on together (`keymap_contexts.tsv`).
    pub(crate) fn measured_sets() -> &'static [Vec<u32>] {
        super::measured_sets()
    }

    /// A mouse button (sent as a value in a minigame, never a key's 0/1 there).
    pub(crate) fn mouse_button(key: u32) -> bool {
        (MOUSE_FIRST..MOUSE_BUTTONS_END).contains(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Esc actions of the default table (what rule R2 of
    /// `crate::inputrules` gets from this table).
    fn esc_cancel_actions_of_default() -> Vec<u32> {
        esc_cancel_actions_of(&parse_default(DEFAULT_TSV).0)
    }

    /// With `LARP_NATIVE_KEYMAP` off (unset in the tests, as on main) the keys
    /// never go to the mapper by action and the virtual pad keeps its keyboard
    /// binds (`gameinput::mouse::mnk_pad` as before).
    #[test]
    fn the_pad_keeps_its_keys_with_the_keymap_off() {
        assert!(!live());
        assert!(!pad_keys_off());
    }

    #[test]
    fn esc_actions_of_the_table_are_not_the_pause() {
        let esc = esc_cancel_actions_of_default();
        assert!(esc.contains(&joaat("INPUT_GAME_MENU_CANCEL")));
        assert!(esc.contains(&joaat("INPUT_FRONTEND_CANCEL")));
        assert!(!esc.contains(&joaat("INPUT_FRONTEND_PAUSE")));
        assert!(!esc.contains(&joaat("INPUT_FRONTEND_PAUSE_ALTERNATE")));
    }

    /// The rules' tests (`crate::inputrules`) use a copy of these actions:
    /// the copy is the table's.
    #[test]
    fn esc_actions_of_the_table_are_the_rules_fixture() {
        let mut fixture = crate::inputrules::tests::ESC_CANCEL_ACTIONS.to_vec();
        fixture.sort_unstable();
        assert_eq!(esc_cancel_actions_of_default(), fixture);
    }

    /// The default table has no real conflict by the runtime rule.
    #[test]
    fn default_table_has_no_real_conflict() {
        let (bindings, _) = parse_default(DEFAULT_TSV);
        let real = conflicts_of(&bindings);
        assert!(
            real.is_empty(),
            "real conflicts in the default table: {:?}",
            real.iter().map(|c| format!("{} {} x {}", c.key, c.first, c.second)).collect::<Vec<_>>()
        );
    }

    /// The weapon's flashlight (12/12, VODKA: aiming, the up arrow did not turn it on). The
    /// title's action is `INPUT_WEAPON_SPECIAL` (`0x733901F3`, own context `AD99AF6E` with the
    /// weapon actions, pad `PAD_LUP`): with keyboard+mouse the title drew its prompt with the
    /// pad's icon, "no live binding with a key". The up arrow mirrors only the weapon wheel's
    /// `HUD_QUICK_SELECT_TOGGLE_FLASHLIGHT` (`632DF0AF`) and is the phone's on foot. Its default
    /// is the mouse's first side button: the button itself (no route, no alias), mapped only
    /// with the device's mouse, and no other row has it; the wheel keeps the up arrow.
    #[test]
    fn weapon_flashlight_is_on_the_side_button() {
        const KEY_H: u32 = 0x48;
        const MOUSE_EXTRABTN1: u32 = 0x1003;
        const KEY_UP: u32 = 0x26;
        const WEAPON_CONTEXT: u32 = 0xad99_af6e;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let light = find("INPUT_WEAPON_SPECIAL");
        assert_eq!(light.action_hash, 0x7339_01f3);
        assert_eq!(light.keys, [Some(KEY_H), Some(MOUSE_EXTRABTN1)]);
        assert_eq!(light.pad, "PAD_LUP");
        assert_eq!(light.own_contexts, vec![WEAPON_CONTEXT]);
        assert!(light.route.is_none() && light.prompt_route.is_none(), "on wherever the title lets the action on");
        assert_eq!(slot_params(light, Some(KEY_H), true), vec![KEY_H]);
        assert_eq!(slot_params(light, Some(MOUSE_EXTRABTN1), true), vec![MOUSE_EXTRABTN1]);
        assert!(slot_params(light, Some(MOUSE_EXTRABTN1), false).is_empty(), "no mapping without the device's mouse");
        assert_eq!(route_param_with(MOUSE_EXTRABTN1, &[ON_FOOT, WEAPON_CONTEXT], &[], 0), MOUSE_EXTRABTN1);
        let others: Vec<&str> = bindings
            .iter()
            .filter(|b| b.id != light.id && b.keys.contains(&Some(MOUSE_EXTRABTN1)))
            .map(|b| b.id.as_str())
            .collect();
        assert!(others.is_empty(), "the side button is the flashlight's alone: {others:?}");
        assert_eq!(find("INPUT_HUD_QUICK_SELECT_TOGGLE_FLASHLIGHT").keys, [Some(KEY_UP), None]);
    }

    /// The safe drill (13/12, VODKA 0.7.0, context `6603AD5F`): the right button was
    /// `INPUT_SCRIPT_LT` (LT), `INPUT_SCRIPT_RRIGHT` (B, quit) and `INPUT_SCRIPT_RUP` (Y), and the
    /// mapper gave each press to one binding: the action probe shows RRIGHT's right button fired
    /// (state 7, value 1: the drill quit) and LT's binding of the same button held at state 3,
    /// value 0, while RT, alone on the left button, fired. B is now Esc (the player's choice; rule R2
    /// takes it as the minigame's back, `crate::inputrules::esc_route`) and Backspace (the pad source of
    /// `MINIGAME_QUIT` and `FRONTEND_CANCEL`, Backspace's actions there: the same button) and Y is
    /// E (the pad Y's key on foot). The rule: two script actions with an own context in common
    /// never share a mouse button unless they are the same pad button.
    #[test]
    fn script_actions_of_one_context_never_share_a_mouse_button() {
        const MOUSE_RIGHT: u32 = 0x1001;
        const MOUSE_LEFT: u32 = 0x1000;
        const KEY_BACK: u32 = 0x08;
        const KEY_E: u32 = 0x45;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        assert_eq!(find("INPUT_SCRIPT_LT").keys, [Some(MOUSE_RIGHT), None]);
        assert_eq!(find("INPUT_SCRIPT_RT").keys, [Some(MOUSE_LEFT), None]);
        assert_eq!(find("INPUT_SCRIPT_RRIGHT").keys, [Some(KEY_ESCAPE), Some(KEY_BACK)]);
        assert!(esc_cancel_actions_of(&bindings).contains(&joaat("INPUT_SCRIPT_RRIGHT")), "Esc reaches B (not as the pause's key)");
        assert_eq!(find("INPUT_SCRIPT_RUP").keys, [Some(KEY_E), None]);
        let quit = find("INPUT_SCRIPT_RRIGHT");
        for id in ["INPUT_MINIGAME_QUIT", "INPUT_FRONTEND_CANCEL"] {
            let other = find(id);
            assert!(other.keys.contains(&Some(KEY_BACK)), "{id} on Backspace");
            assert!(quit.sources.iter().any(|s| other.sources.contains(s)), "{id}: the same pad button as B");
        }
        let mouse_button = |k: &Option<u32>| k.is_some_and(|k| (0x1000..0x1005).contains(&k));
        let script: Vec<&Binding> = bindings.iter().filter(|b| b.action.starts_with("INPUT_SCRIPT_")).collect();
        let mut shared = Vec::new();
        for (i, a) in script.iter().enumerate() {
            for b in &script[i + 1..] {
                let key = a.keys.iter().filter(|k| mouse_button(k)).find(|k| b.keys.contains(k));
                let together = a.own_contexts.iter().any(|c| b.own_contexts.contains(c));
                let same_button = a.sources.iter().any(|s| b.sources.contains(s));
                if let Some(k) = key
                    && together
                    && !same_button
                {
                    shared.push(format!("{} {} x {}", key_name(k.unwrap_or(0)), a.id, b.id));
                }
            }
        }
        assert!(shared.is_empty(), "script actions of one context on one mouse button: {shared:?}");
    }

    #[test]
    fn hold_r_follows_the_widget_until_release() {
        const POS: u32 = joaat("INPUT_INTERACT_LOCKON_POS");
        const R: u32 = b'R' as u32;
        let (bindings, _) = parse_default(DEFAULT_TSV);
        register_routes(&bindings);
        let confirm = bindings.iter().find(|b| b.action_hash == POS).unwrap();
        let alias = slot_param(confirm, Some(R), true);
        assert!(is_alias(alias));
        let mut widget = [0u8; 0x2f8];
        widget[WIDGET_ID..WIDGET_ID + 4].copy_from_slice(&42u32.to_le_bytes());
        let at = widget.as_ptr() as usize;
        // 0xb1e8d0 sets the live byte after the token lookup.
        note_prompt_from(POS, "Confirm", (at, 0));
        prompt_world_tick(); // another thread, before 0xb1ea80 returns
        assert_eq!(prompt_alias_on_screen(POS), Some(alias));
        widget[WIDGET_LIVE] = 1;
        for _ in 0..8 {
            prompt_world_tick();
        }
        let memory = RouteMemory::new();
        let old = [(POS, PROMPT_WINDOW_US + 1_000_000)];
        assert_eq!(prompt_alias_on_screen(POS), Some(alias));
        assert_eq!(memory.param(R, true, &[ON_FOOT], &old), alias);
        assert_eq!(larp_game::prompts::native_label(alias), Some("R"));
        widget[WIDGET_LIVE] = 0;
        prompt_world_tick();
        assert_eq!(prompt_alias_on_screen(POS), None);
        assert_eq!(memory.param(R, true, &[ON_FOOT], &[]), alias, "repeat while held");
        assert_eq!(memory.param(R, false, &[ON_FOOT], &[]), alias);
        assert_ne!(memory.param(R, true, &[ON_FOOT], &[(POS, 0)]), alias, "even inside the window");
        // Reused while live, with no intervening tick observing a clear.
        widget[WIDGET_LIVE] = 1;
        prompt_world_tick();
        assert_eq!(prompt_alias_on_screen(POS), None);
        note_prompt_from(POS, "Confirm", (at, 0));
        assert_eq!(prompt_alias_on_screen(POS), Some(alias));
        widget[WIDGET_ID] = 43;
        prompt_world_tick();
        assert_eq!(prompt_alias_on_screen(POS), None);
        std::hint::black_box(&widget);
        PROMPTS_SEEN.lock().unwrap().remove(&POS);
        PROMPT_BUILT_IN.lock().unwrap().remove(&POS);
        PROMPT_LIVES.lock().unwrap().ended.remove(&POS);
    }

    #[test]
    fn widget_start_grace_is_bounded_and_only_for_the_same_id() {
        let mut lives = PromptLives::default();
        let mut widget = [0u8; 0x2f8];
        let at = widget.as_ptr() as usize;
        lives.built_widget(1, at);
        for _ in 0..WIDGET_START_TICKS {
            assert!(lives.tick(|_| None, |_| false).is_empty());
        }
        assert_eq!(lives.tick(|_| None, |_| false).len(), 1);
        assert_eq!(lives.life(1), Life::Gone);
        lives.built_widget(1, at);
        widget[WIDGET_ID] = 2;
        assert_eq!(lives.tick(|_| None, |_| false).len(), 1);
        std::hint::black_box(&widget);
    }

    #[test]
    fn widget_replaces_a_previous_signal_and_ends_even_inside_a_context() {
        let mut lives = PromptLives::default();
        let mut widget = [0u8; 0x2f8];
        widget[WIDGET_LIVE] = 1;
        let pos = joaat("INPUT_INTERACT_LOCKON_POS");
        lives.built(pos, 0x1_0000, true, false);
        lives.built_widget(pos, widget.as_ptr() as usize);
        lives.built(pos, 0, false, true); // a text pass of the same prompt
        assert!(lives.tick(|_| None, |_| false).is_empty());
        assert_eq!(lives.life(pos), Life::On);
        widget[WIDGET_LIVE] = 0;
        assert_eq!(lives.tick(|_| Some(1), |_| true).len(), 1);
        assert!(!shown_by_life(lives.life(pos), 0, PROMPT_WINDOW_US, &[1], &[1], &|_| Some(100)));
        std::hint::black_box(&widget);
        lives.built_widget(pos, usize::MAX);
        assert_eq!(lives.life(pos), Life::Gone);
    }

    /// "Try again (R)" in the safe drill (13/12): the prompt of `INTERACT_LOCKON_POS` built once
    /// with only the base contexts on (`built_in=` empty) stays the route's while its world
    /// prompt's frame stamp moves, whatever the time; [`STAMP_STILL_GONE`] reads without a move,
    /// or the object unreadable, end it. Without a world prompt the old window holds.
    #[test]
    fn a_prompt_built_on_foot_lasts_while_its_world_stamp_moves() {
        let mut life = WorldLife::new(0x1390_b09b0);
        assert!(life.observe(Some(0x23db3)));
        for s in 0x23db4..0x24000u32 {
            assert!(life.observe(Some(s)), "{s:#x}");
        }
        assert!(life.observe(Some(0x23fff)), "one still read is a skipped frame");
        assert!(life.observe(Some(0x23fff)));
        assert!(!life.observe(Some(0x23fff)), "still for {STAMP_STILL_GONE} reads: gone");
        let mut freed = WorldLife::new(0x1390_b09b0);
        assert!(freed.observe(Some(1)));
        assert!(!freed.observe(None), "unreadable: gone");
        let on_for = |_: u32| None;
        let w = PROMPT_WINDOW_US;
        // 1.45 s after the build (the R of the log): shown while the signal holds, not after.
        assert!(shown_by_life(Life::On, 1_450_000, w, &[], &[ON_FOOT], &on_for));
        assert!(!shown_by_life(Life::Gone, 0, w, &[], &[ON_FOOT], &on_for), "gone: not even in the window");
        assert!(!shown_by_life(Life::Unknown, 1_450_000, w, &[], &[ON_FOOT], &on_for), "no signal: the window");
        assert!(shown_by_life(Life::Unknown, w, w, &[], &[ON_FOOT], &on_for));
        assert!(!shown_by_life(Life::On, 1_450_000, w, &[0xbf02_50a2], &[ON_FOOT], &on_for), "built in other contexts: theirs");
    }

    /// 13/12, 19:34:24-19:35:32: LOCKON_NEG's prompt in the world (F), its stamp stopped at 27.75,
    /// the object was reused (its `+0xc78` moved again with other bytes) and the title tests that
    /// action elsewhere (in the car): the route must not come back; F in the car is the car's
    /// again (no route by prompt: the key as itself). A new build lives again.
    #[test]
    fn a_gone_prompt_does_not_come_back_by_a_reused_object_or_another_test() {
        const NEG: u32 = 0x26a1_8f47;
        const WORLD: usize = 0x1_3153_2740;
        let mut lives = PromptLives::default();
        assert!(lives.built(NEG, WORLD, true, false).is_some());
        let stamp = std::cell::Cell::new(0x36f0u32);
        for _ in 0..14 {
            stamp.set(stamp.get() + 1);
            assert!(lives.tick(|_| Some(stamp.get()), |_| true).is_empty());
            assert_eq!(lives.life(NEG), Life::On);
        }
        // Stopped: 3 reads without a move.
        let mut gone = Vec::new();
        for _ in 0..3 {
            gone.extend(lives.tick(|_| Some(stamp.get()), |_| true));
        }
        assert_eq!(gone.len(), 1);
        assert_eq!(lives.life(NEG), Life::Gone);
        // The object reused, its stamp moving again; the action's option tested elsewhere: still gone.
        for s in [0xa6db_6df9u32, 0x27b3_1500, 0x24cd_c3c0, 0x8080_805d] {
            assert!(lives.tick(|_| Some(s), |_| true).is_empty());
            assert_eq!(lives.life(NEG), Life::Gone);
        }
        let on_for = |_: u32| None;
        assert!(!shown_by_life(lives.life(NEG), 51_562_000, PROMPT_WINDOW_US, &[], &[IN_VEHICLE], &on_for), "F in the car: not the prompt's");
        // A new build of the prompt lives again.
        assert!(lives.built(NEG, WORLD, true, false).is_some());
        assert_eq!(lives.life(NEG), Life::On);
        // Without a world prompt: by its option tested at the build, gone at the first frame untested,
        // and that action tested again later (in the car) does not bring it back.
        const POS: u32 = 0xf63a_17f9;
        assert!(lives.built(POS, 0, true, true).is_some());
        assert!(!lives.tick(|_| None, |a| a == POS).iter().any(|(a, _)| *a == POS));
        assert_eq!(lives.life(POS), Life::On);
        assert_eq!(lives.tick(|_| None, |_| false).iter().filter(|(a, _)| *a == POS).count(), 1);
        lives.tick(|_| None, |_| true);
        assert_eq!(lives.life(POS), Life::Gone);
        // Without a world prompt and no option tested at the build: no signal, the window.
        const OTHER: u32 = 0x1234_5678;
        assert!(lives.built(OTHER, 0, true, false).is_none());
        assert_eq!(lives.life(OTHER), Life::Unknown);
    }

    /// 13/12, family F5: a `@shown` prompt built inside a minigame (F of LOCKON_NEG with the club
    /// table 6B0572B8 on) ends with its world prompt's stamp too, not only when the table closes;
    /// with no world prompt there, the contexts' rule as before.
    #[test]
    fn a_shown_prompt_built_in_a_minigame_ends_with_its_world_stamp() {
        const NEG: u32 = 0x26a1_8f47;
        const CLUB: u32 = 0x6b05_72b8;
        const WORLD: usize = 0x1_3153_2740;
        let on = [ON_FOOT, CLUB];
        let held = |_: u32| Some(u64::MAX);
        let mut lives = PromptLives::default();
        assert!(lives.built(NEG, WORLD, false, true).is_some(), "the stamp counts inside a minigame");
        let s = std::cell::Cell::new(0x100u32);
        for _ in 0..10 {
            s.set(s.get() + 1);
            assert!(lives.tick(|_| Some(s.get()), |_| false).is_empty());
        }
        assert!(shown_by_life(lives.life(NEG), 30_000_000, PROMPT_WINDOW_US, &[CLUB], &on, &held), "on while the stamp moves");
        for _ in 0..STAMP_STILL_GONE {
            lives.tick(|_| Some(s.get()), |_| false);
        }
        assert_eq!(lives.life(NEG), Life::Gone);
        assert!(!shown_by_life(Life::Gone, 0, PROMPT_WINDOW_US, &[CLUB], &on, &held), "gone: F is the table's again");
        // No world prompt inside a minigame: no signal (the option is not used there), the contexts' rule.
        let mut l2 = PromptLives::default();
        assert!(l2.built(NEG, 0, false, true).is_none());
        assert_eq!(l2.life(NEG), Life::Unknown);
        assert!(shown_by_life(Life::Unknown, 30_000_000, PROMPT_WINDOW_US, &[CLUB], &on, &held));
        assert!(!shown_by_life(Life::On, 0, PROMPT_WINDOW_US, &[CLUB], &[ON_FOOT], &held), "its context off: off");
    }

    /// The drill (13/12, 19:24:47: "the left button keeps resetting itself"; the player: "both
    /// buttons should feel the same"): in its context `6603AD5F`, held, let go, held with the
    /// wheel, the left button (RT) and the right one (LT) give the SAME values, and no re-arm while
    /// the actions on rise. The title as measured: the script's trigger (`INPUT_SCRIPT_*`) follows
    /// the value; another action on there with the button (`INPUT_ATTACK` on the left one) reads 0;
    /// an action whose contexts are all off (`INPUT_MINIGAME_RIGHT_ACTION`) is off.
    #[test]
    fn both_buttons_give_the_same_curve_in_the_drill() {
        use crate::triggerpressure::{config_of, title_reads, Ramp, Rearm};
        const MOUSE_LEFT: u32 = 0x1000;
        const MOUSE_RIGHT: u32 = 0x1001;
        const DRILL: u32 = 0x6603_ad5f;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        let on = [ON_FOOT, DRILL];
        let attack = joaat("INPUT_ATTACK");
        let left = analog_trigger_actions_of(&bindings, MOUSE_LEFT, &on);
        // 13/12 family F2: the game's INPUT_ATTACK on the left button is a key there, out of the
        // ramp and of the re-arm's list (it read 0 there anyway, commit 5413436).
        assert!(left.contains(&joaat("INPUT_SCRIPT_RT")) && !left.contains(&attack), "{left:x?}");
        assert!(analog_trigger_actions_of(&bindings, MOUSE_RIGHT, &on).contains(&joaat("INPUT_SCRIPT_LT")));
        let script = |h: u32| bindings.iter().any(|b| b.action_hash == h && b.action.starts_with("INPUT_SCRIPT_"));
        let on_there = |h: u32| bindings.iter().any(|b| b.action_hash == h && b.own_contexts.iter().any(|c| on.contains(c)));
        // Held 90 updates, let go 30, held 30 with 2 notches down at the 10th, let go 60.
        let pattern: Vec<(bool, i32)> = (0..210)
            .map(|t| match t {
                0..90 => (true, 0),
                90..120 => (false, 0),
                130 => (true, -2),
                120..150 => (true, 0),
                _ => (false, 0),
            })
            .collect();
        let cfg = config_of(None, None, None);
        let curve = |button: u32| {
            let actions = analog_trigger_actions_of(&bindings, button, &on);
            let (mut ramp, mut rearm) = (Ramp::default(), Rearm::new());
            let mut last = 0.0;
            let mut out = Vec::new();
            for &(held, notches) in &pattern {
                // The title read last update's value (the event goes in at this update).
                let states: Vec<_> = actions
                    .iter()
                    .map(|&h| Some((on_there(h), if script(h) { last } else { 0.0 })))
                    .collect();
                let v = ramp.step(held, 1.0 / 60.0, notches, &cfg);
                assert!(!(held && rearm.observe(v, title_reads(&states))), "{button:#x}: a re-arm while the script's trigger rises");
                last = v;
                out.push(v);
            }
            out
        };
        let (l, r) = (curve(MOUSE_LEFT), curve(MOUSE_RIGHT));
        assert_eq!(l, r, "the same curve on both buttons");
        assert_eq!(l[89], 1.0, "held: up to the full press");
        assert!(l[119] > 0.6 && l[119] < 0.75, "let go: down slowly: {}", l[119]);
        assert!((l[131] - l[130]).abs() < 1e-6 && l[140] == l[130], "the wheel holds the value: {} {}", l[130], l[140]);
    }

    /// The safe drill's triggers (13/12): in its context `6603AD5F` (group `Minigame`) the right
    /// button is LT (`PAD_L2`) and the left one RT (`PAD_R2`): both are sent as values there
    /// (`crate::triggerpressure`); on foot, locked on a person or for a key that is not a
    /// trigger's, they stay keys.
    #[test]
    fn the_buttons_are_analog_triggers_only_in_a_minigame() {
        const MOUSE_LEFT: u32 = 0x1000;
        const MOUSE_RIGHT: u32 = 0x1001;
        const KEY_E: u32 = 0x45;
        const DRILL: u32 = 0x6603_ad5f;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        assert!(crate::inputrules::is_minigame(DRILL));
        assert!(analog_trigger_of(&bindings, MOUSE_RIGHT, &[ON_FOOT, DRILL]));
        assert!(analog_trigger_of(&bindings, MOUSE_LEFT, &[ON_FOOT, DRILL]));
        assert!(!analog_trigger_of(&bindings, KEY_E, &[ON_FOOT, DRILL]), "Y is a button");
        assert!(!analog_trigger_of(&bindings, MOUSE_RIGHT, &[ON_FOOT]), "on foot: the aim stays a key");
        assert!(!analog_trigger_of(&bindings, MOUSE_RIGHT, &[ON_FOOT, joaat("InteractionLockOn")]));
    }

    /// A half of a stick rides its stick's shared prompt route (13/12, family F5): under the reel's
    /// `CTX_REEL` prompt S goes to the reel's two halves (`RIGHT_AXIS_Y:DOWN` and `RIGHT_AXIS_DOWN_ONLY`,
    /// both `PAD_RY`), not to walking nor to the rod (`PAD_LY`); without the prompt S is every row's.
    #[test]
    fn a_half_of_a_stick_rides_its_sticks_reel_prompt() {
        const KEY_S: u32 = 0x53;
        const FISHING: u32 = 0xe12b_dd1b;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let row = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id}"));
        let on = [ON_FOOT, FISHING];
        let y_down = row("INPUT_MINIGAME_FISHING_RIGHT_AXIS_Y:DOWN");
        let only = row("INPUT_MINIGAME_FISHING_RIGHT_AXIS_DOWN_ONLY");
        let walk = row("INPUT_MOVE_UD:DOWN");
        let rod = row("INPUT_MINIGAME_FISHING_LEFT_AXIS_Y:DOWN");
        assert_eq!(only.keys[0], Some(KEY_S));
        let listens = |b: &Binding, p: u32| slot_params(b, Some(KEY_S), true).contains(&p);
        // No prompt: every row of S hears it.
        let p = route_param_with(KEY_S, &on, &[], 0);
        for b in [y_down, only, walk, rod] {
            assert!(listens(b, p), "{}", b.id);
        }
        // The reel's CTX_REEL prompt on screen: the reel stick only, both of its halves.
        let p = route_param_with(KEY_S, &on, &[(y_down.action_hash, 0)], 0);
        assert!(is_alias(p), "the prompt's alias: {p:#x}");
        assert!(listens(y_down, p) && listens(only, p));
        assert!(!listens(walk, p) && !listens(rod, p), "walking and the rod stay off");
    }

    /// A pad mirror pairs as its named twin (13/12, family F4): the hunter's RT 0x17DA4117 on the left
    /// button is the pad's R2, as INPUT_CONTEXT_RT, so it is with INPUT_CONTEXT_ACTION what the twin is
    /// (the reference layout's pair); a mirror whose twin is not on the key stays a conflict.
    #[test]
    fn a_mirror_row_inherits_its_pad_twins_pairings() {
        const MOUSE_LEFT: u32 = 0x1000;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id}"));
        let rt = find("0x17DA4117");
        assert_eq!(rt.keys, [Some(MOUSE_LEFT), None]);
        assert_eq!(rt.origin, "mirror");
        let action = find("INPUT_CONTEXT_ACTION");
        assert!(apparent(rt, action, MOUSE_LEFT).is_none(), "alone it is a real pair");
        let on_key: Vec<&Binding> = bindings.iter().filter(|b| b.keys.contains(&Some(MOUSE_LEFT))).collect();
        assert!(mirror_pairs_as_its_twin(&on_key, rt, action, MOUSE_LEFT));
        // Without a twin on the key (no named binding of the same pad button: INPUT_CONTEXT_RT, the
        // attack), no inheritance.
        let without: Vec<&Binding> = on_key.iter().copied().filter(|b| b.id == rt.id || same_pad_button(rt, b).is_none()).collect();
        assert!(!mirror_pairs_as_its_twin(&without, rt, action, MOUSE_LEFT));
        assert!(conflicts_of(&bindings).iter().all(|c| c.first != "0x17DA4117" && c.second != "0x17DA4117"));
    }

    /// 13/12 family F2 (`RE\minigames\certificacao`): the game's own actions on a trigger (aim,
    /// attack, lock-on) stay a key's 0/1 inside minigame contexts; only what the scripts read as a
    /// value (`INPUT_SCRIPT_*`, `INPUT_MINIGAME_*`) is a ramp.
    #[test]
    fn the_game_actions_on_a_trigger_stay_keys_in_a_minigame() {
        const MOUSE_LEFT: u32 = 0x1000;
        const MOUSE_RIGHT: u32 = 0x1001;
        let (b, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        for ctx in [
            0x4835_32c3u32, 0x5197_811d, 0x674c_40dd, 0x85cc_2f50, 0x9fd6_c80b, 0x9311_5be1, 0xbf89_d293, 0xab2b_3010, 0xc90e_fcc4,
            0x2d8a_f884, 0x3761_c5e5, 0x7e37_76ab, 0xb452_c1da, 0x58d7_da3c, 0xe2a0_c887, 0xdc45_d1f4,
        ] {
            assert!(!analog_trigger_of(&b, MOUSE_RIGHT, &[ON_FOOT, ctx]), "{ctx:08X}: the right button (AIM) is a key");
        }
        for ctx in [0xab2b_3010u32, 0xc90e_fcc4, 0x2d8a_f884, 0x3761_c5e5, 0x7e37_76ab, 0xdc45_d1f4] {
            assert!(!analog_trigger_of(&b, MOUSE_LEFT, &[ON_FOOT, ctx]), "{ctx:08X}: the left button (ATTACK) is a key");
        }
    }

    /// The script's triggers keep the partial pressure, and the re-arm reads only them (13/12
    /// family F2: the drill's INPUT_ATTACK leaves the list).
    #[test]
    fn the_script_triggers_stay_progressive() {
        const MOUSE_LEFT: u32 = 0x1000;
        const MOUSE_RIGHT: u32 = 0x1001;
        let (b, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        for ctx in [0x6603_ad5fu32, 0x8f9c_561c, 0x27d8_df74, 0x956d_3cae] {
            assert!(analog_trigger_of(&b, MOUSE_LEFT, &[ON_FOOT, ctx]), "{ctx:08X} left");
            assert!(analog_trigger_of(&b, MOUSE_RIGHT, &[ON_FOOT, ctx]), "{ctx:08X} right");
        }
        assert_eq!(
            analog_trigger_actions_of(&b, MOUSE_LEFT, &[ON_FOOT, 0x6603_ad5f]),
            vec![joaat("INPUT_SCRIPT_RT")],
            "the drill's left button: INPUT_ATTACK is not re-armed with it"
        );
    }

    /// [H] until the run B2 of family F2: the pool's unnamed cue trigger (0x4AE7569E) is held for
    /// a time (`000476:func_125168 @1253CB`), not read as a value: a key.
    #[test]
    fn the_pool_cue_is_a_key() {
        const MOUSE_LEFT: u32 = 0x1000;
        let (b, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        for ctx in [0x58d7_da3cu32, 0xb452_c1da, 0x52c2_5ae5] {
            assert!(!analog_trigger_of(&b, MOUSE_LEFT, &[ON_FOOT, ctx]), "{ctx:08X}");
        }
    }

    /// The special ability (eagle vision, 13/12, the player's choice): Caps and the mouse's
    /// second side button. Each slot is itself (no route, no alias), the button only with the
    /// device's mouse, and no other row has the button (the flashlight has the first). The key
    /// gets the title's own pad sequence as every key does: the chord `0xFBE1582A` of
    /// `PAD_L3+PAD_R3` that one key fires (action probe, partida 19:
    /// `value_from=[1] KEY_CAPITAL`, `PAD_L3=0.00, PAD_R3=0.00`).
    #[test]
    fn special_ability_is_on_caps_and_the_second_side_button() {
        const KEY_CAPITAL: u32 = 0x14;
        const MOUSE_EXTRABTN1: u32 = 0x1003;
        const MOUSE_EXTRABTN2: u32 = 0x1004;
        const CHORD: u32 = 0xfbe1_582a;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let special = bindings.iter().find(|b| b.id == "INPUT_SPECIAL_ABILITY").expect("INPUT_SPECIAL_ABILITY in the table");
        assert_eq!(special.action_hash, 0xcee1_2b50);
        assert_eq!(special.keys, [Some(KEY_CAPITAL), Some(MOUSE_EXTRABTN2)]);
        assert!(special.route.is_none() && special.prompt_route.is_none());
        assert_eq!(slot_params(special, Some(KEY_CAPITAL), true), vec![KEY_CAPITAL]);
        assert_eq!(slot_params(special, Some(MOUSE_EXTRABTN2), true), vec![MOUSE_EXTRABTN2]);
        assert!(slot_params(special, Some(MOUSE_EXTRABTN2), false).is_empty(), "no mapping without the device's mouse");
        assert_eq!(route_param_with(MOUSE_EXTRABTN2, &[ON_FOOT], &[], 0), MOUSE_EXTRABTN2);
        for (button, owner) in [(MOUSE_EXTRABTN1, "INPUT_WEAPON_SPECIAL"), (MOUSE_EXTRABTN2, "INPUT_SPECIAL_ABILITY")] {
            let rows: Vec<&str> =
                bindings.iter().filter(|b| b.keys.contains(&Some(button))).map(|b| b.id.as_str()).collect();
            assert_eq!(rows, vec![owner], "{button:#x}");
        }
        let p = plan(&|a| if a == special.action_hash { vec![CHORD] } else { vec![SEQ_DIRECT] }, &|_, _| None);
        let seqs: Vec<u32> = p.mappings.iter().filter(|m| m.0 == special.action_hash).map(|m| m.1).collect();
        assert!(!seqs.is_empty() && seqs.iter().all(|&s| s == CHORD), "the title's own sequence: {seqs:x?}");
    }

    /// `apply`'s count: the bindings whose keys differ from what went into
    /// the mapper (one key changed = 1; "restore all" = every changed one).
    #[test]
    fn changed_since_counts_bindings_with_other_keys() {
        let (mut bindings, _) = parse_default(DEFAULT_TSV);
        let before: HashMap<String, [Option<u32>; 2]> = bindings.iter().map(|b| (b.id.clone(), b.keys)).collect();
        assert_eq!(changed_since(&before, &bindings), 0);
        let one = if bindings[0].keys[0] == Some(0x55) { Some(0x56) } else { Some(0x55) };
        bindings[0].keys[0] = one;
        assert_eq!(changed_since(&before, &bindings), 1);
        bindings[1].keys = [None, None];
        let expected = 1 + usize::from(before[&bindings[1].id] != [None, None]);
        assert_eq!(changed_since(&before, &bindings), expected);
        // Back to what the mapper has: nothing to apply.
        for b in &mut bindings {
            b.keys = before[&b.id];
        }
        assert_eq!(changed_since(&before, &bindings), 0);
        // Nothing went in yet: every binding with a key counts.
        let with_key = bindings.iter().filter(|b| b.keys.iter().any(Option::is_some)).count();
        assert_eq!(changed_since(&HashMap::new(), &bindings), with_key);
    }

    /// btb_100's finding: `plan` wrote [`IN_MAPPER`] before the injection was
    /// known to be done, so an injection that stopped early (a source clash)
    /// left it saying the new keys were in and `apply` counted 0 changes.
    /// `plan` alone writes nothing; [`note_in_mapper`] (the injection done)
    /// writes the plan's keys, once. The only test that touches IN_MAPPER.
    #[test]
    fn only_a_done_injection_says_the_keys_are_in_the_mapper() {
        IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let generation_before = generation();
        let p = plan(&|_| vec![SEQ_DIRECT], &|_, _| None);
        assert!(!p.keys.is_empty());
        assert!(IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner()).is_empty(), "plan wrote IN_MAPPER");
        // The upstream review of larpcity/larp#2359 (also in btb_100's list): the
        // generation the Esc route follows moves only when keys go in.
        assert_eq!(generation(), generation_before);
        assert!(note_in_mapper(&p));
        assert_eq!(generation(), generation_before + 1);
        let noted = IN_MAPPER.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert_eq!(noted, p.keys.iter().cloned().collect::<HashMap<_, _>>());
        // The same keys again (the title compiling again): nothing new.
        assert!(!note_in_mapper(&p));
        assert_eq!(generation(), generation_before + 1);
    }

    /// The keys the mapper has replace the table's (an edit not applied yet
    /// is not seen); with nothing in the mapper yet, the table's.
    #[test]
    fn the_bindings_in_the_mapper_have_its_keys() {
        let (mut table, _) = parse_default(DEFAULT_TSV);
        let jump = table.iter().position(|b| b.id == "INPUT_JUMP").expect("INPUT_JUMP");
        let in_mapper: HashMap<String, [Option<u32>; 2]> = table.iter().map(|b| (b.id.clone(), b.keys)).collect();
        assert_eq!(with_keys_of(&table, &HashMap::new())[jump].keys, table[jump].keys);
        // Edited (set_key) but not applied: the mapper's key stays.
        let applied = table[jump].keys;
        table[jump].keys = [Some(0x51), None];
        assert_eq!(with_keys_of(&table, &in_mapper)[jump].keys, applied);
        assert_eq!(with_keys_of(&table, &HashMap::new())[jump].keys, [Some(0x51), None]);
    }

    /// The upstream review of larpcity/larp#2359, in btb_100's list too: an
    /// edit (`set_key`) not compiled yet must not move Esc. The edited table
    /// takes Esc off INPUT_FRONTEND_CANCEL; the Esc actions (of the keys in
    /// the mapper) keep it until those keys are in.
    #[test]
    fn esc_follows_the_mapper_not_the_edited_table() {
        let (mut table, _) = parse_default(DEFAULT_TSV);
        let cancel = joaat("INPUT_FRONTEND_CANCEL");
        let in_mapper: HashMap<String, [Option<u32>; 2]> = table.iter().map(|b| (b.id.clone(), b.keys)).collect();
        assert!(esc_cancel_actions_of(&with_keys_of(&table, &in_mapper)).contains(&cancel));
        let at = table.iter().position(|b| b.action_hash == cancel && b.keys.contains(&Some(KEY_ESCAPE))).expect("Esc on FRONTEND_CANCEL");
        table[at].keys = table[at].keys.map(|k| k.filter(|&k| k != KEY_ESCAPE));
        // Edited, not compiled: the mapper still has Esc there.
        assert!(esc_cancel_actions_of(&with_keys_of(&table, &in_mapper)).contains(&cancel));
        // Compiled (the plan's keys noted): Esc leaves it.
        let compiled: HashMap<String, [Option<u32>; 2]> = table.iter().map(|b| (b.id.clone(), b.keys)).collect();
        assert!(!esc_cancel_actions_of(&with_keys_of(&table, &compiled)).contains(&cancel));
    }

    /// btb_100's finding: `apply` with nothing changed (a key set and set
    /// back, "restore all" with every key at its default) still asked for
    /// the compile. 0 changes asks nothing; any change asks it. The only
    /// test that touches RECOMPILE.
    #[test]
    fn apply_without_a_change_asks_no_compile() {
        let _ = take_recompile();
        assert_eq!(queue_compile(0), None);
        assert!(!recompile_asked());
        assert_eq!(queued_changes(), 0);
        assert_eq!(queue_compile(2), Some(false));
        assert!(recompile_asked());
        assert_eq!(queued_changes(), 2);
        // Asked already, then a change undone: the compile asked stays asked.
        assert_eq!(queue_compile(0), None);
        assert!(recompile_asked());
        assert!(take_recompile());
        assert!(!recompile_asked());
    }

    /// The pad mirror (origin `mirror`) only goes in with the action's pad pair
    /// in the active resolver: with no pairs its rows get no mapping (no NONZERO
    /// stand-in, the 0x744AEDD7 case of a test run); with a pair they go in.
    #[test]
    fn mirror_rows_need_the_pad_pair() {
        let mirrored = |t: &Table| -> Vec<u32> {
            t.bindings
                .iter()
                .filter(|b| b.origin == "mirror" && b.keys.iter().any(Option::is_some))
                .map(|b| b.action_hash)
                .collect()
        };
        let without = plan(&|_| Vec::new(), &|_, _| None);
        let ours = mirrored(&table());
        assert!(!ours.is_empty(), "the default table has mirror rows");
        assert_eq!(without.mirror_without_pad, ours.len());
        let other_rows = |h: u32| table().bindings.iter().any(|b| b.action_hash == h && b.origin != "mirror");
        for m in &without.mappings {
            assert!(!ours.contains(&m.0) || other_rows(m.0), "mirror action {:#x} mapped without a pad pair", m.0);
        }
        let with = plan(&|_| vec![SEQ_DIRECT], &|_, _| None);
        assert_eq!(with.mirror_without_pad, 0);
        // (mouse keys go in only with LARP_NATIVE_KBM_MOUSE: count the keyboard ones)
        assert!(with.mappings.iter().filter(|m| ours.contains(&m.0)).count() > 0);
    }

    /// The 13th column (`rotulo`): the label of an action without a name and
    /// without a prompt text; empty for a named one.
    #[test]
    fn label_column_is_read() {
        let row = "InVehicle\t0x16C4FD80\t\t\t-\tPAD_R2\tInVehicle\t\t0\t\t\t\tRT action in the driver's seat\n";
        let (bindings, bad) = parse_default(row);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(bindings[0].label, "RT action in the driver's seat");
        let (table, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        let named = table.iter().find(|b| b.id == "INPUT_JUMP").expect("INPUT_JUMP");
        assert!(named.label.is_empty());
    }

    const KEY_Q: u32 = 0x51;
    const KEY_F: u32 = 0x46;
    const IN_VEHICLE: u32 = 0x579f_fac8;
    const ON_FOOT: u32 = 0xf5a6_38b9;

    /// Routes by context: Q of the car's radio reaches the mapper as
    /// one alias in a vehicle, the cover's Q as another one elsewhere; an
    /// unrouted Q binding is on both; a key without routes stays itself.
    #[test]
    fn route_chosen_by_context() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let radio = find("INPUT_VEH_OPEN_VEHICLE_MENU");
        let cover = find("INPUT_COVER");
        assert_eq!(radio.route.as_ref().map(Route::text).as_deref(), Some("579FFAC8"));
        assert_eq!(cover.route.as_ref().map(Route::text).as_deref(), Some("!579FFAC8"));
        let in_car = slot_param(radio, Some(KEY_Q), true);
        let on_foot = slot_param(cover, Some(KEY_Q), true);
        assert!(is_alias(in_car), "{in_car:#x}");
        assert!(is_alias(on_foot), "{on_foot:#x}");
        assert_ne!(in_car, on_foot);
        assert_eq!(route_param(KEY_Q, &[IN_VEHICLE], &[]), in_car);
        assert_eq!(route_param(KEY_Q, &[ON_FOOT], &[]), on_foot);
        assert_eq!(route_param(KEY_Q, &[], &[]), on_foot, "contexts not known: not in a vehicle");
        assert_eq!(route_param(KEY_F, &[IN_VEHICLE], &[]), KEY_F);
        // An unrouted binding of Q (the parachute's brake) is on the key and both aliases.
        if let Some(brake) = bindings.iter().find(|b| b.route.is_none() && b.keys.contains(&Some(KEY_Q))) {
            let params = slot_params(brake, Some(KEY_Q), true);
            assert!(params.contains(&KEY_Q) && params.contains(&in_car) && params.contains(&on_foot), "{}: {params:x?}", brake.id);
        }
        assert_eq!(alias_key(in_car), Some(KEY_Q));
    }

    /// The partner's menu in the car (10/12, log of the v1.3.1-rc.3 run at
    /// 07:59: Q went as the radio's alias, the HUD drew Q for "switch"): with
    /// `0x4C3E62D7` on top of InVehicle, Q goes to `INPUT_SWITCH_CHARACTER`'s
    /// alias (`!579FFAC8`); the car alone keeps the radio; on foot it is the
    /// same alias as before. A plain route is never overridden: the radar's
    /// ping on the left button (`3053AF51`) stays off while aiming
    /// (`99143149` owns it too).
    #[test]
    fn a_context_on_top_wins_over_a_base_route() {
        const PARTNER_MENU: u32 = 0x4c3e_62d7;
        const AIMING: u32 = 0x9914_3149;
        const MOUSE_LEFT: u32 = 0x1000;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let switch = slot_param(find("INPUT_SWITCH_CHARACTER"), Some(KEY_Q), true);
        let radio = slot_param(find("INPUT_VEH_OPEN_VEHICLE_MENU"), Some(KEY_Q), true);
        assert!(is_alias(switch) && is_alias(radio) && switch != radio, "{switch:#x} {radio:#x}");
        assert_eq!(route_param_with(KEY_Q, &[IN_VEHICLE], &[], 0), radio, "the car alone: the radio");
        assert_eq!(route_param_with(KEY_Q, &[IN_VEHICLE, PARTNER_MENU], &[], 0), switch, "the partner's menu on top");
        assert_eq!(route_param_with(KEY_Q, &[PARTNER_MENU, IN_VEHICLE], &[], 0), switch, "whatever the order");
        assert_eq!(route_param_with(KEY_Q, &[ON_FOOT, PARTNER_MENU], &[], 0), switch, "on foot: as before");
        assert_eq!(route_param_with(KEY_Q, &[ON_FOOT], &[], 0), switch, "on foot without the menu: as before");
        assert_eq!(route_param_with(MOUSE_LEFT, &[ON_FOOT, AIMING], &[], 0), MOUSE_LEFT, "a plain route stays the table's");
    }

    /// No `!` route of base contexts (group `MAIN`) hides an action of a
    /// context on top in a set measured on together (`keymap_contexts.tsv`):
    /// there the key reaches that action's alias. Plain routes name where
    /// the key goes and are left out.
    #[test]
    fn a_route_never_hides_an_action_of_a_context_on_top() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        assert!(
            measured_sets().iter().any(|s| s.contains(&0x4c3e_62d7) && s.contains(&IN_VEHICLE)),
            "the partner's menu in the car is a measured set"
        );
        let mut hidden = Vec::new();
        for set in measured_sets() {
            let tops: Vec<u32> = set.iter().copied().filter(|&c| !crate::inputrules::is_main(c)).collect();
            for b in &bindings {
                let Some(r) = b.route.as_ref().filter(|r| r.prompt.is_none() && r.state.is_none()) else {
                    continue;
                };
                let base_only = r.not && r.contexts.iter().all(|&c| crate::inputrules::is_main(c));
                if !base_only || !b.own_contexts.iter().any(|c| tops.contains(c)) {
                    continue;
                }
                for &k in b.keys.iter().flatten().filter(|&&k| r.applies_to(k)) {
                    let Some(alias) = alias_for(k, r) else { continue };
                    let got = route_param_with(k, set, &[], 0);
                    if got != alias {
                        let set_text = set.iter().map(|c| format!("{c:08X}")).collect::<Vec<_>>().join(",");
                        hidden.push(format!("{} {} in {set_text}: {} instead of {alias:#x}", key_name(k), b.id, key_name(got)));
                    }
                }
            }
        }
        assert!(hidden.is_empty(), "{hidden:?}");
    }

    /// The release goes where the press went, whatever the contexts then.
    #[test]
    fn release_goes_where_the_press_went() {
        let (bindings, _) = parse_default(DEFAULT_TSV);
        register_routes(&bindings);
        let memory = RouteMemory::new();
        let in_car = memory.param(KEY_Q, true, &[IN_VEHICLE], &[]);
        assert_ne!(in_car, KEY_Q);
        assert_eq!(memory.param(KEY_Q, false, &[ON_FOOT], &[]), in_car, "out of the car with Q held");
        let on_foot = memory.param(KEY_Q, true, &[ON_FOOT], &[]);
        assert_ne!(on_foot, in_car);
        assert_eq!(memory.param(KEY_Q, false, &[IN_VEHICLE], &[]), on_foot, "into the car with Q held");
        assert_eq!(memory.param(KEY_Q, false, &[IN_VEHICLE], &[]), KEY_Q, "a release with no press kept: the key");
        assert_eq!(memory.param(KEY_F, true, &[IN_VEHICLE], &[]), KEY_F);
        assert_eq!(memory.param(KEY_F, false, &[], &[]), KEY_F);
    }

    /// The door's lockpick prompt ("Arrombar") of `0x47496305` and of `0x28CA46BF`.
    const BOOT: u32 = 0x4749_6305;
    const TRUNK_X: u32 = 0x28ca_46bf;

    /// Route by prompt: F goes to the action whose prompt is on
    /// screen; with none, too old, or two, F stays F (entering the vehicle).
    #[test]
    fn route_by_prompt_on_screen() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let boot = find("0x47496305");
        assert_eq!(boot.prompt_route.as_ref().map(|(k, m)| (*k, m.as_str())), Some((KEY_F, "BLIP_STYLE_VEHICLE_STAT_ALM_ON")));
        let to_boot = slot_param(boot, Some(KEY_F), true);
        let to_trunk_x = slot_param(find("0x28CA46BF"), Some(KEY_F), true);
        assert!(is_alias(to_boot) && to_boot != to_trunk_x);
        // its other key is not routed
        assert_eq!(slot_param(boot, Some(0x45), true), 0x45);
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(BOOT, 40_000)]), to_boot, "the prompt on screen");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(TRUNK_X, 0)]), to_trunk_x);
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[]), KEY_F, "no prompt: the table's own (enter the vehicle)");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(BOOT, PROMPT_WINDOW_US + 1)]), KEY_F, "a prompt too old");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(BOOT, 10_000), (TRUNK_X, 20_000)]), to_trunk_x, "@shown prompt wins over 250ms prompt");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(TRUNK_X, 20_000), (joaat("INPUT_SHOP_SPECIAL"), 20_000)]), KEY_F, "two @shown prompts: the table's own");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(0x1234_5678, 0)]), KEY_F, "a prompt of another action");
        // exclusive: entering the vehicle (F, no route) is not on the prompt aliases
        let enter = slot_params(find("INPUT_ENTER"), Some(KEY_F), true);
        assert!(enter == vec![KEY_F], "INPUT_ENTER: {enter:x?}");
    }

    /// The release of a key routed by prompt goes where the press went, the
    /// prompt gone or not.
    /// Column 16's `@ctx=`: the lock-on's prompt (built once, kept on
    /// screen) counts while the lock-on context is on and only once built
    /// since it came on; off at once without it; `@MS` and the plain rule as before.
    #[test]
    fn a_prompt_route_can_last_while_its_context_is_on() {
        const LOCK: u32 = 0xbf02_50a2;
        const ON_FOOT: u32 = 0xf5a6_38b9;
        assert_eq!(parse_prompt_rule("@ctx=BF0250A2"), (String::new(), None, Some(vec![LOCK])));
        assert_eq!(parse_prompt_rule("@1200"), (String::new(), Some(1_200_000), None));
        assert_eq!(parse_prompt_rule("BLIP_X"), ("BLIP_X".to_owned(), None, None));
        assert_eq!(parse_prompt_rule("CTX_A|CTX_B@ctx=BF0250A2,579FFAC8"), ("CTX_A|CTX_B".to_owned(), None, Some(vec![LOCK, 0x579f_fac8])));
        let lock_on_for_3s = |c: u32| (c == LOCK).then_some(3_000_000);
        let ctx = Some(&[LOCK][..]);
        // 07:51:04.398 built, 07:51:05.611 F: 1.21 s later, the lock still on.
        assert!(prompt_shown_with(1_213_000, 1_200_000, ctx, &[ON_FOOT, LOCK], &lock_on_for_3s));
        assert!(!prompt_shown_with(1_213_000, 1_200_000, None, &[ON_FOOT, LOCK], &lock_on_for_3s), "the old 1.2 s window");
        // Off at once when the lock ends, however recent the prompt.
        assert!(!prompt_shown_with(10_000, 1_200_000, ctx, &[ON_FOOT], &lock_on_for_3s));
        // A prompt of an earlier lock-on (built before this one came on) does not count.
        assert!(!prompt_shown_with(4_000_000, 1_200_000, ctx, &[ON_FOOT, LOCK], &lock_on_for_3s));
        // The contexts not read: no time, not shown.
        assert!(!prompt_shown_with(10_000, 1_200_000, ctx, &[ON_FOOT, LOCK], &|_| None));
    }

    /// Column 16's `@shown`: the prompt counts as on screen while the
    /// contexts it was built in (the base ones left out) all stay on, with no
    /// context listed in the table: the lock-on's DISPENSAR built while
    /// aiming (PrecisionAimContext, 07:58:07) and R 2 s later = the route.
    #[test]
    fn a_shown_prompt_lasts_while_the_contexts_it_was_built_in_stay_on() {
        const AIM: u32 = 0x9e5e_209e;
        const LOCK: u32 = 0xbf02_50a2;
        const ON_FOOT: u32 = 0xf5a6_38b9;
        assert_eq!(parse_prompt_rule("@shown"), (String::new(), None, Some(Vec::new())));
        assert_eq!(build_contexts(&[ON_FOOT, AIM]), vec![AIM]);
        assert_eq!(build_contexts(&[ON_FOOT, 0x579f_fac8]), Vec::<u32>::new());
        let on_for = |c: u32| match c {
            AIM => Some(5_000_000),
            LOCK => Some(1_000_000),
            _ => Some(60_000_000),
        };
        let w = PROMPT_WINDOW_US;
        // Built while aiming, R 2 s later, still aiming: shown.
        assert!(shown_while_built(2_000_000, w, &[AIM], &[ON_FOOT, AIM], &on_for));
        // The aim let go: off at once.
        assert!(!shown_while_built(50_000, w, &[AIM], &[ON_FOOT], &on_for));
        // Built while aiming AND locked on; the lock went off (then on again 1 s ago): not shown.
        assert!(!shown_while_built(2_000_000, w, &[AIM, LOCK], &[ON_FOOT, AIM, LOCK], &on_for));
        // Built with only the base contexts on: the common window.
        assert!(shown_while_built(w, w, &[], &[ON_FOOT], &on_for));
        assert!(!shown_while_built(w + 1, w, &[], &[ON_FOOT], &on_for));
    }

    #[test]
    fn prompt_route_release_goes_where_the_press_went() {
        let (bindings, _) = parse_default(DEFAULT_TSV);
        register_routes(&bindings);
        let memory = RouteMemory::new();
        let pressed = memory.param(KEY_F, true, &[ON_FOOT], &[(BOOT, 0)]);
        assert_ne!(pressed, KEY_F);
        assert_eq!(memory.param(KEY_F, false, &[ON_FOOT], &[]), pressed, "the prompt went away with F held");
        let plain = memory.param(KEY_F, true, &[ON_FOOT], &[]);
        assert_eq!(plain, KEY_F);
        assert_eq!(memory.param(KEY_F, false, &[ON_FOOT], &[(BOOT, 0)]), KEY_F, "a prompt came up with F held");
    }

    /// A prompt with a marker is noted only with the rule's marker in its text; `@shown` notes any build.
    #[test]
    fn prompt_noted_only_with_its_marker() {
        let (bindings, _) = parse_default(DEFAULT_TSV);
        register_routes(&bindings);
        assert!(prompt_watched(BOOT));
        assert!(prompt_watched(TRUNK_X));
        assert!(!prompt_watched(0x1234_5678));
        note_prompt(BOOT, "Esvaziar porta-malas");
        assert!(prompts_seen().iter().all(|&(a, _)| a != BOOT), "no marker: not on screen");
        note_prompt(BOOT, "~BLIP_STYLE_VEHICLE_STAT_ALM_ON~~s~  Arrombar");
        assert!(prompts_seen().iter().any(|&(a, ago)| a == BOOT && ago < PROMPT_WINDOW_US));
        note_prompt(TRUNK_X, "Esvaziar porta-malas");
        assert!(prompts_seen().iter().any(|&(a, ago)| a == TRUNK_X && ago < PROMPT_WINDOW_US));
    }

    /// The shared rules by `PromptId=CTX_*` (data extracted by btb_100; 09/12):
    /// with the prompt the key goes only to the rule's action, without it the
    /// slot is where it was (Q: the context route on foot; the right button:
    /// the button itself), and the conflict rule sees it there as before.
    #[test]
    fn shared_prompt_routes_keep_the_key() {
        const MOUSE_RIGHT: u32 = 0x1001;
        const KEY_A: u32 = 0x41;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let aim = find("INPUT_AIM");
        assert!(aim.prompt_shared);
        assert_eq!(aim.prompt_route.as_ref().map(|(k, _)| *k), Some(MOUSE_RIGHT));
        let params = slot_params(aim, Some(MOUSE_RIGHT), true);
        assert!(params.contains(&MOUSE_RIGHT), "without the prompt the right button still aims: {params:?}");
        assert!(params.iter().any(|&p| is_alias(p)), "and the prompt's alias: {params:?}");
        let info = find("INPUT_INTERACT_LOCKON_TARGET_INFO");
        assert!(info.prompt_shared);
        let on_foot_q = route_param_with(KEY_Q, &[ON_FOOT], &[], 0);
        assert_ne!(on_foot_q, KEY_Q, "Q on foot goes by its context route");
        let params = slot_params(info, Some(KEY_Q), true);
        assert!(params.contains(&on_foot_q), "the species info keeps Q on foot: {params:?}");
        let with_prompt = route_param_with(KEY_Q, &[ON_FOOT], &[(info.action_hash, 0)], 0);
        assert!(params.contains(&with_prompt) && with_prompt != on_foot_q, "CTX_BACK: Q only to the species info");
        let reel = find("INPUT_MINIGAME_FISHING_RIGHT_AXIS_X:LEFT");
        assert!(reel.prompt_shared);
        assert!(slot_params(reel, Some(KEY_A), true).contains(&KEY_A));
        assert!(marker_matches("PromptId=CTX_AIM|PromptId=CTX_GRIP", "~INPUT_AIM|PromptId=CTX_GRIP,Gutter~"));
        assert!(!marker_matches("PromptId=CTX_AIM", "~INPUT_AIM|PromptId=CTX_PROLO_AIM~"), "CTX_AIM is not CTX_PROLO_AIM");
        assert!(marker_matches("", "anything"));
    }

    /// The context tree of the native rule (log only): every context of the
    /// table's column 10 is in it, no cycle, and a measured pair (F entered
    /// the car and punched it, partida 15) is in one context of the tree.
    #[test]
    fn context_tree_explains_a_measured_pair() {
        let tree = context_tree();
        assert_eq!(tree.len(), 508);
        let (bindings, _) = parse_default(DEFAULT_TSV);
        // 0x56F093FA (INPUT_CONTEXT_Y's column 10, also in keymap_context_actions.tsv) is not in the
        // extraction the tree is made from (RE\ui\g6ctl 000000): a row of the table edited by hand.
        const NOT_IN_THE_EXTRACTION: [u32; 1] = [0x56f0_93fa];
        for b in &bindings {
            for c in b.own_contexts.iter().filter(|c| !NOT_IN_THE_EXTRACTION.contains(c)) {
                assert!(tree.contains_key(c), "{}: context {c:08X} not in the tree", b.id);
            }
        }
        assert!(native_together(joaat("INPUT_ENTER"), joaat("INPUT_MELEE_ATTACK")).is_some());
        let list = native_candidates(&bindings);
        eprintln!("native candidates (log only): {}", list.len());
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id}"));
        assert!(list.iter().all(|(_, a, b, _)| !on_together(find(a), find(b))), "only pairs the table calls apart");
    }

    /// A rule with a window of its own (`KEY:MARKER@MS`: the jet-ski's
    /// INPUT_VEH_DETACH on O, 750 ms, no marker): its prompt counts for that
    /// long; the other rules keep the common 250 ms. Without its prompt, O
    /// is the trailer's detach (0x5D1BFA76), which is never on the alias.
    #[test]
    fn prompt_rule_window_of_its_own() {
        const KEY_O: u32 = 0x4f;
        const DETACH: u32 = joaat("INPUT_VEH_DETACH");
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let detach = find("INPUT_VEH_DETACH");
        assert_eq!(detach.prompt_route.as_ref().map(|(k, m)| (*k, m.as_str())), Some((KEY_O, "@750")));
        assert_eq!(prompt_window(DETACH), 750_000);
        assert_eq!(prompt_window(BOOT), PROMPT_WINDOW_US, "the other rules keep the common window");
        let to_detach = slot_param(detach, Some(KEY_O), true);
        assert!(is_alias(to_detach), "{to_detach:#x}");
        assert_eq!(route_param(KEY_O, &[IN_VEHICLE], &[(DETACH, 600_000)]), to_detach, "600 ms: still on screen for this rule");
        assert_eq!(route_param(KEY_O, &[IN_VEHICLE], &[(DETACH, 750_001)]), KEY_O, "past its window: the trailer's detach");
        assert_eq!(route_param(KEY_O, &[IN_VEHICLE], &[]), KEY_O, "no prompt: the trailer's detach");
        assert_eq!(route_param(KEY_F, &[ON_FOOT], &[(BOOT, 300_000)]), KEY_F, "300 ms is past the common window");
        assert_eq!(slot_params(find("0x5D1BFA76"), Some(KEY_O), true), vec![KEY_O], "the trailer's detach is not on the alias");
    }

    /// The state route's grammar (column 15 `[KEY:][!]state:NAME[;contexts]`):
    /// the key it names, its bit, its contexts; malformed text is no route.
    #[test]
    fn state_route_parses_and_holds() {
        use crate::input_state::{ARMED, PLAY};
        const MOUSE_RIGHT: u32 = 0x1001;
        const KEY_UP: u32 = 0x26;
        let r = Route::parse("MOUSE_RIGHT:!state:armed;579FFAC8").expect("a state route");
        assert_eq!(r.state, Some(StateRoute { name: "armed", bit: ARMED, not: true, key: Some(MOUSE_RIGHT) }));
        assert_eq!((r.not, r.contexts.as_slice(), r.prompt), (false, &[IN_VEHICLE][..], None));
        assert_eq!(Route::parse(&r.text()).as_ref(), Some(&r), "{}", r.text());
        assert!(r.applies_to(MOUSE_RIGHT) && !r.applies_to(KEY_UP));
        assert!(r.holds_state(&[IN_VEHICLE], PLAY));
        assert!(!r.holds_state(&[IN_VEHICLE], PLAY | ARMED));
        assert!(!r.holds_state(&[ON_FOOT], PLAY), "its context off");
        assert!(!r.holds_state(&[], 0), "contexts not known: not in a vehicle");
        let plain = Route::parse("state:armed").expect("no key, no contexts");
        assert_eq!(plain.state.map(|s| (s.key, s.not)), Some((None, false)));
        assert!(plain.contexts.is_empty() && plain.applies_to(KEY_UP) && plain.applies_to(MOUSE_RIGHT));
        assert!(plain.holds_state(&[], ARMED) && !plain.holds_state(&[IN_VEHICLE], PLAY));
        assert_eq!(plain.text(), "state:armed");
        let off_car = Route::parse("state:armed;!579FFAC8").expect("negated contexts");
        assert!(off_car.holds_state(&[ON_FOOT], ARMED) && !off_car.holds_state(&[IN_VEHICLE], ARMED));
        for bad in ["state:", "state:nadando", "!state:xyz", "KEY_XYZZY:state:armed", "MOUSE_RIGHT!state:armed", "state:armed;", "state:armed;zz"] {
            assert_eq!(Route::parse(bad), None, "{bad}");
        }
        // A context route has no state part: it never holds as one, it is for every key.
        let ctx = Route::parse("579FFAC8").expect("a context route");
        assert!(ctx.state.is_none() && !ctx.holds_state(&[IN_VEHICLE], ARMED) && ctx.applies_to(KEY_UP));
    }

    /// The right button by the player's state (a test run proved `armed`
    /// at the weapon wheel's choice in the car): in the car armed it aims
    /// (`VEH_AIM`, `VEH_CAR_AIM`, `VEH_PASSENGER_AIM`, `VEH_BOAT_AIM` on one
    /// exclusive alias), even with a person's prompt on screen; unarmed it
    /// interacts (`INTERACT_LOCKON_VEH` alone on another); out of the car the
    /// button is itself; the up arrow interacts armed or not.
    #[test]
    fn right_button_routed_by_the_player_state() {
        use crate::input_state::{ARMED, DRIVEBY, HELD, PLAY};
        const MOUSE_RIGHT: u32 = 0x1001;
        const KEY_UP: u32 = 0x26;
        const LOCKON_VEH: u32 = joaat("INPUT_INTERACT_LOCKON_VEH");
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let veh = find("INPUT_INTERACT_LOCKON_VEH");
        assert!(veh.prompt_route.is_none(), "the prompt route LBLIP_ is gone");
        assert_eq!(veh.route, Route::parse("MOUSE_RIGHT:!state:armed;579FFAC8"));
        let interact = slot_param(veh, Some(MOUSE_RIGHT), true);
        assert!(is_alias(interact), "{interact:#x}");
        assert_eq!(slot_params(veh, Some(MOUSE_RIGHT), true), vec![interact]);
        assert_eq!(slot_params(veh, Some(KEY_UP), true), vec![KEY_UP], "the up arrow is not routed");
        let aim = slot_param(find("INPUT_VEH_AIM"), Some(MOUSE_RIGHT), true);
        assert!(is_alias(aim) && aim != interact, "{aim:#x}");
        for id in ["INPUT_VEH_AIM", "INPUT_VEH_CAR_AIM", "INPUT_VEH_PASSENGER_AIM", "INPUT_VEH_BOAT_AIM"] {
            assert_eq!(slot_params(find(id), Some(MOUSE_RIGHT), true), vec![aim], "{id}: only on the armed alias");
        }
        // Exclusive: an unrouted binding of the button stays off the state aliases. INPUT_AIM's
        // shared prompt rule (09/12, CTX_AIM/CTX_GRIP/CTX_PROLO_AIM, data extracted by btb_100) puts
        // it on its prompt's alias too, and on the button itself as before.
        let aim_params = slot_params(find("INPUT_AIM"), Some(MOUSE_RIGHT), true);
        assert_eq!(aim_params.len(), 2, "{aim_params:?}");
        assert!(is_alias(aim_params[0]) && aim_params[0] != aim && aim_params[0] != interact, "{aim_params:?}");
        assert_eq!(aim_params[1], MOUSE_RIGHT);
        let car = [IN_VEHICLE];
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[], PLAY | ARMED), aim);
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[], PLAY), interact);
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[(LOCKON_VEH, 0)], PLAY | ARMED), aim, "armed always aims");
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[(LOCKON_VEH, 0)], PLAY), interact);
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[], PLAY | HELD | DRIVEBY), interact, "only `armed` decides");
        assert_eq!(route_param_with(MOUSE_RIGHT, &car, &[], 0), interact, "state not read: unarmed");
        assert_eq!(route_param_with(MOUSE_RIGHT, &[ON_FOOT], &[], PLAY | ARMED), MOUSE_RIGHT, "on foot: the button itself");
        assert_eq!(route_param_with(MOUSE_RIGHT, &[ON_FOOT], &[], PLAY), MOUSE_RIGHT);
        assert_eq!(route_param_with(KEY_UP, &car, &[], PLAY | ARMED), KEY_UP);
        // The release goes where the press went (the tests' state: not read, unarmed).
        let memory = RouteMemory::new();
        assert_eq!(memory.param(MOUSE_RIGHT, true, &car, &[]), interact);
        assert_eq!(memory.param(MOUSE_RIGHT, false, &[ON_FOOT], &[]), interact, "out of the car with the button held");
        assert_eq!(memory.param(MOUSE_RIGHT, true, &[ON_FOOT], &[]), MOUSE_RIGHT);
        assert_eq!(memory.param(MOUSE_RIGHT, false, &car, &[]), MOUSE_RIGHT, "into the car with it held");
        // The wheel is routed as the buttons (09/12, falhas-roteiro-2.md falha 1): the radar's
        // places (INPUT_POI_CYCLE_*, `!632DF0AF`) take it only outside the weapon wheel, so in
        // the weapon wheel the notch goes as itself, where the page items are and the radar's are not.
        const WEAPON_WHEEL: u32 = 0x632d_f0af;
        let poi = memory.param(0x1008, true, &[ON_FOOT], &[]);
        assert!(is_alias(poi) && alias_key(poi) == Some(0x1008), "{poi:#x}");
        assert_eq!(memory.param(0x1008, false, &[ON_FOOT, WEAPON_WHEEL], &[]), poi, "released where it was pressed");
        assert_eq!(memory.param(0x1008, true, &[ON_FOOT, WEAPON_WHEEL], &[]), 0x1008);
        assert_eq!(memory.param(0x1008, false, &[ON_FOOT], &[]), 0x1008);
        assert_eq!(slot_params(find("INPUT_POI_CYCLE_PREV"), Some(0x1008), true), vec![poi], "the radar only on the alias");
        // The wheel's unrouted actions are on the wheel AND on its alias (the scope,
        // the accurate aim): outside the weapon wheel the notch goes as the alias.
        for (id, notch) in [("INPUT_TOGGLE_WEAPON_SCOPE", 0x1008), ("INPUT_ACCURATE_AIM", 0x1009)] {
            let alias = memory.param(notch, true, &[ON_FOOT], &[]);
            let _ = memory.param(notch, false, &[ON_FOOT], &[]);
            assert!(is_alias(alias) && alias_key(alias) == Some(notch), "{id}: {alias:#x}");
            let params = slot_params(find(id), Some(notch), true);
            assert!(params.contains(&notch) && params.contains(&alias), "{id}: {params:?}");
        }
        // The buttons keep their routes exclusive: the left button's attack is not on
        // the ping's radar alias (`3053AF51`).
        let attack = slot_params(find("INPUT_ATTACK"), Some(0x1000), true);
        let ping = slot_param(find("INPUT_PING_SP"), Some(0x1000), true);
        assert!(attack.len() == 1 && attack[0] != ping && alias_key(attack[0]) == Some(0x1000), "{attack:?}");
        assert!(
            slot_params(find("INPUT_HUD_QUICK_SELECT_PREV_ITEM"), Some(0x1008), true).contains(&0x1008),
            "the page item on the wheel itself"
        );
        // The LBLIP_ rule is gone; the one route by prompt on the button is INPUT_AIM's shared
        // CTX_AIM/CTX_GRIP/CTX_PROLO_AIM rule (09/12, data extracted by btb_100).
        assert!(
            aliases_of_key(MOUSE_RIGHT).iter().all(|(_, r)| r.prompt.is_none_or(|a| a == joaat("INPUT_AIM"))),
            "no other route by prompt on the button"
        );
        assert!(alias_key(aim) == Some(MOUSE_RIGHT) && alias_key(interact) == Some(MOUSE_RIGHT));
    }

    /// The routes of column 15 name only contexts of `crate::inputrules`'
    /// table: a route on a context the rules do not know would never hold.
    #[test]
    fn routes_name_known_contexts() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        assert!(bindings.iter().any(|b| b.route.is_some()), "no route read");
        let unknown: Vec<String> = bindings
            .iter()
            .filter_map(|b| b.route.as_ref().map(|r| (b, r)))
            .flat_map(|(b, r)| r.contexts.iter().map(move |&h| (b, h)))
            .filter(|&(_, h)| crate::inputrules::context(h).is_none())
            .map(|(b, h)| format!("{} {h:08X}", b.id))
            .collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    /// No alias is a key a keyboard sends or the remapping screen offers:
    /// the title's key table names none of them, none is a key Windows
    /// gives a meaning (the ranges kept out, each with why), no row of the
    /// default table uses one, and the nine first are the old 0x97..=0x9F
    /// (the aliases given before keep their value). 09/12: 24 (the 18 were
    /// used up), the six new ones reserved by Windows or OEM of no PC layout.
    #[test]
    fn aliases_are_no_real_key() {
        // Kept out (learn.microsoft.com "Virtual-Key Codes"):
        let kept_out: [(std::ops::RangeInclusive<u32>, &str); 11] = [
            (0x88..=0x8F, "Reserved (the UI navigation keys of newer SDKs, from the pad)"),
            (0xC1..=0xC2, "Reserved: VK_ABNT_C1/C2 of the Brazilian ABNT2 keyboard"),
            (0xC3..=0xDA, "VK_GAMEPAD_*: the pad's buttons"),
            (0x92..=0x96, "OEM specific (0x92 = KEY_NUMPADEQUALS in the title's table)"),
            (0xE8..=0xE8, "KEY_ESC_GAME: the pause's Esc"),
            (0x00..=0x07, "the mouse's virtual keys and VK_CANCEL"),
            (0x0A..=0x0B, "Reserved, but larp_game::prompts' WHEEL_UP_KEY/WHEEL_DOWN_KEY (the wheel's stand-ins)"),
            (0xA6..=0xB7, "VK_BROWSER_*, VK_VOLUME_*, VK_MEDIA_*, VK_LAUNCH_*: a keyboard's extra keys"),
            (0xE1..=0xE1, "OEM specific: VK_OEM_AX of the Japanese AX keyboard"),
            (0xE5..=0xE7, "VK_PROCESSKEY (the IME), OEM, VK_PACKET (Unicode input): sent"),
            (0xF0..=0xF5, "OEM specific: the Japanese keyboards' keys (the title's KEY_RAGE_EXTRA1..4)"),
        ];
        assert_eq!(ALIAS_CODES.len(), 38);
        assert_eq!(ALIAS_CODES[..9], [0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d, 0x9e, 0x9f]);
        // Windows' table: "Unassigned" (0x97..=0x9F, 0x0E..=0x0F),
        // "Undefined" (0x3A..=0x40), "Reserved" (0x5E, 0xB8..=0xB9, 0xE0,
        // 0xFC VK_NONAME), "OEM specific" 0xE3..=0xE4, 0xE9..=0xEF (Nokia/Ericsson),
        // and unused legacy keys 0xF6..=0xFB (Attn..Zoom).
        let unused = |p: u32| {
            (0x97..=0x9F).contains(&p)
                || (0x3A..=0x40).contains(&p)
                || (0x0E..=0x0F).contains(&p)
                || (0xE9..=0xEF).contains(&p)
                || (0xF6..=0xFB).contains(&p)
                || [0x5E, 0xB8, 0xB9, 0xE0, 0xFC, 0xE3, 0xE4].contains(&p)
        };
        for (i, &p) in ALIAS_CODES.iter().enumerate() {
            assert!(p < 0x100 && p != KEY_ESCAPE && p != KEY_ESC_GAME, "{p:#x}");
            assert!(!ALIAS_CODES[..i].contains(&p), "{p:#x} twice");
            assert!(unused(p), "{p:#x}: not in a range Windows leaves unassigned, undefined or reserved");
            assert!(
                p != u32::from(larp_game::prompts::WHEEL_UP_KEY) && p != u32::from(larp_game::prompts::WHEEL_DOWN_KEY),
                "{p:#x} is a wheel stand-in"
            );
            if let Some((_, why)) = kept_out.iter().find(|(r, _)| r.contains(&p)) {
                panic!("{p:#x} is kept out: {why}");
            }
            assert!(inputnames::first_name(p).is_none(), "{p:#x} has a name in the title's key table");
        }
        assert!(bindable_keys().iter().all(|(p, _)| !is_alias(*p)));
        let (bindings, _) = parse_default(DEFAULT_TSV);
        assert!(
            bindings.iter().all(|b| b.keys.iter().flatten().all(|k| !is_alias(*k))),
            "a key of the table is an alias"
        );
    }

    /// 09/12 (the load log: "no alias left" for `INPUT_REGULAR_RADAR`'s C):
    /// every routed key of the default table gets its alias, and each
    /// alias's icon shows the key it stands for (as 0xE8 shows Esc).
    #[test]
    fn every_route_of_the_table_has_an_alias_drawn_as_its_key() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let mut routed = 0;
        for b in &bindings {
            for &k in b.keys.iter().flatten() {
                let wants = b.prompt_route.as_ref().is_some_and(|(pk, _)| *pk == k)
                    || b.route.as_ref().is_some_and(|r| r.applies_to(k));
                if !wants || (k >= 0x100 && !routable_mouse(k)) || k == KEY_ESCAPE || k == KEY_ESC_GAME {
                    continue;
                }
                routed += 1;
                let alias = routed_param(b, k).unwrap_or_else(|| panic!("{} {}: no alias", b.id, key_name(k)));
                assert!(is_alias(alias) && alias_key(alias) == Some(k), "{} {alias:#x}", b.id);
                let (shown, key) = (larp_game::prompts::native_label(alias), larp_game::prompts::native_label(k));
                assert!(shown.is_some() && shown == key, "{} {alias:#x}: {shown:?}, the key {key:?}", b.id);
            }
        }
        assert!(routed > 0, "no route read");
        let given = ALIASES.lock().unwrap_or_else(|e| e.into_inner()).len();
        assert!(given <= ALIAS_CODES.len(), "{given} aliases");
    }

    /// 09/12, user's request: the left button sets the destination
    /// (`INPUT_PING_SP`, R3 of the radar mode) while Z is held (the radar
    /// mode 0x3053AF51, measured in play-v130rc1.log.err: on ~300 ms after Z
    /// on foot and in the car, off at the release). Only then: there the
    /// button's alias has only `INPUT_PING_SP` (attack and the rest stay on
    /// the button itself), and without the radar mode the button goes as
    /// itself (no destination on a shot).
    #[test]
    fn left_button_sets_the_destination_only_with_the_radar_mode() {
        const MOUSE_LEFT: u32 = 0x1000;
        const KEY_N: u32 = 0x4e;
        const RADAR_MODE: u32 = 0x3053_af51;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let ping = find("INPUT_PING_SP");
        assert_eq!(ping.keys, [Some(KEY_N), Some(MOUSE_LEFT)]);
        assert_eq!(ping.route.as_ref().map(Route::text).as_deref(), Some("3053AF51"));
        let to_ping = route_param(MOUSE_LEFT, &[ON_FOOT, RADAR_MODE], &[]);
        assert!(is_alias(to_ping) && alias_key(to_ping) == Some(MOUSE_LEFT), "{to_ping:#x}");
        assert_eq!(route_param(MOUSE_LEFT, &[IN_VEHICLE, RADAR_MODE], &[]), to_ping, "in the car too");
        assert_eq!(route_param(MOUSE_LEFT, &[ON_FOOT], &[]), MOUSE_LEFT);
        assert_eq!(route_param(MOUSE_LEFT, &[IN_VEHICLE], &[]), MOUSE_LEFT);
        assert_eq!(slot_params(ping, Some(MOUSE_LEFT), true), vec![to_ping]);
        let attack = slot_params(find("INPUT_ATTACK"), Some(MOUSE_LEFT), true);
        assert!(attack.len() == 1 && attack[0] != to_ping && alias_key(attack[0]) == Some(MOUSE_LEFT), "the attack stays off the radar alias: {attack:?}");
        let n = route_param(KEY_N, &[ON_FOOT, RADAR_MODE], &[]);
        assert!(is_alias(n) && alias_key(n) == Some(KEY_N), "{n:#x}");
        assert_eq!(route_param(KEY_N, &[ON_FOOT], &[]), KEY_N);
    }

    /// 09/12, user's request ("AEROSTATO" in the car, 20:04:29: only
    /// InVehicle on, C did nothing): C holds the focus
    /// (`INPUT_FOCUS_CAM_HOLD`, route `!3053AF51`) on foot AND in the car,
    /// as R3 on the pad, with `INPUT_LOOK_BEHIND` (same R3 source, no route)
    /// on the same alias: the title tells hold-to-focus from looking
    /// behind as with the pad. In the radar mode C is `INPUT_REGULAR_RADAR`'s
    /// (the complement `3053AF51`), which now has its alias.
    #[test]
    fn c_focuses_in_the_car_too() {
        const KEY_C: u32 = 0x43;
        const RADAR_MODE: u32 = 0x3053_af51;
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        register_routes(&bindings);
        let find = |id: &str| bindings.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} in the table"));
        let focus = find("INPUT_FOCUS_CAM_HOLD");
        assert_eq!(focus.route.as_ref().map(Route::text).as_deref(), Some("!3053AF51"));
        let to_focus = slot_param(focus, Some(KEY_C), true);
        assert!(is_alias(to_focus), "{to_focus:#x}");
        assert_eq!(route_param(KEY_C, &[IN_VEHICLE], &[]), to_focus, "in the car");
        assert_eq!(route_param(KEY_C, &[ON_FOOT], &[]), to_focus, "on foot");
        let look_behind = slot_params(find("INPUT_LOOK_BEHIND"), Some(KEY_C), true);
        assert!(look_behind.contains(&to_focus), "look behind on the focus alias too: {look_behind:x?}");
        let radar = find("INPUT_REGULAR_RADAR");
        assert_eq!(radar.route.as_ref().map(Route::text).as_deref(), Some("3053AF51"));
        let to_radar = slot_param(radar, Some(KEY_C), true);
        assert!(is_alias(to_radar) && to_radar != to_focus, "{to_radar:#x}");
        assert_eq!(route_param(KEY_C, &[IN_VEHICLE, RADAR_MODE], &[]), to_radar);
        assert!(look_behind.contains(&to_radar), "{look_behind:x?}");
    }

    /// Measured in a test run: with only OnFoot on top, one F gave INPUT_ENTER and
    /// INPUT_MELEE_ATTACK `just_pressed` (the character punched the car): the
    /// pair is measured, and the classic layout's F to enter with the default PC layout's F of the melee
    /// attack is a real conflict again if the table ever puts it back.
    #[test]
    fn enter_and_melee_attack_on_one_key_is_a_real_conflict() {
        let (mut bindings, _) = parse_default(DEFAULT_TSV);
        let enter = bindings.iter().find(|b| b.id == "INPUT_ENTER").expect("INPUT_ENTER");
        let enter_key = enter.keys[0].expect("a key to enter");
        assert!(on_together(enter, bindings.iter().find(|b| b.id == "INPUT_MELEE_ATTACK").expect("INPUT_MELEE_ATTACK")));
        let i = bindings.iter().position(|b| b.id == "INPUT_MELEE_ATTACK").expect("INPUT_MELEE_ATTACK");
        bindings[i].keys = [Some(enter_key), None];
        // The table putting it back: its key, with its origin.
        bindings[i].defaults = bindings[i].keys;
        bindings[i].key_from = [b'r', b'0'];
        let real = conflicts_of(&bindings);
        assert!(
            real.iter().any(|c| [c.first.as_str(), c.second.as_str()] == ["INPUT_ENTER", "INPUT_MELEE_ATTACK"]
                || [c.first.as_str(), c.second.as_str()] == ["INPUT_MELEE_ATTACK", "INPUT_ENTER"]),
            "ENTER x MELEE_ATTACK on {}: {:?}",
            key_name(enter_key),
            real.iter().map(|c| format!("{} {} x {}", c.key, c.first, c.second)).collect::<Vec<_>>()
        );
    }

    /// The pair `a` x `b` is among the real conflicts (either order).
    fn has_pair(real: &[Conflict], a: &str, b: &str) -> bool {
        real.iter().any(|c| (c.first == a && c.second == b) || (c.first == b && c.second == a))
    }

    /// btb_100's case: INPUT_DUCK rebound from Left Ctrl to Space, the key of
    /// INPUT_JUMP. Both rows say `b` (the default PC layout and the classic
    /// one) for their own keys, but DUCK's `b` was Left Ctrl's: Space on DUCK
    /// comes from no layout, and the pair is a real conflict.
    #[test]
    fn a_rebound_key_does_not_keep_the_slots_origin() {
        const KEY_SPACE: u32 = 0x20;
        let (mut bindings, _) = parse_default(DEFAULT_TSV);
        let duck = bindings.iter().position(|b| b.id == "INPUT_DUCK").expect("INPUT_DUCK");
        let jump = bindings.iter().position(|b| b.id == "INPUT_JUMP").expect("INPUT_JUMP");
        assert_eq!(bindings[jump].keys[0], Some(KEY_SPACE));
        assert_ne!(bindings[duck].keys[0], Some(KEY_SPACE));
        assert!(matches!(bindings[duck].key_from[0], b'r' | b'b'), "DUCK's table key comes from the default PC layout");
        assert!(!has_pair(&conflicts_of(&bindings), "INPUT_DUCK", "INPUT_JUMP"));
        bindings[duck].keys[0] = Some(KEY_SPACE);
        assert_eq!(from_of(&bindings[duck], KEY_SPACE), b'0');
        let real = conflicts_of(&bindings);
        assert!(
            has_pair(&real, "INPUT_DUCK", "INPUT_JUMP"),
            "DUCK on Space with JUMP: {:?}",
            real.iter().map(|c| format!("{} {} x {}", c.key, c.first, c.second)).collect::<Vec<_>>()
        );
        // Its own key back: the table's origin again, no conflict.
        bindings[duck].keys = bindings[duck].defaults;
        assert!(!has_pair(&conflicts_of(&bindings), "INPUT_DUCK", "INPUT_JUMP"));
        // The table's key moved to the other slot keeps the table's origin.
        bindings[jump].keys = [None, Some(KEY_SPACE)];
        assert_eq!(from_of(&bindings[jump], KEY_SPACE), bindings[jump].key_from[0]);
    }

    /// btb_100's case through the user's file: the same DUCK on Space, read
    /// back from `keymappings.xml` as `load` reads it (`render_user` ->
    /// `parse_user` -> `apply_user`), is the same real conflict.
    #[test]
    fn a_rebound_key_from_the_users_file_is_a_real_conflict() {
        const KEY_SPACE: u32 = 0x20;
        let (mut edited, _) = parse_default(DEFAULT_TSV);
        let duck = edited.iter().position(|b| b.id == "INPUT_DUCK").expect("INPUT_DUCK");
        edited[duck].keys[0] = Some(KEY_SPACE);
        let xml = render_user(&edited);
        let (mut bindings, _) = parse_default(DEFAULT_TSV);
        let by_id: HashMap<String, usize> = bindings.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
        let entries = parse_user(&xml).expect("the file render_user writes");
        let (used, unknown) = apply_user(&mut bindings, &by_id, entries);
        assert_eq!((used, unknown.len()), (1, 0));
        assert_eq!(bindings[duck].keys[0], Some(KEY_SPACE));
        assert!(has_pair(&conflicts_of(&bindings), "INPUT_DUCK", "INPUT_JUMP"));
    }

    /// Aiming's context was measured on top of on foot: the set is in.
    #[test]
    fn precision_aim_with_on_foot_is_measured() {
        assert!(
            measured_sets().iter().any(|s| s.contains(&0x9e5e_209e) && s.contains(&0xf5a6_38b9)),
            "PrecisionAimContext + OnFoot in keymap_contexts.tsv"
        );
    }

    /// The data rows of a table (comments and blank lines left out), split
    /// on tabs.
    fn tsv_rows(text: &str) -> Vec<Vec<&str>> {
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| l.split('\t').collect())
            .collect()
    }

    fn is_hash(cell: &str) -> bool {
        cell.len() == 8 && cell.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
    }

    fn hash_list(cell: &str) -> Vec<&str> {
        cell.split(',').filter(|h| !h.is_empty()).collect()
    }

    const CONTEXT_ACTIONS_TSV: &str = include_str!("keymap_context_actions.tsv");
    const UI_MENUS_TSV: &str = include_str!("keymap_ui_menu_contexts.tsv");

    /// The tables are in one format, so a hand edit that breaks it fails
    /// here: ASCII, a fixed number of columns, hashes as 8 upper-case hex
    /// digits, hash lists without repeats (and sorted in the tables of this
    /// module), one row per id, each measured pair once and in order.
    #[test]
    fn tables_are_canonical() {
        let tables: [(&str, &str, usize, &[usize], &[usize], bool); 6] = [
            ("keymap_default.tsv", DEFAULT_TSV, 16, &[], &[9, 10], true),
            ("keymap_context_tree.tsv", CONTEXT_TREE_TSV, 6, &[0, 1], &[2, 3, 4, 5], true),
            ("keymap_contexts.tsv", MEASURED_TSV, 1, &[], &[0], true),
            ("keymap_pairs.tsv", PAIRS_TSV, 2, &[0, 1], &[], true),
            // The context tables (`crate::inputrules`): their action lists
            // keep the order of the title's data.
            ("keymap_context_actions.tsv", CONTEXT_ACTIONS_TSV, 5, &[0, 2], &[4], false),
            ("keymap_ui_menu_contexts.tsv", UI_MENUS_TSV, 3, &[0], &[], false),
        ];
        for (name, text, columns, hashes, lists, sorted) in tables {
            assert!(text.is_ascii(), "{name}: not ASCII");
            for row in tsv_rows(text) {
                assert_eq!(row.len(), columns, "{name}: {row:?}");
                for &c in hashes {
                    assert!(is_hash(row[c]), "{name}: column {}: {:?}", c + 1, row[c]);
                }
                for &c in lists {
                    let list = hash_list(row[c]);
                    assert!(list.iter().all(|h| is_hash(h)), "{name}: column {}: {:?}", c + 1, row[c]);
                    let unique: HashSet<&&str> = list.iter().collect();
                    assert_eq!(unique.len(), list.len(), "{name}: repeats in column {}: {:?}", c + 1, row[c]);
                    if sorted {
                        assert!(list.windows(2).all(|w| w[0] < w[1]), "{name}: column {} not sorted: {:?}", c + 1, row[c]);
                    }
                }
            }
        }
        let ids: Vec<&str> = tsv_rows(DEFAULT_TSV).iter().map(|r| r[1]).collect();
        let unique: HashSet<&&str> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "an id twice in keymap_default.tsv");
        let pairs: Vec<(&str, &str)> = tsv_rows(PAIRS_TSV).iter().map(|r| (r[0], r[1])).collect();
        assert!(pairs.iter().all(|(a, b)| a < b), "a pair not in order");
        assert!(pairs.windows(2).all(|w| w[0] < w[1]), "pairs not sorted or a pair twice");
    }

    /// Every context a row of the default table names as an action's own
    /// (column 10) is a context of `crate::inputrules`' table: the rules and
    /// the conflict rule read the same contexts.
    #[test]
    fn own_contexts_are_known_contexts() {
        let (bindings, bad) = parse_default(DEFAULT_TSV);
        assert!(bad.is_empty(), "{bad:?}");
        let unknown: Vec<String> = bindings
            .iter()
            .flat_map(|b| b.own_contexts.iter().map(move |&h| (b, h)))
            .filter(|&(_, h)| crate::inputrules::context(h).is_none())
            .map(|(b, h)| format!("{} {h:08X}", b.id))
            .collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    /// Both actions of each measured pair are an own action of some context
    /// of `crate::inputrules`' table (the pairs are measurements of actions
    /// the rules know).
    #[test]
    fn measured_pairs_are_owned_actions() {
        let owned: HashSet<u32> = tsv_rows(CONTEXT_ACTIONS_TSV)
            .iter()
            .flat_map(|r| hash_list(r[4]))
            .filter_map(|h| u32::from_str_radix(h, 16).ok())
            .collect();
        let stray: Vec<String> = measured_pairs()
            .iter()
            .flat_map(|&(a, b)| [a, b])
            .filter(|h| !owned.contains(h))
            .map(|h| format!("{h:08X}"))
            .collect();
        assert!(stray.is_empty(), "{stray:?}");
    }

    /// The measured sets name only contexts of the context table (it holds
    /// every context of the title's control data). A new one outside it
    /// must be explained here.
    #[test]
    fn measured_sets_without_own_actions_are_inert() {
        let outside: Vec<u32> = {
            let mut v: Vec<u32> = measured_sets()
                .iter()
                .flatten()
                .copied()
                .filter(|&h| crate::inputrules::context(h).is_none())
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        assert_eq!(outside, Vec::<u32>::new(), "contexts of keymap_contexts.tsv outside keymap_context_actions.tsv");
    }
}
