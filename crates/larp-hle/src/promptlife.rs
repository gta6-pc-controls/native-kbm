//! Probe of a button prompt's life after its build (build 1.0.2.1, RVAs from
//! the preferred base `0x140000000`). Log only, off by default:
//! `LARP_PROMPT_LIFE_PROBE=1` (`input-probes` / `diagnostics` builds).
//! Nothing of the title's is written.
//!
//! Why (13/12, VODKA 0.7.0, the safe training mission): "hold R to confirm"
//! was built once (`INPUT_INTERACT_LOCKON_POS`, a `@shown` route whose
//! prompt was built with only the base context on) and never again while it
//! stayed on screen, so `crate::keymap` cannot tell from the builds when it
//! goes away. This probe looks for the title's own sign of it: the objects
//! the builders worked on, read again at every mapper update.
//!
//! What is watched, per watched action (`LARP_PROMPT_LIFE_ACTIONS`, names or
//! `0xHASH`, comma separated; default `INPUT_INTERACT_LOCKON_POS`,
//! `INPUT_INTERACT_LOCKON_NEG`), when `crate::promptroute` sees its token:
//! - the prompt `0xbb75b0` builds (`rcx`) and the prompt `0x47e480` /
//!   `0xb1ea80` fill (`rdx`): `+0x00..+0x90` (`+0x8` the id the widget
//!   copies, `+0xc` style, `+0x30` flags, strings `+0x38/+0x48/+0x58`, the
//!   action pairs `{u16 id, u8 user, u8}` at `+0x6c`, count `+0x84`, `+0x88`
//!   that the widget copies);
//! - the widget of `0xb1ea80` (`rcx`; its caller `0xb1e8d0` keeps the
//!   prompt's `+0x8` at `+0x2ec`, `+0x88` at `+0x2e8` and flags at
//!   `+0x2f0..+0x2f5`): `+0x2e0..+0x300`;
//! - the world prompt of `0x47e480` (`rcx`; it starts with `cmp byte
//!   [rcx+0xc7c], 0`): `+0xc60..+0xca0`.
//!
//! Each watched object is read through `crate::memcheck`'s guarded copy at
//! every mapper update (`crate::nativekbm`'s tick); a line when its bytes
//! change (offset: old -> new, by u32), when it becomes unreadable, and one
//! when it is first noted. The changes at the moment the prompt leaves the
//! screen give the end of the route. At most [`MAX_WATCHED`] objects (the
//! oldest is dropped) and [`MAX_LINES`] lines.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use crate::namehash::joaat;

/// The kinds of object a builder hands over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// The prompt (`0xbb75b0`'s `rcx`, or `0x47e480` / `0xb1ea80`'s `rdx`): no longer
    /// watched (13/12: an object on the builder's stack, its bytes change every frame).
    #[cfg_attr(not(test), allow(dead_code))]
    Prompt,
    /// `0xb1ea80`'s `rcx`.
    Widget,
    /// `0x47e480`'s `rcx`.
    World,
}

impl Kind {
    /// The bytes read: (first offset, length).
    const fn span(self) -> (usize, usize) {
        match self {
            Kind::Prompt => (0x00, 0x90),
            Kind::Widget => (0x2e0, 0x20),
            Kind::World => (0xc60, 0x40),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Kind::Prompt => "prompt",
            Kind::Widget => "widget (0xb1ea80 rcx)",
            Kind::World => "world prompt (0x47e480 rcx)",
        }
    }
}

const MAX_WATCHED: usize = 12;
/// Lines at most (`LARP_PROMPT_LIFE_LINES`, default 600).
static MAX_LINES: LazyLock<u32> = LazyLock::new(|| {
    std::env::var("LARP_PROMPT_LIFE_LINES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(600)
});
/// The world prompt's frame stamp (`crate::keymap`'s end of a `@shown` route): its moves are
/// not lines of their own; it stopping or moving again is.
const WORLD_STAMP: usize = 0xc78;

struct Watched {
    action: u32,
    kind: Kind,
    at: usize,
    /// The last bytes read (`None`: not read yet or unreadable).
    last: Option<Vec<u8>>,
    noted_frame: u64,
    /// The world prompt's stamp stood still at the last read.
    stamp_still: bool,
}

static ON: LazyLock<bool> = LazyLock::new(|| larp_core::switch::on("LARP_PROMPT_LIFE_PROBE"));
static ACTIONS: LazyLock<Vec<u32>> = LazyLock::new(|| {
    parse_actions(std::env::var("LARP_PROMPT_LIFE_ACTIONS").ok().as_deref().unwrap_or(""))
});
static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());
static LINES: AtomicU32 = AtomicU32::new(0);

/// `LARP_PROMPT_LIFE_PROBE=1`.
pub fn active() -> bool {
    *ON
}

/// The watched actions: names (joaat of the lower-case name) or `0xHASH`;
/// empty = the confirm / cancel of a lock-on or a question.
fn parse_actions(list: &str) -> Vec<u32> {
    let mut out: Vec<u32> = list
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => Some(joaat(s)),
        })
        .collect();
    if out.is_empty() {
        out = vec![joaat("INPUT_INTERACT_LOCKON_POS"), joaat("INPUT_INTERACT_LOCKON_NEG")];
    }
    out
}

fn line_allowed() -> bool {
    LINES.fetch_add(1, Ordering::Relaxed) < *MAX_LINES
}

