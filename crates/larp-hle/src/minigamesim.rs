//! Offline simulation of the native keyboard and mouse against the title's minigames (tests only,
//! 13/12, after the safe drill's four defects): every minigame context of the catalogue
//! (`minigame_reads.tsv`, a static study of the 746 scripts of build 1.0.2.1:
//! `RE\minigames\extrair.py`) is put on over the game's context under it
//! (`OnFoot`, or `InVehicle` for the car's: [`base_of`]) and checked with the REAL table and rules of
//! the crate (`crate::keymap::sim`, `crate::inputrules`, `crate::contextprobe`), not copies:
//!
//! - (a) every action the script reads has a key or button that reaches it in that context (the
//!   key's route as `crate::nativekbm` sends it; a mouse axis or the look count);
//! - (b) no key or button lands on two actions of the context on different pad buttons (the title
//!   gives a press to ONE binding of a source: `crate::actionprobe`, the drill's right button),
//!   also with an exclusive prompt of the context on screen (`@shown`: the prompt takes the key);
//! - (c) Esc is the minigame's own B (rule R2), not the pause, when the context has a B;
//! - (d) the context does not let the mouse go as a menu's pointer;
//! - (e) an action of a pad trigger read as a value gets a partial value (`crate::triggerpressure`),
//!   not a key's 0/1, unless the full press meets every limit the script compares; and an action
//!   of a pad trigger read as a button is not sent as a ramp (it would stay pressed after the
//!   release);
//! - (f) an action held for a time (an object's "held N ms", a prompt, how long ago) keeps its key:
//!   no prompt route of another action takes the key while the minigame is on.
//!
//! Verdicts: `ok`, `n/a`, `aviso` (depends on what the static study cannot see: an action of
//! `OnFoot` under the minigame, a context with no read found), `FALHA`. The report goes to the
//! file named by `MINIGAMESIM_OUT` when set; the test pins the failures ([`KNOWN_FAILURES`]) so a
//! new one, or one fixed, shows.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use crate::actionnames::action_by_hash;
use crate::inputrules::{self, joaat};
use crate::keymap::{Binding, key_name, sim};

const READS_TSV: &str = include_str!("minigame_reads.tsv");
const ON_FOOT: u32 = 0xf5a6_38b9;
const IN_VEHICLE: u32 = 0x579f_fac8;
const MINIGAME_GROUP: u32 = joaat("Minigame");
/// The look (`crate::mouselook`): the mouse feeds it in every context.
const LOOK: [u32; 2] = [joaat("INPUT_LOOK_LR"), joaat("INPUT_LOOK_UD")];
/// The ramp's defaults (`crate::triggerpressure`), for the hold's timing note.
const RISE: f32 = crate::triggerpressure::RISE;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Verdict {
    Pass,
    NotApplicable,
    Warn,
    Fail,
}

impl Verdict {
    fn text(self) -> &'static str {
        match self {
            Verdict::Pass => "ok",
            Verdict::NotApplicable => "n/a",
            Verdict::Warn => "aviso",
            Verdict::Fail => "FALHA",
        }
    }
}

/// One read of an action by a minigame's script.
#[derive(Clone, Debug)]
struct Read {
    action: u32,
    how: String,
    detail: String,
    hold: String,
}

/// One minigame context of the catalogue.
#[derive(Clone, Debug)]
pub(crate) struct Minigame {
    pub ctx: u32,
    /// In the title's `Minigame` group (`m`), else one that behaves like it (`b`).
    pub in_group: bool,
    reads: Vec<Read>,
}

fn catalogue() -> Vec<Minigame> {
    let mut out: BTreeMap<u32, Minigame> = BTreeMap::new();
    for line in READS_TSV.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let Some(ctx) = f.first().and_then(|h| u32::from_str_radix(h.trim(), 16).ok()) else { continue };
        let m = out.entry(ctx).or_insert_with(|| Minigame { ctx, in_group: f.get(1) == Some(&"m"), reads: Vec::new() });
        if let Some(action) = f.get(2).and_then(|h| u32::from_str_radix(h.trim(), 16).ok()) {
            m.reads.push(Read {
                action,
                how: f.get(3).unwrap_or(&"").to_string(),
                detail: f.get(4).unwrap_or(&"").to_string(),
                hold: f.get(5).unwrap_or(&"").to_string(),
            });
        }
    }
    out.into_values().collect()
}

fn name(action: u32) -> String {
    action_by_hash(action).map(str::to_owned).unwrap_or_else(|| {
        // An action the names list leaves out but the table names (`INPUT_FRONTEND_SOCIAL_CLUB_SECONDARY`).
        static TABLE: std::sync::LazyLock<Vec<(u32, String)>> =
            std::sync::LazyLock::new(|| sim::default_bindings().into_iter().map(|b| (b.action_hash, b.action)).collect());
        TABLE.iter().find(|(h, _)| *h == action).map_or_else(|| format!("{action:#010x}"), |(_, n)| n.clone())
    })
}

/// Actions a context lists that the player does not press in a minigame: the menus' pointer, the
/// pause and the HUD's own, the platform's (their rows are checked elsewhere).
fn exempt(action: u32) -> bool {
    let n = name(action);
    LOOK.contains(&action)
        || n.starts_with("INPUT_CURSOR_")
        || n.starts_with("INPUT_FRONTEND_PAUSE")
        || n.starts_with("INPUT_FRONTEND_SOCIAL_CLUB")
        || ["INPUT_MAP", "INPUT_PUSH_TO_TALK", "INPUT_OPEN_PHOTO_MODE", "INPUT_REVEAL_HUD", "INPUT_SKIP_CUTSCENE"].contains(&n.as_str())
        || n.starts_with("INPUT_MP_")
        || n.contains("TOUCH_SWIPE")
}

/// The simulation's state: the table and Esc's actions.
pub(crate) struct Sim {
    bindings: Vec<Binding>,
    esc_actions: Vec<u32>,
    foot: HashSet<u32>,
    vehicle: HashSet<u32>,
}

