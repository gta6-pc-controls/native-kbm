//! Live column alignment for rows which already use native AUTO widths.
//!
//! Reuse the existing UI layout notification; no additional detour.  A
//! vertical stack of identically anchored two-child prompt rows gets a
//! shared key column.  Only the inner margin of each label is extended.
//! The key, the text's outer margin, the row's native gap and the key's
//! own measurement remain native.  Mark only changed labels for reflow.
//! No cached widget address is ever walked: ownership is checked against
//! the fresh children of the live layout callback, including when undoing.

mod preview;
mod shared_live;

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::{
    INVALIDATE_ARRANGE, INVALIDATE_MEASURE, INVALIDATE_PARENT, InvalidateParentFn,
    InvalidateSelfFn, UI_ICON_VTABLE, base, joaat_exact, key_icons_on, peek,
};

const STACK: usize = 0x0631_ad00; // rage__fwuiStackPanel, not fwuiWrapPanel
const PARAMS: usize = 0x0631_6bd0; // rage__StackPanelParams
const PANEL: usize = 0x0631_0470;
const TEXT: usize = 0x061a_2c90;
const LIMIT: usize = 12;
const HISTORY: usize = 128;
const LEFT: u32 = 0;
const RIGHT: u32 = 2;
const HORIZONTAL: u32 = 0;
const VERTICAL: u32 = 1;
const AUTO: u32 = 1;
const EPS: f32 = 0.25;

static READY: AtomicBool = AtomicBool::new(false);
static LINES: AtomicU32 = AtomicU32::new(0);
static CHECKS: AtomicU32 = AtomicU32::new(0);
static APPLIED: AtomicU32 = AtomicU32::new(0);

// Confirm BOTH the reflected type and its layout functions. Checking
// that a vtable agrees with its own functions alone accepts the wrong
// class when all three addresses came from the same wrapping panel.
const CHECK_SLOTS: &[(usize, usize, usize)] = &[
    (STACK, 0x18, 0x02a3_d300),
    (STACK, 0x20, 0x02a3_d340),
    (STACK, 0x138, 0x00b4_5a20),
    (STACK, 0x2e0, 0x007b_d0b0),
    (PARAMS, 0x18, 0x02a3_c8d0),
    (PANEL, 0x18, 0x02a2_c600),
    (TEXT, 0x130, 0x007b_ed20),
    (UI_ICON_VTABLE, 0x130, 0x05c9_b9b0),
];

