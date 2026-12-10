//! `LARP_NATIVE_TABLES`: a transient descriptor table's entries gathered at
//! the title's own fill, the way RDR2's PC branch gathers a stage's table
//! (`RE\desempenho\nativar-tabela.md`).
//!
//! RDR2 (`0x1426A6064`) walks the stage's layout, takes each bound slot
//! object's ready PC descriptor (`[obj+0x18]`, made once when the view was
//! made) and copies them all with one `CopyDescriptors` (`0x1426A630C`). The
//! title's sister is its fill (`descriptor_table_fill`, `0x4D9EFD0`): the
//! same walk, copying each slot object's 32-byte record into the table. In
//! larp the "ready descriptor" is the staged view of the record's view entry
//! and generation (`crate::descriptor::stage`), and the "copy" is the list's
//! words put in scratch memory (`crate::draw`'s `put`); what larp did besides
//! was to read every record back from title memory at the draw, under the
//! record lock, two or three times an entry (`bytes_word`, `list_entry`,
//! `descriptor::view`).
//!
//! With the switch, the front end's detour of the fill ([`gathered`], after
//! the title's own fill on the same thread) takes the layout's entries and
//! each entry's 32 bytes as the fill has just written them, once; the bind of
//! that table takes them ([`take`]) and the draw builds the table's list from
//! them (`crate::tablefill::Described::Native`): one read an entry, none
//! under the lock. Everything else (staged views, their invalidation by
//! generation and `stage::moved`, the list's bits of what is readable, the
//! constants' places, the list from the fill before) is the translation's own
//! code, unchanged; a bind that finds no gather of its table, or a gather of
//! another size, builds as before.
//!
//! Values:
//! - `1`: built from the gather;
//! - `check`: gathered, built as before, and each entry's gathered bytes
//!   compared with the bytes the translation reads at the draw (nothing the
//!   card receives changes): `native table entries differing` must be 0;
//! - `check:N`: built from the gather, and one table in N compared so.
//!
//! With `LARP_PD_AB=1` and the command ranking on, `1` and `check:N` build
//! from the gather in the ranking's odd windows only (the same street, on
//! and off, in one run); `check` checks in every window.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The switch's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    /// Gathered and compared; built as before.
    Check,
    /// Built from the gather; with `every` > 0 one table in `every` is
    /// compared too.
    Native { every: u32 },
}

/// What a gather is for ([`Gather::how`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum How {
    /// No gather.
    #[default]
    None,
    /// Built from it.
    Native,
    /// Built from it and compared with title memory.
    NativeChecked,
    /// Only compared: built as before.
    Check,
}

impl How {
    /// The table's list is built from the gather.
    pub(crate) fn builds(self) -> bool {
        matches!(self, How::Native | How::NativeChecked)
    }

    /// The gather is compared with title memory at the build.
    pub(crate) fn checks(self) -> bool {
        matches!(self, How::NativeChecked | How::Check)
    }
}

/// `LARP_NATIVE_TABLES` as it reads.
fn parse(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("1") => Mode::Native { every: 0 },
        Some("check") => Mode::Check,
        Some(v) => match v.strip_prefix("check:").and_then(|n| n.trim().parse::<u32>().ok()) {
            Some(every) if every > 0 => Mode::Native { every },
            _ => Mode::Off,
        },
        None => Mode::Off,
    }
}

/// `LARP_PD_AB=1` (as `crate::predraw` reads it).
fn ab() -> bool {
    static AB: OnceLock<bool> = OnceLock::new();
    *AB.get_or_init(|| std::env::var("LARP_PD_AB").is_ok_and(|v| v.trim() == "1"))
}

/// The switch, read once (and said).
pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let raw = std::env::var("LARP_NATIVE_TABLES").ok();
        let mode = parse(raw.as_deref());
        match (&raw, mode) {
            (None, _) => {}
            (Some(v), Mode::Off) => tracing::warn!(
                value = v.as_str(),
                "native tables: LARP_NATIVE_TABLES is neither 1, check nor check:N; off"
            ),
            (Some(_), mode) => tracing::info!(
                ?mode,
                ab = ab(),
                "native tables: LARP_NATIVE_TABLES on (transient tables' entries gathered at the title's fill, \
                 0x4D9EFD0, as RDR2's 0x1426A6064 gathers a stage's ready descriptors)"
            ),
        }
        mode
    })
}