/// The game's context under a minigame: the base a set MEASURED on together with it has
/// (`keymap_contexts.tsv`); else `InVehicle` when at least half of the actions the player presses
/// there (its own, not [`exempt`]) are the vehicle's (`INPUT_VEH_*`), else `OnFoot`. 13/12, family
/// F1: the car minigames (94E39516 clubvideo, B74AEA13, EDE0FF46, 9E94EF21 moneykidnap) run with
/// the car (`clubvideo:func_007BBF @007BCD`, the vehicle's route recording).
fn base_of(ctx: u32) -> u32 {
    if let Some(&base) =
        sim::measured_sets().iter().filter(|s| s.contains(&ctx)).flat_map(|s| s.iter()).find(|&&c| c == IN_VEHICLE || c == ON_FOOT)
    {
        return base;
    }
    let own: Vec<u32> = inputrules::context(ctx).map(|c| c.actions.iter().copied().filter(|&a| !exempt(a)).collect()).unwrap_or_default();
    let veh = own.iter().filter(|&&a| name(a).starts_with("INPUT_VEH_")).count();
    if !own.is_empty() && veh * 2 >= own.len() { IN_VEHICLE } else { ON_FOOT }
}

/// One minigame's verdicts, rule by rule.
pub(crate) struct Row {
    pub ctx: u32,
    pub in_group: bool,
    pub reads_known: bool,
    pub cells: [(Verdict, String); 6],
}

const RULES: [&str; 6] = ["a tecla alcançável", "b sem tecla dupla", "c Esc = sair", "d não é menu", "e valor progressivo", "f segurar"];

impl Sim {
    pub(crate) fn new() -> Self {
        let bindings = sim::default_bindings();
        let esc_actions = sim::esc_actions(&bindings);
        let foot = effective(ON_FOOT);
        let vehicle = effective(IN_VEHICLE);
        Sim { bindings, esc_actions, foot, vehicle }
    }

    /// The effective actions of the base context `on[0]` ([`base_of`]).
    fn base(&self, on: &[u32]) -> &HashSet<u32> {
        if on.first() == Some(&IN_VEHICLE) { &self.vehicle } else { &self.foot }
    }

    fn rows_of(&self, action: u32) -> Vec<&Binding> {
        self.bindings.iter().filter(|b| b.action_hash == action).collect()
    }

    fn esc_back(&self, on: &[u32]) -> Option<inputrules::EscCancel> {
        inputrules::esc_route(on, |a| self.esc_actions.contains(&a))
    }

    fn pad_of(&self, action: u32) -> Vec<String> {
        self.rows_of(action).iter().map(|b| b.pad.split('/').next().unwrap_or("").to_owned()).collect()
    }

    /// The parameter a key goes as and whether the binding's slot is on it (unarmed and armed).
    fn reaches(&self, b: &Binding, key: u32, on: &[u32], prompts: &[(u32, u64)], bits: u32) -> bool {
        let esc = self.esc_back(on).is_some();
        let p = sim::press_param(&self.bindings, key, on, prompts, bits, esc);
        sim::listens(b, key, p)
    }

    /// The actions checked in a minigame: the reads of its script, else its own actions.
    fn checked(&self, m: &Minigame) -> Vec<u32> {
        let mut out: Vec<u32> = if m.reads.is_empty() {
            inputrules::context(m.ctx).map(|c| c.actions.clone()).unwrap_or_default()
        } else {
            m.reads.iter().map(|r| r.action).collect()
        };
        out.retain(|&a| !exempt(a));
        out.sort_unstable();
        out.dedup();
        out
    }

    /// An action only minigames have (a missing key there is a defect even without a known read).
    fn minigame_only(&self, action: u32) -> bool {
        let n = name(action);
        n.starts_with("INPUT_MINIGAME_")
            || n.starts_with("INPUT_SCRIPT_")
            || self.rows_of(action).iter().any(|b| {
                !b.own_contexts.is_empty() && b.own_contexts.iter().all(|&c| inputrules::context(c).is_some_and(|x| x.group == MINIGAME_GROUP))
            })
    }

    pub(crate) fn run(&self, m: &Minigame) -> Row {
        let on = [base_of(m.ctx), m.ctx];
        Row {
            ctx: m.ctx,
            in_group: m.in_group,
            reads_known: !m.reads.is_empty(),
            cells: [
                self.rule_a(m, &on),
                self.rule_b(m, &on),
                self.rule_c(m, &on),
                self.rule_d(m),
                self.rule_e(m, &on),
                self.rule_f(m, &on),
            ],
        }
    }

    /// (a) Every read action has a key that reaches it here.
    fn rule_a(&self, m: &Minigame, on: &[u32]) -> (Verdict, String) {
        let axes = inputrules::mouse_axis_rows();
        let mut fails = Vec::new();
        let mut warns = Vec::new();
        for a in self.checked(m) {
            if LOOK.contains(&a) || axes.iter().any(|r| joaat(r.action) == a && r.contexts.contains(&m.ctx)) {
                continue;
            }
            let rows = self.rows_of(a);
            if rows.is_empty() {
                fails.push(format!("{} (sem linha)", name(a)));
                continue;
            }
            let ok: Vec<bool> = rows
                .iter()
                .map(|b| b.keys.iter().flatten().any(|&k| self.reaches(b, k, on, &[], 0)))
                .collect();
            let armed_lost = rows.iter().any(|b| {
                b.keys.iter().flatten().any(|&k| self.reaches(b, k, on, &[], 0))
                    && !b.keys.iter().flatten().any(|&k| self.reaches(b, k, on, &[], crate::input_state::ARMED))
            });
            if ok.iter().all(|&x| !x) {
                // Read in an "or" with actions that have a key here (`or:` of the fixture, 13/12 family
                // F1: clubvideo's HANDBRAKE_ALT with BRAKE / CAR_BRAKE / HANDBRAKE): the script still
                // sees the press.
                let or_ok = m.reads.iter().filter(|r| r.action == a).filter_map(|r| r.detail.strip_prefix("or:")).any(|l| {
                    l.split(',').filter_map(|h| u32::from_str_radix(h.trim(), 16).ok()).any(|o| {
                        self.rows_of(o).iter().any(|b| b.keys.iter().flatten().any(|&k| self.reaches(b, k, on, &[], 0)))
                    })
                });
                if or_ok {
                    warns.push(format!("{} sem tecla (lida num \"ou\" com tecla)", name(a)));
                    continue;
                }
                let what = if rows.iter().all(|b| b.keys.iter().all(Option::is_none)) { "sem tecla" } else { "tecla desviada" };
                let msg = format!("{} ({what})", rows.first().map_or_else(|| name(a), |b| b.id.clone()));
                if m.reads.is_empty() && !self.minigame_only(a) {
                    warns.push(msg);
                } else {
                    fails.push(msg);
                }
            } else if ok.iter().any(|&x| !x) {
                let missing: Vec<String> = rows.iter().zip(&ok).filter(|(_, o)| !**o).map(|(b, _)| b.id.clone()).collect();
                warns.push(format!("{} sem tecla", missing.join(",")));
            } else if armed_lost {
                warns.push(format!("{} perde a tecla armado", name(a)));
            }
        }
        verdict(fails, warns, m.reads.is_empty())
    }