/// `crate::promptroute`: a builder gave the token of `action`; `objects` are
/// what this thread's builders work on now (0 = none).
pub(crate) fn note(action: u32, objects: &[(Kind, usize)]) {
    if !active() || !ACTIONS.contains(&action) {
        return;
    }
    let frame = larp_gpu::frame::current();
    let mut watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    for &(kind, at) in objects {
        if at < 0x1_0000 || watched.iter().any(|w| w.action == action && w.kind == kind && w.at == at) {
            continue;
        }
        if watched.len() == MAX_WATCHED {
            watched.remove(0);
        }
        if line_allowed() {
            tracing::info!(
                action = format_args!("{action:#010x}"),
                object = kind.name(),
                at = format_args!("{at:#x}"),
                frame,
                "prompt life probe: object noted at the prompt's build (read again at every mapper update)"
            );
        }
        watched.push(Watched { action, kind, at, last: None, noted_frame: frame, stamp_still: false });
    }
}

/// The u32 words that differ: `+off: old -> new` (offsets from the object),
/// the word at `skip` left out.
#[cfg(test)]
fn diff_words(first: usize, old: &[u8], new: &[u8]) -> String {
    diff_words_but(first, old, new, None)
}

fn diff_words_but(first: usize, old: &[u8], new: &[u8], skip: Option<usize>) -> String {
    old.chunks(4)
        .zip(new.chunks(4))
        .enumerate()
        .filter(|(i, (a, b))| a != b && Some(first + i * 4) != skip)
        .map(|(i, (a, b))| format!("+{:#x}: {} -> {}", first + i * 4, hex_word(a), hex_word(b)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn hex_word(bytes: &[u8]) -> String {
    let mut w = [0u8; 4];
    w[..bytes.len()].copy_from_slice(bytes);
    format!("{:08x}", u32::from_le_bytes(w))
}

/// Every mapper update (`crate::nativekbm`'s tick): reads the watched objects.
pub fn tick() {
    let frame = larp_gpu::frame::current();
    let mut watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    for w in watched.iter_mut() {
        let (first, len) = w.kind.span();
        let mut now = vec![0u8; len];
        // SAFETY: an object of the title's heap that a builder worked on;
        // read through `crate::memcheck`'s guarded copy (a page gone fails the
        // read instead of faulting); nothing of ours writes it.
        let readable = unsafe { crate::memcheck::read_bytes(w.at + first, &mut now) };
        let skip = (w.kind == Kind::World).then_some(WORLD_STAMP);
        if let (Some(old), true, Some(at)) = (&w.last, readable, skip) {
            let word = |b: &[u8]| b.get(at - first..at - first + 4).map(|x| x.to_vec());
            let still = word(old) == word(&now);
            if still != w.stamp_still {
                w.stamp_still = still;
                if line_allowed() {
                    tracing::info!(
                        action = format_args!("{:#010x}", w.action),
                        at = format_args!("{:#x}", w.at),
                        stamp = %word(&now).map_or_else(|| "-".to_owned(), |b| hex_word(&b)),
                        frames_since_noted = frame.saturating_sub(w.noted_frame),
                        frame,
                        "prompt life probe: world prompt's frame stamp (+0xc78) {}",
                        if still { "stopped" } else { "moves again" }
                    );
                }
            }
        }
        match (&w.last, readable) {
            (Some(old), true) if *old != now => {
                let changed = diff_words_but(first, old, &now, skip);
                if !changed.is_empty() && line_allowed() {
                    tracing::info!(
                        action = format_args!("{:#010x}", w.action),
                        object = w.kind.name(),
                        at = format_args!("{:#x}", w.at),
                        frames_since_noted = frame.saturating_sub(w.noted_frame),
                        changed = %changed,
                        frame,
                        "prompt life probe: object changed"
                    );
                }
                w.last = Some(now);
            }
            (None, true) => w.last = Some(now),
            (Some(_), false) => {
                if line_allowed() {
                    tracing::info!(
                        action = format_args!("{:#010x}", w.action),
                        object = w.kind.name(),
                        at = format_args!("{:#x}", w.at),
                        frames_since_noted = frame.saturating_sub(w.noted_frame),
                        frame,
                        "prompt life probe: object no longer readable"
                    );
                }
                w.last = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_actions_default_to_the_confirm_and_cancel() {
        assert_eq!(parse_actions(""), vec![0xf63a_17f9, 0x26a1_8f47]);
        assert_eq!(parse_actions(" INPUT_INTERACT_LOCKON_POS , 0x1234ABCD,"), vec![0xf63a_17f9, 0x1234_abcd]);
    }

    #[test]
    fn a_change_is_said_by_word_with_its_offset() {
        let old = [1u8, 0, 0, 0, 2, 0, 0, 0, 3, 0];
        let new = [1u8, 0, 0, 0, 9, 0, 0, 0, 3, 7];
        assert_eq!(diff_words(0x2e0, &old, &new), "+0x2e4: 00000002 -> 00000009, +0x2e8: 00000003 -> 00000703");
        assert_eq!(diff_words(0, &old, &old), "");
    }

    #[test]
    fn the_world_stamp_is_left_out_of_the_changes() {
        let old = [1u8, 0, 0, 0, 2, 0, 0, 0];
        let new = [9u8, 0, 0, 0, 3, 0, 0, 0];
        assert_eq!(diff_words_but(0xc74, &old, &new, Some(0xc78)), "+0xc74: 00000001 -> 00000009");
    }

    #[test]
    fn the_spans_cover_the_fields_the_builders_use() {
        let covers = |k: Kind, off: usize| {
            let (a, n) = k.span();
            (a..a + n).contains(&off)
        };
        for off in [0x8, 0xc, 0x30, 0x6c, 0x84, 0x88] {
            assert!(covers(Kind::Prompt, off), "{off:#x}");
        }
        for off in [0x2e0, 0x2e8, 0x2ec, 0x2f0, 0x2f5] {
            assert!(covers(Kind::Widget, off), "{off:#x}");
        }
        assert!(covers(Kind::World, 0xc7c));
    }
}