/// Whether a gather builds now, by the A/B of the ranking: always without
/// `LARP_PD_AB=1`, in odd windows with it.
fn builds_now(ab: bool, odd: bool) -> bool {
    !ab || odd
}

/// What a fill now is gathered for.
fn how_now(mode: Mode, ab: bool, odd: bool, nth: u32) -> How {
    match mode {
        Mode::Off => How::None,
        Mode::Check => How::Check,
        Mode::Native { every } if builds_now(ab, odd) => {
            if every > 0 && nth.is_multiple_of(every) {
                How::NativeChecked
            } else {
                How::Native
            }
        }
        Mode::Native { .. } => How::None,
    }
}

/// A fill's gather: the table's address and layout, its size in slots, the
/// layout's entries (as `crate::tablefill::entries` gives them) and by entry
/// the 32 bytes of its slot of the table as the fill wrote them.
#[derive(Default)]
pub(crate) struct Gather {
    pub(crate) how: How,
    pub(crate) table: u64,
    pub(crate) layout: u64,
    pub(crate) count: u32,
    pub(crate) entries: Vec<u32>,
    pub(crate) heads: Vec<[u64; 4]>,
}

impl Gather {
    /// Gathers the fill of `table` by `layout` for `how`: the entries and
    /// their bytes, read from the table now. `how` stays `None` for a layout
    /// that describes nothing.
    ///
    /// # Safety
    ///
    /// `table` and `layout` are a fill's that has just returned on this
    /// thread: the layout is title data, and the table holds every slot of
    /// its size, 32 bytes each.
    pub(crate) unsafe fn gather(&mut self, table: u64, layout: u64, how: How) {
        self.how = How::None;
        self.entries.clear();
        self.heads.clear();
        if how == How::None || table == 0 {
            return;
        }
        let Some(count) =
            crate::tablefill::entries(crate::tablefill::Described::Transient(layout), &mut self.entries)
        else {
            return;
        };
        self.heads.reserve(self.entries.len());
        for &e in &self.entries {
            let k = u64::from(e & crate::tablefill::INDEX);
            // SAFETY: a slot of the table below its size (`entries` leaves
            // out those at or past it), which the fill has just written.
            self.heads.push(unsafe { ((table + 32 * k) as *const [u64; 4]).read_unaligned() });
        }
        (self.how, self.table, self.layout, self.count) = (how, table, layout, count);
    }

    /// Moves this gather into `into` if it is of `table` by `layout` (it is
    /// then taken); else `into` has none. True if a gather of another fill
    /// was held (it is dropped: that table is built as before).
    pub(crate) fn hand(&mut self, table: u64, layout: u64, into: &mut Gather) -> bool {
        if self.how == How::None {
            into.how = How::None;
            return false;
        }
        if self.table != table || self.layout != layout {
            (self.how, into.how) = (How::None, How::None);
            return true;
        }
        std::mem::swap(&mut self.entries, &mut into.entries);
        std::mem::swap(&mut self.heads, &mut into.heads);
        (into.how, into.table, into.layout, into.count) = (self.how, table, layout, self.count);
        self.how = How::None;
        false
    }

    /// Keeps the vectors' room within `most` bytes each (a recycled list).
    pub(crate) fn trim(&mut self, most: usize) {
        self.how = How::None;
        if self.entries.capacity() * 4 > most {
            self.entries = Vec::new();
        } else {
            self.entries.clear();
        }
        if self.heads.capacity() * 32 > most {
            self.heads = Vec::new();
        } else {
            self.heads.clear();
        }
    }
}