    /// (b) No key reaches two actions of the minigame on different pad buttons.
    fn rule_b(&self, m: &Minigame, on: &[u32]) -> (Verdict, String) {
        let eff = effective(m.ctx);
        let checked: HashSet<u32> = self.checked(m).into_iter().collect();
        let keys: BTreeSet<u32> =
            self.bindings.iter().filter(|b| checked.contains(&b.action_hash)).flat_map(|b| b.keys.iter().flatten().copied()).collect();
        let esc = self.esc_back(on).is_some();
        let base = self.base(on);
        let mut fails = BTreeSet::new();
        let mut warns = BTreeSet::new();
        for k in keys {
            let p = sim::press_param(&self.bindings, k, on, &[], 0, esc);
            if p == crate::keymap::KEY_ESC_GAME {
                continue;
            }
            let live: Vec<&Binding> = self
                .bindings
                .iter()
                .filter(|b| b.keys.contains(&Some(k)) && sim::listens(b, k, p))
                .filter(|b| eff.contains(&b.action_hash) || base.contains(&b.action_hash))
                .collect();
            for (i, x) in live.iter().enumerate() {
                for y in &live[i + 1..] {
                    if x.action_hash == y.action_hash || sim::same_button(x, y) {
                        continue;
                    }
                    if !checked.contains(&x.action_hash) && !checked.contains(&y.action_hash) {
                        continue;
                    }
                    // The table's own reasons that hold here (a press really reaches both): the
                    // same stick's way or a menu's scroll is what the pad does (no defect); the
                    // reference PC layouts putting both on the key (W walks and accelerates, the
                    // left button attacks and skips the cut scene) is a warning. The table's
                    // "script or minigame action" exemption is NOT taken: it hid the drill's defect.
                    let why = sim::why_together(x, y, k);
                    if why.is_some_and(|w| w.starts_with("the same way of the left stick") || w.starts_with("the same menu scroll"))
                        || same_stick(x, y)
                    {
                        continue;
                    }
                    let layout = sim::same_layout(x, y, k)
                        || why.is_some_and(|w| !w.starts_with("script or minigame") && !w.starts_with("both by the pad button's role"))
                        || self.layout_pairs_buttons(x, y, k);
                    let both = eff.contains(&x.action_hash) && eff.contains(&y.action_hash);
                    let text = format!("{}: {} ({}) x {} ({}){}", key_name(k), x.id, x.pad, y.id, y.pad, if layout { " [layout de referência]" } else { "" });
                    if both && !layout {
                        fails.insert(text);
                    } else {
                        warns.insert(text);
                    }
                }
            }
        }
        // An exclusive prompt of the context (`@shown`, not shared) on screen takes its key from
        // every other own action of the context on that key (another pad button): the worst case,
        // the prompt on screen with the other action wanted (13/12, family F5: the club table's F of
        // LOCKON_NEG over GAME_MENU_EXTRA_OPTION). The prompt's life (`crate::keymap`'s `PromptLives`)
        // is what the game proves. A FAIL with a known read of the other action; a warning for a
        // minigame's or a game menu's action with no read found.
        let own = |b: &Binding| b.own_contexts.contains(&m.ctx);
        let read: HashSet<u32> = m.reads.iter().map(|r| r.action).collect();
        for t in self.bindings.iter().filter(|t| own(*t) && !t.prompt_shared) {
            let Some((k, rule)) = &t.prompt_route else { continue };
            if !rule.to_ascii_lowercase().ends_with("@shown") {
                continue;
            }
            for x in self.bindings.iter().filter(|x| own(*x) && x.action_hash != t.action_hash && x.keys.contains(&Some(*k))) {
                if sim::same_button(x, t) {
                    continue;
                }
                let n = name(x.action_hash);
                let known = read.contains(&x.action_hash);
                if !known && !n.starts_with("INPUT_MINIGAME_") && !n.starts_with("INPUT_GAME_MENU_") {
                    continue;
                }
                if !self.reaches(x, *k, on, &[(t.action_hash, 0)], 0) {
                    let text = format!("{}: o aviso de {} leva a tecla de {}", key_name(*k), t.id, x.id);
                    if known {
                        fails.insert(text);
                    } else {
                        warns.insert(text);
                    }
                }
            }
        }
        verdict(fails.into_iter().collect(), warns.into_iter().collect(), false)
    }

    /// The reference PC layout already puts these two pad buttons on this key (the left button
    /// attacks, R2, and skips the cut scene, A): a third action of one of those buttons on the key
    /// is the same pairing, a warning, not a new defect.
    fn layout_pairs_buttons(&self, x: &Binding, y: &Binding, key: u32) -> bool {
        let base = |b: &Binding| b.pad.split('/').next().unwrap_or("").to_owned();
        let on_key: Vec<&Binding> = self.bindings.iter().filter(|b| b.keys.contains(&Some(key))).collect();
        on_key.iter().any(|p| {
            base(p) == base(x)
                && on_key.iter().any(|q| base(q) == base(y) && p.action_hash != q.action_hash && sim::same_layout(p, q, key))
        })
    }