/// # Safety
/// Image mapped and idle, as for the containing module's install.
pub(super) unsafe fn validate(b: usize) {
    // SAFETY: read-only image metadata through the guarded reader.
    let ready = unsafe {
        b != 0
            && peek::<u32>(b + 0x0697_5200) == Some(joaat_exact("rage__fwuiStackPanel"))
            && peek::<u32>(b + 0x0697_4780) == Some(joaat_exact("rage__StackPanelParams"))
            && CHECK_SLOTS
                .iter()
                .all(|&(table, off, target)| peek::<usize>(b + table + off) == Some(b + target))
    };
    READY.store(ready, Ordering::Release);
    unsafe { shared_live::configure(b, ready) };
    unsafe { preview::configure(b, ready) };
    if ready {
        tracing::info!("wide key caps V4: AUTO + native StackPanel text columns enabled");
    } else {
        tracing::warn!("wide key caps V4: unknown StackPanel types; keeping AUTO only");
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Id {
    group: usize,
    row: usize,
    icon: usize,
    label: usize,
    side: u32,
}

impl Id {
    fn inner(self) -> usize {
        self.label + if self.side == RIGHT { 0x38 } else { 0x30 }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Saved {
    id: Id,
    original: f32,
    extra: f32,
    label_width: f32,
}

#[derive(Default)]
struct Recent {
    entries: Vec<Saved>,
    next: usize,
}

impl Recent {
    fn owned(&self, id: Id, live: f32) -> Option<Saved> {
        self.entries
            .iter()
            .copied()
            .find(|v| v.id == id && (v.original + v.extra).to_bits() == live.to_bits())
    }

    fn record(&mut self, entry: Saved) {
        // A recycled label or style supersedes the old owner.
        self.entries.retain(|s| s.id.label != entry.id.label);
        if entry.extra <= EPS {
            return;
        }
        if self.entries.len() < HISTORY {
            self.entries.push(entry);
        } else {
            self.entries[self.next] = entry;
            self.next = (self.next + 1) % HISTORY;
        }
    }
}

thread_local! {
    static RECENT: RefCell<Recent> = RefCell::new(Recent::default());
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Default, Debug)]
struct Row {
    id: Id,
    visible: bool,
    wide: bool,
    icon_first: bool,
    key: f32,
    label: f32,
    gap: f32,
    margin: f32,
    previous: f32,
    outer: f32,
}

impl Row {
    fn extra(self, column: f32) -> f32 {
        if self.visible && column > 0.0 && sane(self.key) && self.key > 0.0 {
            (column - self.key).max(0.0)
        } else {
            0.0
        }
    }
}

fn sane(v: f32) -> bool {
    v.is_finite() && (0.0..=16384.0).contains(&v)
}

/// Returning zero also clears our contributions when a row disappears,
/// a wide key is rebound, the device changes or a translation won't fit.
fn column(rows: &[Row], available: f32, keyboard: bool) -> f32 {
    if !keyboard || !sane(available) || available <= 0.0 {
        return 0.0;
    }
    let mut count = 0;
    let mut widest = 0.0_f32;
    let mut narrowest = f32::MAX;
    let mut wide = false;
    let mut rest = 0.0_f32;
    let mut gap = None;
    for r in rows.iter().filter(|r| r.visible) {
        if !sane(r.key)
            || r.key <= 0.0
            || !sane(r.label)
            || r.label <= 0.0
            || !sane(r.gap)
            || !sane(r.outer)
            || !sane(r.margin)
            || gap.is_some_and(|g: f32| (g - r.gap).abs() > EPS)
        {
            return 0.0;
        }
        gap = Some(r.gap);
        count += 1;
        wide |= r.wide;
        widest = widest.max(r.key);
        narrowest = narrowest.min(r.key);
        rest = rest.max(r.label + r.gap + r.outer);
    }
    if count < 2 || !wide || widest - narrowest <= EPS || widest + rest > available + 1.0 {
        0.0
    } else {
        widest
    }
}

// All reads below are of live UI objects, reached by guarded reads from
// the UI thread's current callback, never from the ownership ledger.
unsafe fn parent(e: usize) -> Option<usize> {
    // SAFETY: common UI element parent, not retained.
    unsafe { peek::<usize>(e + 0x70).filter(|&p| p != 0) }
}

unsafe fn stack(e: usize, b: usize) -> Option<(u32, f32, bool)> {
    // SAFETY: exact widget and parameter classes before typed fields.
    unsafe {
        if peek::<usize>(e)? != b + STACK {
            return None;
        }
        let p = peek::<usize>(e + 0xe8)?;
        if p == 0 || peek::<usize>(p)? != b + PARAMS {
            return None;
        }
        Some((peek(p + 0x1c)?, peek(p + 0x18)?, peek::<u8>(p + 0x20)? != 0))
    }
}

unsafe fn children(e: usize) -> Option<(usize, usize)> {
    // SAFETY: verified panel. Its child vector has count and base here.
    unsafe {
        let n = peek::<u32>(e + 0x16c)? as usize;
        let p = peek::<usize>(e + 0x170)?;
        (p != 0 && (1..=LIMIT).contains(&n)).then_some((p, n))
    }
}

unsafe fn visible(e: usize) -> Option<bool> {
    // SAFETY: effective, not just locally declared, visibility.
    match unsafe { peek::<u8>(e + 0x155)? } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

unsafe fn locate(e: usize, vt: usize, b: usize) -> Option<usize> {
    // SAFETY: current widget has a checked class.  At most one plain
    // panel can sit between a row and the column (radio alternatives).
    unsafe {
        let mut row = if vt == b + STACK || vt == b + PANEL {
            e
        } else {
            parent(e)?
        };
        if peek::<usize>(row)? == b + PANEL {
            row = parent(row)?;
        }
        let (axis, _, _) = stack(row, b)?;
        if axis == VERTICAL {
            return Some(row);
        }
        if axis != HORIZONTAL {
            return None;
        }
        let mut group = parent(row)?;
        if peek::<usize>(group)? == b + PANEL {
            group = parent(group)?;
        }
        (stack(group, b)?.0 == VERTICAL).then_some(group)
    }
}

unsafe fn margins(e: usize) -> Option<f32> {
    // SAFETY: the same two per-instance margins native layout sums.
    unsafe { Some(peek::<f32>(e + 0x30)? + peek::<f32>(e + 0x38)?) }
}

unsafe fn row_info(id: Id, b: usize) -> Option<Row> {
    // SAFETY: a freshly enumerated row with a verified owning panel.
    unsafe {
        let row = id.row;
        let (axis, gap, reverse) = stack(row, b)?;
        if axis != HORIZONTAL || reverse {
            return None;
        }
        let (list, 2) = children(row)? else {
            return None;
        };
        let [first, last] = peek::<[usize; 2]>(list)?;
        // Native child order, not the container's anchor, selects which
        // object faces which side of the gutter.
        let icon_first = if shared_live::enabled() {
            peek::<usize>(first)? == b + UI_ICON_VTABLE
        } else {
            id.side == LEFT
        };
        let (icon, label) = if icon_first { (first, last) } else { (last, first) };
        if icon == 0
            || label == 0
            || peek::<usize>(icon)? != b + UI_ICON_VTABLE
            || peek::<usize>(label)? != b + TEXT
            || parent(icon)? != row
            || parent(label)? != row
        {
            return None;
        }
        let id = Id { icon, label, ..id };
        let live = peek::<f32>(id.inner())?;
        let saved = RECENT.with(|s| s.borrow().owned(id, live));
        let (margin, previous) = saved.map_or((live, 0.0), |s| (s.original, s.extra));
        let mut out = Row {
            id,
            gap,
            margin,
            previous,
            icon_first,
            ..Row::default()
        };
        if !visible(row)? || !visible(icon)? || !visible(label)? {
            return Some(out);
        }
        if peek::<u32>(icon + 0x58)? != AUTO || peek::<u32>(label + 0x58)? == 0 {
            return None;
        }
        // Some dynamic rows have no anchor of their own. In that case
        // the explicit right-group / right-label pair and mirrored
        // control order own the alignment. Never depend on the icon's
        // dynamic token having arrived before layout.
        let row_side = peek::<u32>(row + 0x60)?;
        if row_side != id.side
            && !(id.side == RIGHT
                && peek::<u32>(label + 0x60)? == RIGHT
                && matches!(row_side, 0 | 3 | 4))
        {
            return None;
        }
        out.visible = true;
        out.key = peek::<f32>(icon + 0x98)?;
        let measured = peek::<f32>(label + 0x98)?;
        // Sibling updates can observe the new margin *before* native
        // measure consumes it. Subtracting it then would double-count
        // the contribution and could make short labels oscillate.
        out.label = if let Some(s) = saved
            && peek::<u32>(label + 0x148)? & 0x100 != 0
        {
            s.label_width
        } else {
            measured - previous
        };
        out.outer = margins(row)?;
        // Distinguish a single native wide keyboard key from a pair of
        // ordinary controller images. Use the layout's measured advance,
        // including padding/scale, for the column, not the design width.
        out.wide = peek::<u32>(icon + 0x200)? == 1 && peek::<f32>(icon + 0x1d0)? > 64.0;
        Some(out)
    }
}

struct Group {
    rows: [Row; LIMIT],
    n: usize,
    budget: f32,
}

impl Group {
    unsafe fn collect(group: usize, b: usize) -> Option<Self> {
        // SAFETY: vertical native stack confirmed by locate. Children are
        // obtained afresh on every visit, with back-pointers checked.
        unsafe {
            let side = peek::<u32>(group + 0x60)?;
            if !matches!(side, LEFT | RIGHT) {
                return None;
            }
            let (list, count) = children(group)?;
            let mut g = Group {
                rows: [Row::default(); LIMIT],
                n: 0,
                budget: 0.0,
            };
            for i in 0..count {
                let p = peek::<usize>(list + i * 8)?;
                if p == 0 || parent(p)? != group {
                    return None;
                }
                if peek::<usize>(p)? == b + PANEL {
                    // A transparent alternatives panel may contain
                    // several rows but cannot display two simultaneously.
                    if (!shared_live::enabled() && side != LEFT)
                        || peek::<u32>(p + 0x60)? != side
                        || peek::<u32>(p + 0x58)? != AUTO
                        || margins(p)?.abs() > EPS
                    {
                        return None;
                    }
                    let (items, n) = children(p)?;
                    let mut selected = 0;
                    for j in 0..n {
                        let row = peek::<usize>(items + j * 8)?;
                        if row == 0 || parent(row)? != p {
                            return None;
                        }
                        let mut r = row_info(
                            Id {
                                group,
                                row,
                                side,
                                ..Id::default()
                            },
                            b,
                        )?;
                        r.visible &= visible(p)?;
                        selected += usize::from(r.visible);
                        if selected > 1 {
                            return None;
                        }
                        *g.rows.get_mut(g.n)? = r;
                        g.n += 1;
                    }
                } else {
                    let r = row_info(
                        Id {
                            group,
                            row: p,
                            side,
                            ..Id::default()
                        },
                        b,
                    )?;
                    *g.rows.get_mut(g.n)? = r;
                    g.n += 1;
                }
            }
            // AUTO groups may be as narrow as today's longest row, even
            // when the allocated parent still has room for a wider column.
            let here = peek::<f32>(group + 0x118)?;
            if sane(here) {
                g.budget = here;
            }
            if let Some(owner) = parent(group) {
                let free = peek::<f32>(owner + 0x118)? - margins(group)?;
                if sane(free) && free > 0.0 {
                    g.budget = if peek::<u32>(group + 0x58)? == AUTO {
                        g.budget.max(free)
                    } else {
                        g.budget.min(free)
                    };
                }
            }
            let max_width = peek::<f32>(group + 0x40)?;
            if sane(max_width) && max_width > 0.0 {
                g.budget = g.budget.min(max_width);
            }
            Some(g)
        }
    }
}

/// A single guarded write for a known, live instance. Recheck that the
/// native style did not replace this margin between sampling and commit.
/// No child list, layout params object, alignment enum or RAW width is
/// edited. Separated from invalidation so tests can exercise the same
/// guarded native reads and writes on a synthetic live layout graph.
unsafe fn set_margin(r: Row, target: f32, b: usize) -> bool {
    let delta = r.extra(target);
    if (delta - r.previous).abs() <= EPS {
        return false;
    }
    let at = r.id.inner();
    // SAFETY: all identities are from the validated current group,
    // not from RECENT. Guarded copies and no callbacks during the write.
    unsafe {
        if !sane(r.margin + delta)
            || parent(r.id.label) != Some(r.id.row)
            || peek::<usize>(r.id.label) != Some(b + TEXT)
            || peek::<f32>(at) != Some(r.margin + r.previous)
            || !crate::memcheck::write(at, r.margin + delta)
        {
            return false;
        }
        RECENT.with(|s| {
            s.borrow_mut().record(Saved {
                id: r.id,
                original: r.margin,
                extra: delta,
                label_width: r.label,
            })
        });
    }
    true
}

/// SAFETY: only for the same verified UI group used by set_margin.
/// The title's own invalidations make native measure and arrange both
/// consume the new spacing on their next pass.
unsafe fn apply(r: Row, target: f32, b: usize) -> bool {
    // SAFETY: all three calls are the same as the UIIcon-size path.
    unsafe {
        if !set_margin(r, target, b) {
            return false;
        }
        std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_MEASURE)(r.id.label);
        std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_ARRANGE)(r.id.label);
        std::mem::transmute::<usize, InvalidateParentFn>(b + INVALIDATE_PARENT)(
            r.id.row, r.id.label,
        );
    }
    true
}

/// # Safety
/// The existing layout callback's live widget after native update. The
/// parent and child topology is read only while the current UI thread
/// owns it. No new entry point is installed.
pub(super) unsafe fn update(element: usize, vt: usize, flags: u32) {
    // Passive display-lifetime evidence only; cannot submit, confirm, or restore margins.
    if flags == 0 && shared_live::enabled() {
        unsafe { shared_live::observe_denied_zero(element, vt) };
    }
    if !READY.load(Ordering::Acquire) || element == 0 || !super::wide_caps_active()
        || (flags == 0 && (!shared_live::enabled() || !shared_live::accept_layout_callback(flags)))
    {
        return;
    }
    let b = base();
    if b == 0 || !matches!(vt.wrapping_sub(b), UI_ICON_VTABLE | STACK | PANEL | TEXT) {
        return;
    }
    if BUSY.with(|c| c.replace(true)) {
        return;
    }
    struct Exit;
    impl Drop for Exit {
        fn drop(&mut self) {
            BUSY.with(|c| c.set(false));
        }
    }
    let _exit = Exit;
    // A zero-flag callback is only a possible retry of the recorded HUD
    // group. Do not use it to enter unrelated Control-page work.
    if flags != 0 && unsafe { preview::visit(element, vt, b) } { return; }

    // SAFETY: the exact live classes and back-pointers are checked as
    // the group is traversed; no reads outside its immediate hierarchy.
    let group = unsafe { locate(element, vt, b) };
    if shared_live::enabled() {
        // SAFETY: the native callback owns its current widget and ancestors.
        if let Some(g) = group {
            unsafe { shared_live::update(g, b, flags) };
        } else if flags != 0 {
            unsafe { shared_live::cleanup_current(element, vt, b) };
        } else {
            // Zero flags do not authorize general cleanup of stable groups.
            unsafe { shared_live::cleanup_due_unlocated(element, vt, b) };
        }
        return;
    }
    let Some(group) = group else { return; };
    // SAFETY: vertical StackPanel from the current element.
    let Some(g) = (unsafe { Group::collect(group, b) }) else {
        // Explicit rejection diagnostics for the known layouts. A name
        // is only used for logging; it cannot authorize or block a write.
        if vt == b + UI_ICON_VTABLE && CHECKS.load(Ordering::Relaxed) < 18 {
            // SAFETY: same verified parent as above.
            let (name, side, mode, count, row_side, icon_mode) = unsafe {
                let row = parent(element);
                (
                    peek::<u32>(group + 0x134).unwrap_or(0),
                    peek::<u32>(group + 0x60),
                    peek::<u32>(group + 0x58),
                    peek::<u32>(group + 0x16c),
                    row.and_then(|p| peek::<u32>(p + 0x60)),
                    peek::<u32>(element + 0x58),
                )
            };
            if CHECKS.fetch_add(1, Ordering::Relaxed) < 18 {
                tracing::info!(
                    name,
                    ?side,
                    ?mode,
                    ?count,
                    ?row_side,
                    ?icon_mode,
                    frame = larp_gpu::frame::current(),
                    "wide key caps V4: vertical group skipped (not a complete prompt column)"
                );
            }
        }
        return;
    };
    let rows = &g.rows[..g.n];
    let keyboard = key_icons_on();
    let target = column(rows, g.budget, keyboard);
    let mut changed = 0;
    for &r in rows {
        // SAFETY: fresh live group enumerated in this callback.
        changed += usize::from(unsafe { apply(r, target, b) });
    }
    if (changed > 0 && APPLIED.fetch_add(1, Ordering::Relaxed) < 50)
        || (changed == 0 && LINES.fetch_add(1, Ordering::Relaxed) < 28)
    {
        let detail = rows
            .iter()
            .filter(|r| r.visible)
            .map(|r| {
                format!(
                    "key={:.1} text={:.1} gap={:.1} extra={:.1}",
                    r.key,
                    r.label,
                    r.gap,
                    r.extra(target)
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        tracing::info!(keyboard, target, changed, budget = g.budget, rows = %detail,
            side = if rows[0].id.side == RIGHT { "right" } else { "left" },
            frame = larp_gpu::frame::current(), "wide key caps V4: AUTO prompt column");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(side: u32, key: f32, label: f32) -> Row {
        Row {
            id: Id {
                side,
                ..Id::default()
            },
            visible: true,
            wide: key > 64.0,
            key,
            label,
            gap: 16.0,
            ..Row::default()
        }
    }

    #[test]
    fn measured_keyboard_rows_are_mirrored_without_moving_keycaps() {
        for side in [LEFT, RIGHT] {
            let rows = [row(side, 96.0, 96.0), row(side, 136.0, 96.0)];
            let w = column(&rows, 248.0, true);
            assert_eq!(w, 136.0);
            assert_eq!(rows[0].extra(w), 40.0);
            assert_eq!(rows[1].extra(w), 0.0);
            let inner = if side == RIGHT { 0x38 } else { 0x30 };
            for r in rows {
                assert_eq!(r.id.inner(), inner);
                assert_eq!(r.key + r.extra(w) + r.gap, 152.0);
            }
        }
        // Scaled and padded icons: the live desired width is authoritative.
        let mut swim = [
            row(RIGHT, 90.0 + 23.0 + 4.0, 109.0),
            row(RIGHT, 128.0 + 23.0 + 4.0, 109.0),
        ];
        for r in &mut swim {
            r.gap = 0.0;
        }
        assert_eq!(swim[0].extra(column(&swim, 264.0, true)), 38.0);
        let radio = [row(LEFT, 136.0, 96.0), row(LEFT, 64.0, 230.0)];
        assert_eq!(radio[1].extra(column(&radio, 552.0, true)), 72.0);
    }

    #[test]
    fn no_padding_on_hidden_equal_controller_single_overflow_or_bad_values() {
        let mut r = [row(RIGHT, 64.0, 180.0), row(RIGHT, 136.0, 96.0)];
        assert_eq!(column(&r, 300.0, true), 0.0);
        assert_eq!(column(&r, 600.0, false), 0.0);
        assert_eq!(column(&r[..1], 600.0, true), 0.0);
        assert_eq!(column(&[r[1]; 2], 600.0, true), 0.0);
        r[1].visible = false;
        assert_eq!(column(&r, 600.0, true), 0.0);
        assert_eq!(r[1].extra(150.0), 0.0);
        r[1].visible = true;
        r[1].wide = false;
        assert_eq!(column(&r, 600.0, true), 0.0);
        r[1].wide = true;
        r[1].label = f32::NAN;
        assert_eq!(column(&r, 600.0, true), 0.0);
    }

    #[test]
    fn original_margin_is_only_reused_for_the_same_live_row_and_written_value() {
        let id = Id {
            group: 1,
            row: 2,
            icon: 3,
            label: 4,
            side: RIGHT,
        };
        let mut recent = Recent::default();
        let saved = Saved {
            id,
            original: 2.0,
            extra: 40.0,
            label_width: 32.0,
        };
        recent.record(saved);
        assert_eq!(recent.owned(id, 42.0).unwrap().original, 2.0);
        assert!(recent.owned(id, 2.0).is_none());
        assert!(recent.owned(Id { group: 7, ..id }, 42.0).is_none());
        recent.record(Saved {
            extra: 0.0,
            ..saved
        });
        assert!(recent.owned(id, 42.0).is_none());
        assert_eq!(
            column(
                &[
                    row(LEFT, 64.0, 80.0),
                    row(LEFT, 96.0, 126.0),
                    row(LEFT, 64.0, 54.0)
                ],
                240.0,
                true
            ),
            96.0
        );
    }

    #[test]
    fn vertical_stack_is_not_the_wrapping_panel() {
        assert_eq!(joaat_exact("rage__fwuiStackPanel"), 0xfabd_b389);
        assert_eq!(joaat_exact("rage__StackPanelParams"), 0xb276_52ed);
        assert_ne!(STACK, 0x0631_b7f0);
        assert!(CHECK_SLOTS.contains(&(STACK, 0x2e0, 0x007b_d0b0)));
    }

    /// Real guarded reads/writes, backed by our own aligned nodes rather than
    /// an image of the game. No game functions or detours are invoked here.
    #[test]
    fn native_shape_reflow_switch_rebind_and_guard_regressions() {
        const B: usize = 0x1_4000_0000;
        for side in [LEFT, RIGHT] {
            // owner, vertical stack, stack parameters, optional wrapper,
            // two horizontal stacks with their parameters, labels and caps.
            let mut storage = vec![[0u64; 80]; 12];
            let pool = storage.as_mut_ptr();
            let node = |i: usize| pool.wrapping_add(i) as usize;
            let (owner, group, params, panel) = (node(0), node(1), node(2), node(3));
            let (row, par, text, icon) = (node(4), node(5), node(6), node(7));
            let (row2, par2, text2, icon2) = (node(8), node(9), node(10), node(11));
            let left = side == LEFT;
            let (narrow, wide, offset) = if left {
                (64.0f32, 136.0f32, 0x30)
            } else {
                (117.0, 155.0, 0x38)
            };
            let delta = wide - narrow;
            // SAFETY: these addresses refer only to our initialized,
            // exclusively-owned buffers. Every node is 640 bytes long.
            unsafe {
                macro_rules! put {
                    ($at:expr, $v:expr) => {
                        assert!(crate::memcheck::write($at, $v))
                    };
                }
                let children_of = |e: usize, items: &[usize]| {
                    put!(e + 0x16c, items.len() as u32);
                    put!(e + 0x170, e + 0x220);
                    for (i, &p) in items.iter().enumerate() {
                        put!(e + 0x220 + 8 * i, p);
                        put!(p + 0x70, e);
                    }
                };
                put!(group, B + STACK);
                put!(group + 0x70, owner);
                put!(group + 0xe8, params);
                put!(params, B + PARAMS);
                put!(params + 0x1c, VERTICAL);
                put!(params + 0x20, (!left) as u8);
                put!(group + 0x58, AUTO);
                put!(group + 0x60, side);
                put!(group + 0x118, 196.0f32);
                put!(owner + 0x118, 552.0f32);
                if left {
                    put!(panel, B + PANEL);
                    put!(panel + 0x58, AUTO);
                    put!(panel + 0x155, 1u8);
                    children_of(group, &[panel, row2]);
                    children_of(panel, &[row]);
                } else {
                    children_of(group, &[row, row2]);
                }
                for (r, p, t, i, width) in [
                    (row, par, text, icon, narrow),
                    (row2, par2, text2, icon2, wide),
                ] {
                    put!(r, B + STACK);
                    put!(r + 0xe8, p);
                    put!(p, B + PARAMS);
                    put!(p + 0x1c, HORIZONTAL);
                    put!(p + 0x18, if left { 16.0f32 } else { 0.0 });
                    put!(r + 0x60, if left { LEFT } else { 4u32 }); // inherits from right stack
                    put!(t, B + TEXT);
                    put!(t + 0x60, side);
                    put!(t + 0x98, 32.0f32);
                    if !left {
                        put!(t + 0x30, 16.0f32);
                    }
                    put!(i, B + UI_ICON_VTABLE);
                    put!(i + 0x98, width);
                    put!(i + 0x200, 1u32);
                    put!(i + 0x1d0, if width == wide { 136.0f32 } else { 64.0 });
                    for v in [t, i, r] {
                        put!(v + 0x155, 1u8);
                        put!(v + 0x58, AUTO);
                    }
                    let items = if left { [i, t] } else { [t, i] };
                    children_of(r, &items);
                }
                let pass = |keyboard| {
                    let g = Group::collect(group, B).expect("complete native graph");
                    let rows = &g.rows[..g.n];
                    let target = column(rows, g.budget, keyboard);
                    rows.iter().filter(|&&r| set_margin(r, target, B)).count()
                };
                assert_eq!(locate(icon, B + UI_ICON_VTABLE, B), Some(group));
                assert_eq!(locate(text2, B + TEXT, B), Some(group));
                assert_eq!(pass(true), 1);
                assert_eq!(peek::<f32>(text + offset), Some(delta));
                assert_eq!(peek::<f32>(text2 + offset), Some(0.0));
                assert_eq!(peek::<f32>(icon + 0x98), Some(narrow));
                assert_eq!(peek::<u32>(icon + 0x58), Some(AUTO));
                if !left {
                    assert_eq!(peek::<f32>(text + 0x30), Some(16.0));
                }
                // Newly dirty label is shorter than its added margin.
                put!(text + 0x148, 0x100u32);
                assert_eq!(pass(true), 0);
                put!(text + 0x98, 32.0f32 + delta);
                put!(text + 0x148, 0u32);
                assert_eq!(pass(true), 0);
                assert_eq!(pass(false), 1);
                assert_eq!(peek::<f32>(text + offset), Some(0.0));
                put!(text + 0x98, 32.0f32);
                assert_eq!(pass(true), 1);
                put!(text + 0x98, 32.0f32 + delta);
                put!(row2 + 0x155, 0u8);
                assert_eq!(pass(true), 1);
                assert_eq!(peek::<f32>(text + offset), Some(0.0));
                put!(text + 0x98, 32.0f32);
                put!(row2 + 0x155, 1u8);
                // Rebind the first action to a wider key in a custom pack.
                put!(icon + 0x98, 184.0f32);
                put!(icon + 0x1d0, 184.0f32);
                assert_eq!(pass(true), 1);
                assert_eq!(peek::<f32>(text2 + offset), Some(184.0 - wide));
                put!(text2 + 0x98, 32.0f32 + (184.0 - wide));
                put!(group + 0x40, 190.0f32);
                assert_eq!(pass(true), 1);
                assert_eq!(peek::<f32>(text2 + offset), Some(0.0));
                put!(icon2 + 0x58, 0u32);
                assert!(Group::collect(group, B).is_none());
                put!(icon2 + 0x58, AUTO);
                put!(par2 + 0x20, 1u8);
                assert!(Group::collect(group, B).is_none());
                put!(par2 + 0x20, 0u8);
                put!(group, B + 0x0631_b7f0);
                assert!(locate(icon, B + UI_ICON_VTABLE, B).is_none());
                assert!(RECENT.with(|s| s.borrow().entries.is_empty()));
            }
        }
    }
}

/// This existing native draw hook supplies the actual generated class only
/// after the title has emitted a single child into its UIIcon instance.
pub(super) unsafe fn note_asset_draw(k: usize, list: usize, b: usize, style: [u8; 5]) {
    unsafe { shared_live::note_asset_draw(k, list, b, style) };
}