thread_local! {
    /// The thread's last gather no bind has taken.
    static LAST: RefCell<Gather> = RefCell::new(Gather::default());
    /// The thread's count of gathers that build, for `check:N`.
    static NTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// After the title's fill of `table` by `layout` returned, on its thread
/// (the front end's detour of `descriptor_table_fill`, through
/// `crate::tablefill::filled_gathering`): the fill is gathered if the switch
/// asks it now.
pub(crate) fn gathered(table: u64, layout: u64) {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    let nth = NTH.with(|n| {
        let v = n.get();
        n.set(v.wrapping_add(1));
        v
    });
    let how = how_now(mode, ab(), crate::cmdrank::window_odd(), nth);
    LAST.with_borrow_mut(|last| {
        // SAFETY: the fill of `table` by `layout` has just returned on this
        // thread (the detour calls after the title's function).
        unsafe { last.gather(table, layout, how) };
    });
}

/// At the bind of `table`, just filled by `layout` on this thread: the
/// thread's gather of that fill, moved into `into` (or none). True if the
/// thread held a gather of another fill (handed back: counted by the caller).
pub(crate) fn take(table: u64, layout: u64, into: &mut Gather) -> bool {
    if mode() == Mode::Off {
        into.how = How::None;
        return false;
    }
    LAST.with_borrow_mut(|last| last.hand(table, layout, into))
}

/// Entries of checked tables whose gathered bytes differ from title
/// memory's: said (the first ones), counted by the caller.
pub(crate) fn differs(table: u64, k: u32, class: u32, gathered: [u64; 4], memory: Option<[u64; 4]>, words: [u32; 8]) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Relaxed) < 20 {
        tracing::warn!(
            table = format_args!("{table:#x}"),
            k,
            class,
            gathered = format_args!("{gathered:016x?}"),
            memory = format_args!("{memory:016x?}"),
            locked = format_args!("{words:08x?}"),
            "native tables: a gathered entry differs from what the translation reads (said for the first 20)"
        );
    }
}

/// The 32 bytes `head` as the eight words of a record
/// (`crate::descriptor::read_record`'s order).
pub(crate) fn words_of(head: [u64; 4]) -> [u32; 8] {
    let mut words = [0u32; 8];
    for (k, w) in head.iter().enumerate() {
        words[2 * k] = *w as u32;
        words[2 * k + 1] = (*w >> 32) as u32;
    }
    words
}