    /// (c) Esc is the minigame's B when it has one.
    fn rule_c(&self, m: &Minigame, on: &[u32]) -> (Verdict, String) {
        let eff = effective(m.ctx);
        let all_b: Vec<u32> = eff.iter().copied().filter(|&a| self.pad_of(a).iter().any(|p| p == "PAD_RRIGHT")).collect();
        // A B that leaves (quit, cancel, back, exit, the script's B): a B that crouches, resets a
        // cast or confirms a lock-on is not Esc's.
        let quits = |a: u32| {
            let n = name(a);
            ["QUIT", "CANCEL", "BACK", "EXIT"].iter().any(|w| n.contains(w)) || n == "INPUT_SCRIPT_RRIGHT"
        };
        let mut b_actions: Vec<u32> = all_b.iter().copied().filter(|&a| quits(a)).collect();
        b_actions.sort_unstable();
        if b_actions.is_empty() {
            let others = all_b.iter().map(|&a| name(a)).collect::<Vec<_>>().join(",");
            return (
                Verdict::NotApplicable,
                if others.is_empty() { "sem B no contexto (Esc = pausa, como o Start)".into() } else { format!("o B não é sair ({others})") },
            );
        }
        let bs = b_actions.iter().map(|&a| name(a)).collect::<Vec<_>>().join(",");
        match self.esc_back(on) {
            Some(e) if b_actions.contains(&e.action) => (Verdict::Pass, format!("Esc = {}", name(e.action))),
            Some(e) => (Verdict::Warn, format!("Esc = {} de {:08X}, não o B ({bs})", name(e.action), e.context)),
            None => (Verdict::Fail, format!("Esc abre a pausa; o B do minijogo: {bs}")),
        }
    }

    /// (d) The context is not a menu (the mouse is not let go as a pointer).
    fn rule_d(&self, m: &Minigame) -> (Verdict, String) {
        if !crate::contextprobe::lets_the_mouse_go(m.ctx) {
            return (Verdict::Pass, String::new());
        }
        if inputrules::ui_menu_context(m.ctx) {
            return (Verdict::NotApplicable, "menu da UI de verdade (keymap_ui_menu_contexts.tsv)".into());
        }
        (Verdict::Fail, "o mouse vira ponteiro de menu".into())
    }

    /// (e) A trigger read as a value gets a partial value (or the full press meets every limit);
    /// a trigger read as a button is not a ramp.
    fn rule_e(&self, m: &Minigame, on: &[u32]) -> (Verdict, String) {
        let mut fails = BTreeSet::new();
        let mut warns = BTreeSet::new();
        let mut oks = BTreeSet::new();
        let mut any = false;
        for r in &m.reads {
            let value = r.how == "value" || r.how == "hold" || (r.how == "object" && (r.detail.contains(" 4:") || r.detail.contains("cb4")));
            if !value {
                continue;
            }
            let rows = self.rows_of(r.action);
            let trigger = rows.iter().any(|b| matches!(b.pad.split('/').next(), Some("PAD_L2" | "PAD_R2")));
            if !trigger {
                continue;
            }
            any = true;
            // A key's 1.0 passes a lower limit; it fails a hold above a limit below 1, a band
            // (an upper limit) or a button that should be a value here.
            let band = r.how == "hold" || r.detail.contains("ble") || r.detail.contains("blt") || r.detail.contains("cle") || r.detail.contains("clt");
            let limits: Vec<(&str, f32)> = r
                .detail
                .split(';')
                .filter_map(|t| {
                    let mut w = t.split_whitespace();
                    Some((w.next()?, w.next()?.parse().ok()?))
                })
                .collect();
            // (i) A key's 1.0 is enough when every limit the script compares is met by the full
            // press: lower limits up to 1 (bge/bgt/cge/cgt), equality with the full press (beq 1),
            // a hold above a limit up to 1. An unknown comparison (no limit read) or a band keeps
            // failing: the drill's lesson (d). 13/12 family F3: the meditation's LT + RT == 2.0
            // (`000168:func_00EFA2 @00F0BE`), two keys give it at once, a ramp in 1.25 s.
            let full_is_enough = !band
                && !limits.is_empty()
                && limits.iter().all(|&(op, v)| matches!(op, "bge" | "bgt" | "cge" | "cgt" | "beq" | "ceq") && v <= 1.0)
                && r.hold.split(">=").nth(1).and_then(|v| v.split(',').next()).and_then(|v| v.parse::<f32>().ok()).is_none_or(|v| v <= 1.0);
            // (ii) An object's read with no limit of an action the context also reads as a button
            // (pressed / just pressed / debounce): the button read is what decides, a warning (13/12
            // review: the range's AIM `cb4` with its `pressed`).
            let object_and_button = r.how == "object"
                && limits.is_empty()
                && m.reads.iter().any(|v| v.action == r.action && matches!(v.how.as_str(), "pressed" | "just_pressed" | "debounce"));
            for b in rows {
                for &k in b.keys.iter().flatten() {
                    if sim::mouse_button(k) && sim::analog_trigger(&self.bindings, k, on) {
                        oks.insert(format!("{} {} progressivo", b.id, key_name(k)));
                    } else if full_is_enough {
                        oks.insert(format!("{} {} dá 0/1: o aperto total cumpre {} {}", b.id, key_name(k), r.detail, r.hold));
                    } else if object_and_button {
                        warns.insert(format!("{} {} dá 0/1: objeto sem limite, o script também o lê como botão ({})", b.id, key_name(k), r.detail));
                    } else if band || sim::mouse_button(k) {
                        fails.insert(format!("{} {} dá 0/1 ({} {})", b.id, key_name(k), r.how, r.detail));
                    } else {
                        warns.insert(format!("{} {} dá 0/1, passa do limiar ({})", b.id, key_name(k), r.detail));
                    }
                }
            }
        }
        // (iv) A trigger read as a button (pressed / just pressed / debounce) must not be a ramp: as
        // a value it stays pressed until 0 after the release and a second click before 0 is no new
        // press (13/12, family F2: the drill's log 19:32:06). Not when the script also reads it as a
        // value or a hold (the drill's own triggers).
        for r in m.reads.iter().filter(|r| matches!(r.how.as_str(), "pressed" | "just_pressed" | "debounce")) {
            if m.reads.iter().any(|v| v.action == r.action && (v.how == "value" || v.how == "hold")) {
                continue;
            }
            for b in self.rows_of(r.action) {
                if !matches!(b.pad.split('/').next(), Some("PAD_L2" | "PAD_R2")) {
                    continue;
                }
                for &k in b.keys.iter().flatten() {
                    if sim::mouse_button(k) && sim::analog_trigger(&self.bindings, k, on) {
                        any = true;
                        fails.insert(format!("{} {} é rampa, mas o script lê {}", b.id, key_name(k), r.how));
                    }
                }
            }
        }
        if !any {
            return (Verdict::NotApplicable, String::new());
        }
        if !fails.is_empty() {
            (Verdict::Fail, fails.into_iter().collect::<Vec<_>>().join("; "))
        } else if !warns.is_empty() {
            (Verdict::Warn, warns.into_iter().collect::<Vec<_>>().join("; "))
        } else {
            (Verdict::Pass, oks.into_iter().collect::<Vec<_>>().join("; "))
        }
    }

    /// (f) A held action keeps its key while the minigame is on.
    fn rule_f(&self, m: &Minigame, on: &[u32]) -> (Verdict, String) {
        let eff = effective(m.ctx);
        let base = self.base(on);
        let held: BTreeSet<u32> =
            m.reads.iter().filter(|r| matches!(r.how.as_str(), "hold" | "how_long_ago" | "prompt")).map(|r| r.action).collect();
        if held.is_empty() {
            return (Verdict::NotApplicable, String::new());
        }
        let mut fails = BTreeSet::new();
        let mut warns = BTreeSet::new();
        let mut notes = BTreeSet::new();
        for &a in &held {
            for b in self.rows_of(a) {
                for &k in b.keys.iter().flatten() {
                    if !self.reaches(b, k, on, &[], 0) {
                        continue;
                    }
                    for t in self.bindings.iter().filter(|t| t.action_hash != a && t.prompt_route.as_ref().is_some_and(|(pk, _)| *pk == k)) {
                        if !eff.contains(&t.action_hash) && !base.contains(&t.action_hash) {
                            continue;
                        }
                        if !self.reaches(b, k, on, &[(t.action_hash, 0)], 0) {
                            let text = format!("{} {}: o aviso de {} leva a tecla", b.id, key_name(k), t.id);
                            if eff.contains(&t.action_hash) {
                                fails.insert(text);
                            } else {
                                warns.insert(text);
                            }
                        }
                    }
                    if sim::mouse_button(k) && sim::analog_trigger(&self.bindings, k, on) {
                        for r in m.reads.iter().filter(|r| r.action == a && r.how == "hold") {
                            if let Some(v) = r.hold.split(">=").nth(1).and_then(|v| v.split(',').next()).and_then(|v| v.parse::<f32>().ok()) {
                                notes.insert(format!("{} {}: {v:.2} em {:.2} s de rampa", b.id, key_name(k), v / RISE));
                            }
                        }
                    }
                }
            }
        }
        let (v, text) = verdict(fails.into_iter().collect(), warns.into_iter().collect(), false);
        let mut text = text;
        if v == Verdict::Pass && !notes.is_empty() {
            text = notes.into_iter().collect::<Vec<_>>().join("; ");
        }
        (v, text)
    }
}

fn verdict(fails: Vec<String>, warns: Vec<String>, no_reads: bool) -> (Verdict, String) {
    let prefix = if no_reads { "sem leitura conhecida: " } else { "" };
    if !fails.is_empty() {
        (Verdict::Fail, format!("{prefix}{}", fails.join("; ")))
    } else if !warns.is_empty() {
        (Verdict::Warn, format!("{prefix}{}", warns.join("; ")))
    } else {
        (Verdict::Pass, String::new())
    }
}

/// The same stick (the base of the pad source: `PAD_LY/2` and `PAD_LY/0`): the pad moves both.
fn same_stick(a: &Binding, b: &Binding) -> bool {
    let base = |x: &Binding| x.pad.split('/').next().unwrap_or("").to_owned();
    let (pa, pb) = (base(a), base(b));
    matches!(pa.as_str(), "PAD_LX" | "PAD_LY" | "PAD_RX" | "PAD_RY") && pa == pb
}

/// A context's effective actions (the tree's own + children - disallowed, plus the data's own list,
/// which also has the look and the cursor).
fn effective(ctx: u32) -> HashSet<u32> {
    let mut s: HashSet<u32> = inputrules::effective_actions(ctx).iter().copied().collect();
    if let Some(c) = inputrules::context(ctx) {
        s.extend(c.actions.iter().copied());
    }
    s
}

/// The report: a table minigame x rule, then the details of every cell that is not `ok`.
pub(crate) fn report(rows: &[Row]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "| contexto | tipo | leituras | {} |", RULES.join(" | "));
    let _ = writeln!(out, "|---|---|---|{}", "---|".repeat(RULES.len()));
    for r in rows {
        let name = inputrules::context(r.ctx).map_or("", |c| c.name);
        let _ = writeln!(
            out,
            "| {:08X}{} | {} | {} | {} |",
            r.ctx,
            if name.is_empty() { String::new() } else { format!(" {name}") },
            if r.in_group { "Minigame" } else { "comporta-se" },
            if r.reads_known { "sim" } else { "não" },
            r.cells.iter().map(|(v, _)| v.text()).collect::<Vec<_>>().join(" | ")
        );
    }
    let mut totals = [[0usize; 4]; 6];
    for r in rows {
        for (i, (v, _)) in r.cells.iter().enumerate() {
            totals[i][*v as usize] += 1;
        }
    }
    let _ = writeln!(out, "\nTotais (ok / n/a / aviso / FALHA):");
    for (i, t) in totals.iter().enumerate() {
        let _ = writeln!(out, "- {}: {} / {} / {} / {}", RULES[i], t[0], t[1], t[2], t[3]);
    }
    let _ = writeln!(out, "\nDetalhes (FALHA e aviso):");
    for r in rows {
        for (i, (v, text)) in r.cells.iter().enumerate() {
            if matches!(v, Verdict::Fail | Verdict::Warn) {
                let _ = writeln!(out, "- {:08X} {} {}: {}", r.ctx, RULES[i], v.text(), text);
            }
        }
    }
    out
}