/// For the ranking's block: the switch and whether it builds in this
/// window; off, nothing.
pub(crate) fn line() -> Option<String> {
    let mode = mode();
    if mode == Mode::Off {
        return None;
    }
    let state = match mode {
        Mode::Check => "check (built as before, gathers compared)".to_string(),
        Mode::Native { every } => {
            let on = builds_now(ab(), crate::cmdrank::window_odd());
            let check = if every > 0 { format!(", one table in {every} compared") } else { String::new() };
            format!(
                "{}{check}{}",
                if on { "ON" } else { "OFF" },
                if ab() { " (LARP_PD_AB=1: on in odd windows, off in even ones)" } else { "" }
            )
        }
        Mode::Off => unreachable!(),
    };
    Some(format!("command ranking native tables in this window: LARP_NATIVE_TABLES {state}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_reads_one_check_and_check_n() {
        assert_eq!(parse(None), Mode::Off);
        assert_eq!(parse(Some("")), Mode::Off);
        assert_eq!(parse(Some("0")), Mode::Off);
        assert_eq!(parse(Some("on")), Mode::Off);
        assert_eq!(parse(Some("1")), Mode::Native { every: 0 });
        assert_eq!(parse(Some(" 1 ")), Mode::Native { every: 0 });
        assert_eq!(parse(Some("check")), Mode::Check);
        assert_eq!(parse(Some("check:64")), Mode::Native { every: 64 });
        assert_eq!(parse(Some("check:0")), Mode::Off);
        assert_eq!(parse(Some("check:x")), Mode::Off);
    }

    #[test]
    fn a_gather_builds_by_the_ab_and_checks_one_in_n() {
        assert_eq!(how_now(Mode::Off, false, true, 0), How::None);
        assert_eq!(how_now(Mode::Check, true, false, 0), How::Check, "check mode checks in every window");
        assert_eq!(how_now(Mode::Native { every: 0 }, false, false, 3), How::Native);
        assert_eq!(how_now(Mode::Native { every: 0 }, true, false, 3), How::None, "an even window of the A/B");
        assert_eq!(how_now(Mode::Native { every: 0 }, true, true, 3), How::Native);
        assert_eq!(how_now(Mode::Native { every: 4 }, false, false, 8), How::NativeChecked);
        assert_eq!(how_now(Mode::Native { every: 4 }, false, false, 9), How::Native);
        assert!(How::Native.builds() && How::NativeChecked.builds() && !How::Check.builds() && !How::None.builds());
        assert!(How::Check.checks() && How::NativeChecked.checks() && !How::Native.checks());
    }

    /// A layout of `count` slots (the title's: the count at +8, the runs at
    /// +11, +13 and +15, the words from +24) naming `words`.
    fn layout(count: u16, runs: [u8; 3], words: &[u32]) -> Vec<u8> {
        let mut l = vec![0u8; 24 + 4 * words.len()];
        l[8..10].copy_from_slice(&count.to_le_bytes());
        (l[11], l[13], l[15]) = (runs[0], runs[1], runs[2]);
        for (i, w) in words.iter().enumerate() {
            l[24 + 4 * i..28 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        l
    }

    #[test]
    fn a_gather_holds_the_tables_entries_as_the_fill_wrote_them() {
        // Two views and a constant buffer view at slots 3, 0 and 5 of a
        // table of 6 (slots 1, 2 and 4 named by no entry).
        let words = [3 << 16 | 7, 0 << 16 | 2, 5 << 16 | 1];
        let l = layout(6, [2, 0, 1], &words);
        let mut table = vec![[0u64; 4]; 6];
        for (k, slot) in table.iter_mut().enumerate() {
            *slot = [k as u64 + 1, 0x1000 + k as u64, 0x2000, 0x3000 + k as u64];
        }
        let mut g = Gather::default();
        // SAFETY: a layout and a table of its size, alive here.
        unsafe { g.gather(table.as_ptr() as u64, l.as_ptr() as u64, How::Native) };
        let mut by_layout = Vec::new();
        let count = crate::tablefill::entries(
            crate::tablefill::Described::Transient(l.as_ptr() as u64),
            &mut by_layout,
        );
        assert_eq!(Some(g.count), count, "the table's size, as the translation reads it");
        assert_eq!(g.entries, by_layout, "the entries, as the translation reads them");
        let read: Vec<[u64; 4]> =
            g.entries.iter().map(|e| table[(e & crate::tablefill::INDEX) as usize]).collect();
        assert_eq!(g.heads, read, "each entry's 32 bytes, as the translation reads them at the draw");
        // Handed to the bind of the same table only, once.
        let mut slot = Gather::default();
        assert!(g.hand(table.as_ptr() as u64, l.as_ptr() as u64 + 8, &mut slot), "another fill's gather is handed back");
        assert_eq!(slot.how, How::None, "another table's bind takes nothing");
        // SAFETY: as above.
        unsafe { g.gather(table.as_ptr() as u64, l.as_ptr() as u64, How::Native) };
        assert!(!g.hand(table.as_ptr() as u64, l.as_ptr() as u64, &mut slot));
        assert_eq!((slot.how, slot.count, slot.heads.len()), (How::Native, 6, 3));
        let mut again = Gather::default();
        assert!(!g.hand(table.as_ptr() as u64, l.as_ptr() as u64, &mut again));
        assert_eq!(again.how, How::None, "a gather is taken once");
        // No gather asked: nothing held.
        // SAFETY: as above.
        unsafe { g.gather(table.as_ptr() as u64, l.as_ptr() as u64, How::None) };
        assert!(g.how == How::None && g.heads.is_empty());
    }

    #[test]
    fn a_head_reads_as_the_records_words() {
        let head = [0x0000_0002_5649_4576u64, 0x0000_0000_0000_0007, 0x1111_1111_2222_2222, 0x3333_3333_4444_4444];
        let bytes: Vec<u8> = head.iter().flat_map(|w| w.to_le_bytes()).collect();
        let by_bytes: Vec<u32> = bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(words_of(head).to_vec(), by_bytes);
    }
}