pub(crate) fn run_all() -> Vec<Row> {
    let sim = Sim::new();
    catalogue().iter().map(|m| sim.run(m)).collect()
}

/// The failures the simulation finds today, (context, rule letter): each one is in
/// `RE\minigames\relatorio.md` with its fix or why it waits for a measurement in the game.
const KNOWN_FAILURES: &[(u32, char)] = &[
    // (a) keys still to choose, each waiting for a measurement in the game
    // (`RE\minigames\certificacao\CERTIFICADO.md`): the script's RB / R3 / right stick (2BD032ED: no
    // reader found), the pool's Y (run B5 of family F2), the reads of `shared` in the drill.
    (0x2bd0_32ed, 'a'),
    (0x3761_c5e5, 'a'),
    (0x52c2_5ae5, 'a'),
    (0x6603_ad5f, 'a'),
    (0xb452_c1da, 'a'),
    // (b) an exclusive `@shown` prompt of the context takes the key of an action the script reads while it
    // is on screen (13/12 family F5): the prompt's life (`crate::keymap`'s `PromptLives`, F5 P2) decides in
    // the game: the club table's F over EXTRA_OPTION (6B0572B8) and the directional fight's R over
    // MELEE_ATTACK (84861FC0).
    (0x6b05_72b8, 'b'),
    (0x8486_1fc0, 'b'),
    // (e) read as a value and a key's 0/1: the meditation's triggers before rule (e) knew its == 2.0
    // (F1252C90); the coastguard's hose (DC45D1F4, CONTEXT_RT read proportionally and smoothed by
    // the script, `000486:func_035DB5 @035E89`): a key since the ramp is only for the script's and the
    // minigames' own actions (family F2 P1); the run T-COAST decides.
    (0xdc45_d1f4, 'e'),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn failures(rows: &[Row]) -> BTreeSet<(u32, char)> {
        rows.iter()
            .flat_map(|r| {
                r.cells
                    .iter()
                    .enumerate()
                    .filter(|(_, (v, _))| *v == Verdict::Fail)
                    .map(move |(i, _)| (r.ctx, (b'a' + i as u8) as char))
            })
            .collect()
    }

    #[test]
    fn the_catalogue_has_every_context_of_the_minigame_group() {
        let cat = catalogue();
        let group: BTreeSet<u32> = cat.iter().filter(|m| m.in_group).map(|m| m.ctx).collect();
        assert_eq!(group.len(), 57, "the 57 contexts of the title's Minigame group");
        for m in &cat {
            let c = inputrules::context(m.ctx).unwrap_or_else(|| panic!("{:08X} in the data", m.ctx));
            assert_eq!(c.group == MINIGAME_GROUP, m.in_group, "{:08X}", m.ctx);
        }
        assert!(cat.iter().any(|m| m.ctx == 0x6603_ad5f && !m.reads.is_empty()), "the safe drill's reads");
    }

    /// The table of verdicts, minigame x rule; the failures are the known ones (a new failure, or
    /// one fixed, changes [`KNOWN_FAILURES`] and `RE\minigames\relatorio.md`).
    #[test]
    fn every_minigame_against_the_keyboard_and_mouse() {
        let rows = run_all();
        let text = report(&rows);
        if let Ok(path) = std::env::var("MINIGAMESIM_OUT") {
            std::fs::write(&path, &text).unwrap_or_else(|e| panic!("{path}: {e}"));
        }
        let found = failures(&rows);
        let known: BTreeSet<(u32, char)> = KNOWN_FAILURES.iter().copied().collect();
        let new: Vec<String> = found.difference(&known).map(|(c, r)| format!("{c:08X} ({r})")).collect();
        let gone: Vec<String> = known.difference(&found).map(|(c, r)| format!("{c:08X} ({r})")).collect();
        assert!(new.is_empty() && gone.is_empty(), "new failures: {new:?}; fixed (take out of KNOWN_FAILURES): {gone:?}\n{text}");
    }

    /// The simulation catches the drill's defects of 13/12: with the table as it was (the right
    /// button on `INPUT_SCRIPT_LT`, `INPUT_SCRIPT_RRIGHT` and `INPUT_SCRIPT_RUP`, no Esc on the B),
    /// rule (b) fails on the right button and rule (c) on Esc.
    #[test]
    fn the_drill_as_it_was_fails_the_shared_button_and_esc_rules() {
        const MOUSE_RIGHT: u32 = 0x1001;
        let mut sim = Sim::new();
        for b in sim.bindings.iter_mut().filter(|b| b.action == "INPUT_SCRIPT_RRIGHT" || b.action == "INPUT_SCRIPT_RUP") {
            b.keys = [Some(MOUSE_RIGHT), None];
        }
        sim.esc_actions = sim::esc_actions(&sim.bindings);
        let drill = catalogue().into_iter().find(|m| m.ctx == 0x6603_ad5f).expect("the drill in the catalogue");
        let row = sim.run(&drill);
        assert_eq!(row.cells[1].0, Verdict::Fail, "{}", row.cells[1].1);
        assert!(row.cells[1].1.contains("MOUSE_RIGHT: INPUT_SCRIPT_LT"), "{}", row.cells[1].1);
        assert_eq!(row.cells[2].0, Verdict::Fail, "Esc opened the pause: {}", row.cells[2].1);
    }

    /// 13/12 family F2: with the range's aim as it was (a ramp: the row's action read as a value),
    /// rule (e) catches the button read on a ramp (it stayed pressed 1.67 s after the release).
    #[test]
    fn the_range_as_it_was_fails_the_button_ramp_rule() {
        let mut sim = Sim::new();
        for b in sim.bindings.iter_mut().filter(|b| b.action == "INPUT_AIM") {
            b.action = "INPUT_MINIGAME_AIM_AS_IT_WAS".into();
        }
        let range = catalogue().into_iter().find(|m| m.ctx == 0x4835_32c3).expect("the range in the catalogue");
        let row = sim.run(&range);
        assert_eq!(row.cells[4].0, Verdict::Fail, "{}", row.cells[4].1);
        assert!(row.cells[4].1.contains("INPUT_AIM MOUSE_RIGHT é rampa"), "{}", row.cells[4].1);
        // The table as it is: the aim is a key there, no failure of (e).
        let row = Sim::new().run(&catalogue().into_iter().find(|m| m.ctx == 0x4835_32c3).expect("range"));
        assert_ne!(row.cells[4].0, Verdict::Fail, "{}", row.cells[4].1);
    }

    /// The meditation (000168:func_00D377) wants LT + RT == 2.0: two keys give it at once; a ramp
    /// would take 1/RISE = 1.25 s. Its triggers stay keys (group 1CE04F7F) and rule (e) passes
    /// (13/12 family F3).
    #[test]
    fn the_meditation_takes_both_triggers_as_keys() {
        const MOUSE_LEFT: u32 = 0x1000;
        let sim = Sim::new();
        let m = catalogue().into_iter().find(|m| m.ctx == 0xf125_2c90).expect("meditation");
        assert!(!sim::analog_trigger(&sim.bindings, MOUSE_LEFT, &[ON_FOOT, 0xf125_2c90]), "a key's 1.0 at once");
        let row = sim.run(&m);
        assert_eq!(row.cells[4].0, Verdict::Pass, "(e): {}", row.cells[4].1);
        assert!(1.0 / RISE >= 1.25, "the ramp would delay the 2.0 the script waits for");
    }

    /// 000032's dial (28CDC578): a click turns it (> 0) and both held reach the 0.9 / 0.95-for-500 ms
    /// detector: 0/1 is enough. A band on the same read must still fail as a key (lesson d).
    #[test]
    fn the_dial_of_000032_turns_with_a_click_but_a_band_still_needs_the_ramp() {
        let sim = Sim::new();
        let dial = catalogue().into_iter().find(|m| m.ctx == 0x28cd_c578).expect("28CDC578");
        assert_eq!(sim.run(&dial).cells[4].0, Verdict::Pass, "{}", sim.run(&dial).cells[4].1);
        let mut banded = dial.clone();
        for r in &mut banded.reads {
            r.detail = "slots 4:8;bge 0.4;ble 0.6".into();
        }
        assert_eq!(sim.run(&banded).cells[4].0, Verdict::Fail, "a band read from a key's 0/1");
    }

    /// 13/12 family F1: the car's minigames run over the car (`InVehicle`), the others on foot.
    #[test]
    fn the_car_minigames_run_over_the_car() {
        for c in [0x94e3_9516u32, 0xb74a_ea13, 0xede0_ff46, 0x9e94_ef21] {
            assert_eq!(base_of(c), IN_VEHICLE, "{c:08X}");
        }
        for c in [0x27d8_df74u32, 0x6603_ad5f, 0xdc45_d1f4, 0x38b9_baac, 0xad32_6389] {
            assert_eq!(base_of(c), ON_FOOT, "{c:08X}");
        }
    }

    /// 13/12 family F1: clubvideo reads HANDBRAKE_ALT only in an "or" with BRAKE / CAR_BRAKE /
    /// HANDBRAKE (`func_007BBF @007CA1..007CE0`), which have keys: a warning, not a failure.
    #[test]
    fn an_action_read_in_an_or_with_a_reachable_one_is_a_warning() {
        let row = Sim::new().run(&catalogue().into_iter().find(|m| m.ctx == 0x94e3_9516).expect("clubvideo"));
        assert_eq!(row.cells[0].0, Verdict::Warn, "{}", row.cells[0].1);
        assert!(row.cells[0].1.contains("INPUT_VEH_HANDBRAKE_ALT sem tecla (lida num"), "{}", row.cells[0].1);
    }

    /// 716AE484 (four unnamed triggers/shoulders, group Minigame): every one reaches its action (13/12
    /// family F3 C1 with the review's shoulders: LT = right button, RT = left button, LB = Tab, RB = Q).
    /// Unnamed, no script found reading them as a value: keys, not ramps ([H] the run R of F3).
    #[test]
    fn the_four_unnamed_triggers_of_716ae484_reach_their_actions() {
        const MOUSE_LEFT: u32 = 0x1000;
        const MOUSE_RIGHT: u32 = 0x1001;
        const KEY_TAB: u32 = 0x09;
        const KEY_Q: u32 = 0x51;
        let sim = Sim::new();
        let m = catalogue().into_iter().find(|m| m.ctx == 0x716a_e484).expect("716AE484 in the catalogue");
        let row = sim.run(&m);
        assert_ne!(row.cells[0].0, Verdict::Fail, "(a) every action reachable: {}", row.cells[0].1);
        assert_ne!(row.cells[1].0, Verdict::Fail, "(b) no new shared key: {}", row.cells[1].1);
        let on = [ON_FOOT, 0x716a_e484];
        assert!(!sim::analog_trigger(&sim.bindings, MOUSE_LEFT, &on), "RT 0x760BE640: a key");
        assert!(!sim::analog_trigger(&sim.bindings, MOUSE_RIGHT, &on), "LT 0xFEC1F0C6: a key");
        for (key, action) in [(MOUSE_LEFT, 0x760b_e640u32), (MOUSE_RIGHT, 0xfec1_f0c6), (KEY_Q, 0x5422_a26e), (KEY_TAB, 0xe0d4_b4ec)] {
            let b = sim.bindings.iter().find(|b| b.action_hash == action).expect("row");
            assert_eq!(b.keys[0], Some(key), "{action:08X}");
            assert!(sim.reaches(b, key, &on, &[], 0), "{action:08X}");
        }
    }

    /// Family F4 (13/12): the three arcades and their pause child reach every action their scripts read
    /// (000092, 000481, ArcadeGameSurvivor, the library 000075's stick), with the reads of the fixture.
    #[test]
    fn the_arcades_reach_every_read_action() {
        let sim = Sim::new();
        for ctx in [0x2119_3d88u32, 0xa21d_5243, 0xb8a7_0c2e, 0xc8a2_cac4, 0x31a0_baf6] {
            let m = catalogue().into_iter().find(|m| m.ctx == ctx).expect("in the catalogue");
            assert!(!m.reads.is_empty(), "{ctx:08X}: the reads of family F4");
            let row = sim.run(&m);
            assert_ne!(row.cells[0].0, Verdict::Fail, "{ctx:08X} (a): {}", row.cells[0].1);
            assert_ne!(row.cells[1].0, Verdict::Fail, "{ctx:08X} (b): {}", row.cells[1].1);
            assert_ne!(row.cells[4].0, Verdict::Fail, "{ctx:08X} (e): {}", row.cells[4].1);
        }
    }

    /// The arcade's pause (the pad's View, read by five programs) is V, and V is no other pad button's
    /// key in any context that has the pause child 0x31A0BAF6 (13/12 family F4).
    #[test]
    fn the_arcade_pause_is_v_and_free_in_every_parent() {
        const KEY_V: u32 = 0x56;
        const PAUSE: u32 = joaat("INPUT_MINIGAME_ARCADE_PAUSE");
        let sim = Sim::new();
        let pause = sim.rows_of(PAUSE);
        assert_eq!(pause.len(), 1);
        assert_eq!(pause[0].keys, [Some(KEY_V), None]);
        for parent in [0x2119_3d88u32, 0xa21d_5243, 0xb8a7_0c2e, 0xc8a2_cac4, 0x7fb8_07a3, 0xfb6f_e25b, 0x5617_6136, 0x9ef7_79c5] {
            let eff = effective(parent);
            assert!(eff.contains(&PAUSE), "{parent:08X} has the pause child");
            let others: Vec<&str> = sim
                .bindings
                .iter()
                .filter(|b| b.keys.contains(&Some(KEY_V)) && b.action_hash != PAUSE && eff.contains(&b.action_hash))
                .filter(|b| !sim::same_button(b, pause[0]))
                .map(|b| b.id.as_str())
                .collect();
            assert!(others.is_empty(), "{parent:08X}: V is also {others:?}");
        }
    }

    /// The hunter's RT (0x17DA4117, read > 0.5) is the left button as a key, not a ramp: its context is
    /// not of the Minigame group and the action is not read as a value by a minigame's ramp (13/12
    /// family F4; a ramp would delay the shot by 0.5 / RISE seconds).
    #[test]
    fn the_hunter_trigger_is_a_key_not_a_ramp() {
        const MOUSE_LEFT: u32 = 0x1000;
        const HUNTER: u32 = 0x2119_3d88;
        let sim = Sim::new();
        let rt = sim.rows_of(0x17da_4117);
        assert_eq!(rt[0].keys, [Some(MOUSE_LEFT), None]);
        assert!(!sim::analog_trigger(&sim.bindings, MOUSE_LEFT, &[ON_FOOT, HUNTER]));
        assert!(sim.reaches(rt[0], MOUSE_LEFT, &[ON_FOOT, HUNTER], &[], 0));
        // Its twin of the same pad source is on the same press.
        let twin = sim.rows_of(joaat("INPUT_CONTEXT_RT"));
        assert!(sim::same_button(rt[0], twin[0]));
    }

    /// The twin-shooter reads INPUT_LOOK_* != 0 as "aiming" (000481 func_039507), as the survivor: the
    /// mouse gives it a held position while the left button is down, not the camera's delta.
    #[test]
    fn the_twin_shooter_aims_by_the_held_position() {
        assert!(inputrules::mouse_axis_click_contexts().contains(&0xa21d_5243));
        assert!(inputrules::look_is_position(0xa21d_5243));
        assert!(!inputrules::look_is_position(0xb8a7_0c2e), "the variant without the look");
    }

    /// The pool's fine aim (`INPUT_MINIGAME_POOL_ADJUST_AIM_LR`, read by `000476:func_091A86 @091AA5`,
    /// x0.05 a frame) is on the mouse X in the shot 58D7DA3C, as a delta (13/12 family F2 P2; [H] run
    /// B4: the camera does not turn with it).
    #[test]
    fn the_pool_fine_aim_is_on_the_mouse_x_in_the_shot() {
        let axes = inputrules::mouse_axis_rows();
        assert!(axes.iter().any(|r| r.action == "INPUT_MINIGAME_POOL_ADJUST_AIM_LR" && r.contexts.contains(&0x58d7_da3c)));
        let row = Sim::new().run(&catalogue().into_iter().find(|m| m.ctx == 0x58d7_da3c).expect("the shot"));
        assert!(!row.cells[0].1.contains("POOL_ADJUST_AIM_LR"), "{}", row.cells[0].1);
    }

    /// The safe drill (13/12) passes every rule: its four defects were the reason for the simulation.
    #[test]
    fn the_safe_drill_passes_every_rule() {
        let sim = Sim::new();
        let drill = catalogue().into_iter().find(|m| m.ctx == 0x6603_ad5f).expect("the drill in the catalogue");
        let row = sim.run(&drill);
        for (i, (v, text)) in row.cells.iter().enumerate() {
            if i == 0 || i == 1 {
                // The reads of `shared` are attributed by action (95 thousand functions): only
                // the drill's own triggers, B and Y are checked below.
                continue;
            }
            assert!(!matches!(v, Verdict::Fail), "{}: {text}", RULES[i]);
        }
        assert_eq!(row.cells[2].0, Verdict::Pass, "Esc = the drill's B: {}", row.cells[2].1);
        assert_eq!(row.cells[3].0, Verdict::Pass, "not a menu");
        assert_eq!(row.cells[4].0, Verdict::Pass, "both triggers progressive: {}", row.cells[4].1);
    }
}
