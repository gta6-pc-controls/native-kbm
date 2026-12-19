//! Controls preview (the picture flanked by two stacks of Grid rows).
//! Equalize the AUTO icon column on either side using the existing
//! keymap layout notification, not an added detour or a per-button move.
//! Text, gap, Grid definitions/dependency params, center artwork and all
//! bindings remain unchanged. No preview code runs on the remapping table.

use super::super::{controls_shown, k3_live};
use super::shared_live::{Commit, TransactionChange, guarded_chain, projected, transact};
use super::*;
use std::time::{Duration, Instant};


const GRID: usize = 0x0631_00a0;
const GRID_PARAMS: usize = 0x0630_f7a0;
const GRID_CHILD: usize = 0x0630_f6d0;
const AUTO_COLUMN: u32 = 0;
const PIXEL_COLUMN: u32 = 1;
const PREVIEW_MODE: &str = "LARP_CONTROLS_PREVIEW_ALIGN";
const N: usize = 12;
const EPS: f32 = 0.10;
const OWNERS_MAX: usize = 160;

static READY_PREVIEW: AtomicBool = AtomicBool::new(false);
static EVENTS: AtomicU32 = AtomicU32::new(0);
static BOUND_EVENTS: AtomicU32 = AtomicU32::new(0);

pub(super) unsafe fn configure(b: usize, ready: bool) {
    if !std::env::var_os(PREVIEW_MODE).is_some_and(|s| s == "1") {
        return;
    }
    // SAFETY: comparing the mapped image, not calling its vtables here.
    let valid = ready
        && unsafe {
            peek::<u32>(b + 0x6974998) == Some(joaat_exact("rage__fwuiGrid"))
                && peek::<u32>(b + 0x6973c50) == Some(joaat_exact("rage__GridParams"))
                && peek::<u32>(b + 0x6973940) == Some(joaat_exact("rage__GridChildParams"))
                && peek::<usize>(b + GRID + 0x2e0) == Some(b + 0x007b_d800)
                && peek::<usize>(b + GRID + 0x138) == Some(b + 0x00b4_5820)
                && peek::<usize>(b + GRID + 0x180) == Some(b + 0x0066_a4d0)
                && peek::<usize>(b + UI_ICON_VTABLE + 0x130) == Some(b + 0x05c9_b9b0)
                && peek::<usize>(b + 0x061a_16d0 + 0x130) == Some(b + 0x005c_6160)
                && peek::<[u8; 14]>(b + 0x0059_1260)
                    == Some([
                        0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x48, 0x89, 0xcf, 0x48, 0x8b,
                        0x49, 0x70,
                    ])
                && peek::<[u8; 10]>(b + 0x0530_eaf0)
                    == Some([0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x60])
        };
    READY_PREVIEW.store(valid, Ordering::Release);
    if valid {
        tracing::info!("PREVIEW_COLS active: shared native Controls preview icon columns only");
    } else {
        tracing::warn!(
            "PREVIEW_COLS not installed: unknown Grid/preview signature; native preview retained"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn icon_column(self) -> u32 {
        if self == Self::Right { 0 } else { 2 }
    }
    fn outer_column(self) -> u32 {
        if self == Self::Right { 5 } else { 1 }
    }
    fn margin_offset(self) -> usize {
        if self == Self::Right { 0x30 } else { 0x38 }
    }
    fn mirror(self) -> usize {
        if self == Self::Right { 0 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    group: usize,
    row: usize,
    icon: usize,
    dep: usize,
    side: Side,
}

impl Key {
    fn margin(self) -> usize {
        self.icon + self.side.margin_offset()
    }
}
#[derive(Clone, Copy)]
struct Row {
    key: Key,
    label: usize,
    minimum: f32,
    maximum: f32,
}
#[derive(Clone, Copy)]
struct Lease {
    key: Key,
    original: f32,
    written: f32,
}
#[derive(Clone, Copy)]
struct Change {
    key: Key,
    original: f32,
    before: f32,
    after: f32,
}
impl TransactionChange for Change {
    fn before(self) -> f32 {
        self.before
    }
    fn after(self) -> f32 {
        self.after
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Arranging,
    Aligned,
    Restored,
}
#[derive(Default)]
struct Local {
    leases: Vec<Lease>,
    traces: Vec<(usize, State)>,
    dirty: Vec<(usize, Instant)>,
    poisoned: bool,
}

thread_local! {static LOCAL:RefCell<Local>=RefCell::new(Local::default());}

fn clean(e: usize) -> bool {
    // SAFETY: called only for the current verified path in this layout
    // callback; the native +0x148 dirty bits differ from event +0x14c.
    unsafe { peek::<u32>(e + 0x148).is_some_and(|v| v & 0xf00 == 0) }
}

unsafe fn named(e: usize, name: &str) -> bool {
    let exact = joaat_exact(name);
    let lower = joaat_exact(&name.to_ascii_lowercase());
    unsafe { peek::<u32>(e + 0x134).is_some_and(|v| v == exact || v == lower) }
}

unsafe fn dependency(child: usize, b: usize) -> Option<(usize, u32, u32)> {
    unsafe {
        let p = peek::<usize>(child + 0xf8)?;
        if p == 0 || peek::<usize>(p)? != b + GRID_CHILD || peek::<[u32; 2]>(p + 0x20)? != [1, 1] {
            return None;
        }
        // 0x7be070 passes +0x1c as column index, +0x18 row.
        Some((p, peek(p + 0x18)?, peek(p + 0x1c)?))
    }
}

#[derive(Clone, Copy)]
struct Host {
    group: usize,
    root: usize,
    side: Side,
}

unsafe fn discover(e: usize, vt: usize, b: usize) -> Option<Host> {
    // SAFETY: use only the current callback's immediate, verified graph.
    unsafe {
        let group = if vt == b + STACK {
            e
        } else if matches!(vt.wrapping_sub(b), TEXT | UI_ICON_VTABLE) {
            let r = parent(e)?;
            if peek::<usize>(r)? != b + GRID {
                return None;
            }
            parent(r)?
        } else {
            return None;
        };
        if stack(group, b)?.0 != VERTICAL {
            return None;
        }
        let (_, row, col) = dependency(group, b)?;
        if row != 1 {
            return None;
        }
        let side = match col {
            1 => Side::Left,
            5 => Side::Right,
            _ => return None,
        };
        let root = parent(group)?;
        if peek::<usize>(root)? != b + GRID || !named(root, "GRD_Controls_Panel") {
            return None;
        }
        let owner = peek::<usize>(root + 0xe8)?;
        if owner == 0 || peek::<usize>(owner)? != b + GRID_PARAMS || peek::<u16>(owner + 0x20)? != 7
        {
            return None;
        }
        // The sibling at col 3 is the actual centered diagram. This
        // disambiguates the preview family from other grids even if named
        // similarly by a custom menu. Never walk outside this direct list.
        let (at, n) = children(root)?;
        let mut diagram = false;
        for i in 0..n {
            let child = peek::<usize>(at + i * 8)?;
            if parent(child)? != root {
                return None;
            }
            if peek::<usize>(child) == Some(b + STACK)
                && dependency(child, b).is_some_and(|(_, r, c)| r == 1 && c == 3)
                && named(child, "SP_Gamepad")
            {
                diagram = true;
            }
        }
        if !diagram {
            return None;
        }
        Some(Host { group, root, side })
    }
}

#[derive(Clone, Copy)]
struct Def {
    size: f32,
    min: f32,
    max: f32,
    mode: u32,
}
unsafe fn def(params: usize, index: u32) -> Option<Def> {
    unsafe {
        let at = peek::<usize>(params + 0x18)?.checked_add(index as usize * 16)?;
        Some(Def {
            size: peek(at)?,
            min: peek(at + 4)?,
            max: peek(at + 8)?,
            mode: peek(at + 12)?,
        })
    }
}

unsafe fn pair(host: Host, row: usize, b: usize) -> Option<Row> {
    unsafe {
        if peek::<usize>(row)? != b + GRID || parent(row)? != host.group {
            return None;
        }
        let (at, 2) = children(row)? else { return None };
        let [a, c] = peek::<[usize; 2]>(at)?;
        let (icon, label) = if peek::<usize>(a)? == b + UI_ICON_VTABLE {
            (a, c)
        } else {
            (c, a)
        };
        if peek::<usize>(icon)? != b + UI_ICON_VTABLE
            || peek::<usize>(label)? != b + TEXT
            || parent(icon)? != row
            || parent(label)? != row
        {
            return None;
        }
        let (dep, ir, ic) = dependency(icon, b)?;
        let (_, tr, tc) = dependency(label, b)?;
        if ir != 0 || tr != 0 || ic != host.side.icon_column() || tc != 2 - ic {
            return None;
        }
        let params = peek::<usize>(row + 0xe8)?;
        if params == 0
            || peek::<usize>(params)? != b + GRID_PARAMS
            || peek::<u16>(params + 0x20)? != 3
        {
            return None;
        }
        let key = def(params, ic)?;
        let gap = def(params, 1)?;
        // Keep the authored native separator. No borrowed Grid definition
        // is written to, even if the parser shared it among multiple rows.
        if key.mode != AUTO_COLUMN
            || !key.min.is_finite()
            || !key.max.is_finite()
            || gap.mode != PIXEL_COLUMN
            || gap.size != 16.0
        {
            return None;
        }
        Some(Row {
            key: Key {
                group: host.group,
                row,
                icon,
                dep,
                side: host.side,
            },
            label,
            minimum: key.min.max(0.0),
            maximum: key.max,
        })
    }
}

fn trace(state: &mut Local, host: Host, event: State, n: usize, axis: f32, room: f32) {
    if let Some(last) = state.traces.iter_mut().find(|s| s.0 == host.group) {
        if last.1 == event {
            return;
        }
        last.1 = event;
    } else {
        if state.traces.len() == 32 {
            state.traces.remove(0);
        }
        state.traces.push((host.group, event));
    }
    if EVENTS.fetch_add(1, Ordering::Relaxed) < 24 {
        tracing::info!(side=?host.side,?event,rows=n,key_column=axis,label_room=room,
            frame=larp_gpu::frame::current(),"PREVIEW_COLS group");
    }
}

unsafe fn member(k: Key, b: usize) -> bool {
    unsafe {
        // Callers gather the key in this pass; cached leases compare IDs
        // but never supply the address to read or write.
        peek::<usize>(k.icon) == Some(b + UI_ICON_VTABLE)
            && peek::<usize>(k.row) == Some(b + GRID)
            && parent(k.icon) == Some(k.row)
            && parent(k.row) == Some(k.group)
            && dependency(k.icon, b) == Some((k.dep, 0, k.side.icon_column()))
            && children(k.row)
                .is_some_and(|(at, n)| (0..n).any(|i| peek::<usize>(at + i * 8) == Some(k.icon)))
    }
}

unsafe fn commit(changes: &[Change], b: usize, state: &mut Local) -> bool {
    if changes.is_empty() {
        return true;
    }
    let added = changes
        .iter()
        .filter(|c| {
            c.after.to_bits() != c.original.to_bits()
                && !state.leases.iter().any(|l| l.key == c.key)
        })
        .count();
    if added > 0 && state.leases.len() + added > OWNERS_MAX {
        return false;
    }
    let result = unsafe {
        transact(
            changes,
            |c| {
                member(c.key, b)
                    && peek::<f32>(c.key.margin())
                        .is_some_and(|v| v.to_bits() == c.before.to_bits())
                    && crate::memcheck::writable(c.key.margin(), 4)
            },
            |c, value| crate::memcheck::write(c.key.margin(), value),
        )
    };
    if result == Commit::Rejected {
        return false;
    }
    if result == Commit::RollbackIncomplete {
        state.poisoned = true;
        tracing::warn!("PREVIEW_COLS live rollback incomplete; no more preview adjustments");
    }
    unsafe {
        for c in changes {
            if !member(c.key, b) || peek::<f32>(c.key.margin()) != Some(c.after) {
                continue;
            }
            state.leases.retain(|l| l.key != c.key);
            if c.after.to_bits() != c.original.to_bits() {
                state.leases.push(Lease {
                    key: c.key,
                    original: c.original,
                    written: c.after,
                });
            }
            let measure = std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_MEASURE);
            let arrange = std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_ARRANGE);
            let notify = std::mem::transmute::<usize, InvalidateParentFn>(b + INVALIDATE_PARENT);
            measure(c.key.icon);
            arrange(c.key.icon);
            // Required even on shrink/rollback. Grid's measure invalidator
            // sets +0x1e0 and reseeds AUTO column widths from their min.
            measure(c.key.row);
            arrange(c.key.row);
            notify(c.key.group, c.key.row);
        }
    }
    result == Commit::All
}

unsafe fn restore(host: Host, b: usize, state: &mut Local) {
    let mut changes = Vec::new();
    if state.leases.is_empty() {
        return;
    }
    unsafe {
        let Some((at, n)) = children(host.group) else {
            return;
        };
        for i in 0..n {
            let Some(row) = peek::<usize>(at + i * 8).filter(|&r| r != 0) else {
                continue;
            };
            if peek::<usize>(row) != Some(b + GRID) || parent(row) != Some(host.group) {
                continue;
            }
            let Some((items, count)) = children(row) else {
                continue;
            };
            for j in 0..count {
                let Some(icon) = peek::<usize>(items + j * 8).filter(|&r| r != 0) else {
                    continue;
                };
                let Some((dep, ir, ic)) = dependency(icon, b) else {
                    continue;
                };
                if ir != 0 || ic != host.side.icon_column() {
                    continue;
                }
                let key = Key {
                    group: host.group,
                    row,
                    icon,
                    dep,
                    side: host.side,
                };
                if !member(key, b) {
                    continue;
                }
                let Some(l) = state.leases.iter().copied().find(|l| l.key == key) else {
                    continue;
                };
                let Some(before) = peek::<f32>(key.margin()) else {
                    continue;
                };
                if l.written.to_bits() == before.to_bits() {
                    changes.push(Change {
                        key,
                        original: l.original,
                        before,
                        after: l.original,
                    });
                } else {
                    state.leases.retain(|l| l.key != key);
                }
            }
        }
        if !changes.is_empty() && commit(&changes, b, state) {
            trace(state, host, State::Restored, changes.len(), 0.0, 0.0);
        }
    }
}

/// Any layout callback for the still live icon can restore our own exact
/// margin after Controls closes or a row was detached from its old side.
/// Do not walk a recorded pointer to find it.
unsafe fn restore_current(e: usize, vt: usize, b: usize) {
    if vt != b + UI_ICON_VTABLE {
        return;
    }
    LOCAL.with(|local| {
        let Ok(mut state) = local.try_borrow_mut() else {
            return;
        };
        let Some(lease) = state.leases.iter().copied().find(|l| l.key.icon == e) else {
            return;
        };
        unsafe {
            let Some((dep, ir, ic)) = dependency(e, b) else {
                return;
            };
            if dep != lease.key.dep || ir != 0 || ic != lease.key.side.icon_column() {
                return;
            }
            let Some(row) = parent(e) else {
                return;
            };
            let Some(group) = parent(row) else {
                return;
            };
            let key = Key {
                icon: e,
                row,
                group,
                ..lease.key
            };
            if !member(key, b) {
                return;
            }
            let Some(before) = peek::<f32>(key.margin()) else {
                return;
            };
            if before.to_bits() != lease.written.to_bits() {
                state.leases.retain(|l| l.key != lease.key);
                return;
            }
            if commit(
                &[Change {
                    key,
                    original: lease.original,
                    before,
                    after: lease.original,
                }],
                b,
                &mut state,
            ) {
                state.leases.retain(|l| l.key != lease.key);
            }
        }
    });
}

/// Only align inside the existing, live side box, the controller grid and
/// its verified viewport Safezone. This does not scale or move either
/// container; it rejects cases where native layout is already off-clip.
unsafe fn clip_ready(host: Host, b: usize) -> Option<bool> {
    unsafe { clip_checked(host, b, false) }
}

/// The pending-Y verifier may inspect the existing finite clip while a
/// native arrangement is dirty. A dirty pass never authorizes new writes.
unsafe fn clip_checked(host: Host, b: usize, inspect_dirty: bool) -> Option<bool> {
    unsafe {
        let (safe, viewport, _, all_clean) = guarded_chain(host.group, b)?;
        if !all_clean && !inspect_dirty {
            return Some(false);
        }
        let s = projected(safe, b)?;
        let v = projected(viewport, b)?;
        if peek::<[u32; 2]>(safe + 0x60)? != [3, 3]
            || [
                s.left - v.left,
                s.top - v.top,
                s.right - v.right,
                s.bottom - v.bottom,
            ]
            .into_iter()
            .any(|d| d.abs() > 0.10)
        {
            return None;
        }
        let ratios = peek::<[f32; 2]>(safe + 0x1f0)?;
        if !ratios.into_iter().all(|d| (0.7..=1.0).contains(&d)) {
            return None;
        }
        let mx = (s.right - s.left) * (1.0 - f64::from(ratios[0])) * 0.5;
        let my = (s.bottom - s.top) * (1.0 - f64::from(ratios[1])) * 0.5;
        let p = projected(host.root, b)?;
        let g = projected(host.group, b)?;
        let eps = 0.1;
        (g.left >= p.left.max(s.left + mx) - eps
            && g.right <= p.right.min(s.right - mx) + eps
            && g.top >= p.top.max(s.top + my) - eps
            && g.bottom <= p.bottom.min(s.bottom - my) + eps)
            .then_some(all_clean)
    }
}

/// Pure arithmetic. Row width remains fixed; no borrowing the picture's
/// column and no individually squeezing a label to force a fit.
fn budget(samples: &[(f32, f32, f32)]) -> Option<(f32, f32)> {
    if !(2..=N).contains(&samples.len())
        || samples
            .iter()
            .any(|&(key, label, row)| !sane(key) || !sane(label) || !sane(row) || row <= 0.0)
    {
        return None;
    }
    let target = samples.iter().map(|s| s.0).fold(0.0, f32::max);
    let least = samples
        .iter()
        .map(|s| s.2 - target - 16.0)
        .fold(f32::INFINITY, f32::min);
    // Within float roundoff only; otherwise keep native marquee/placement.
    if target <= 0.0
        || samples
            .iter()
            .any(|&(_, label, row)| row + 0.0005 < target + 16.0 + label)
    {
        return None;
    }
    Some((target, least))
}

#[derive(Clone, Copy)]
struct Metric {
    key: Key,
    label: usize,
    base: f32,
    minimum: f32,
    maximum: f32,
    natural_label: Option<f32>,
    offer_label: f32,
    offer_key: f32,
    w: f32,
    original: f32,
    before: f32,
    desired: f32,
}

unsafe fn metric(row: Row, b: usize, state: &mut Local) -> Option<Metric> {
    unsafe {
        let k = row.key;
        if !member(k, b)
            || !visible(k.icon)?
            || !visible(row.label)?
            || !clean(k.icon)
            || !clean(k.row)
            || !clean(row.label)
            || peek::<u32>(k.icon + 0x58)? != AUTO
            || peek::<u32>(k.icon + 0x60)? == 3
            || peek::<[f32; 2]>(k.icon + 0x108)? != [1., 1.]
            || peek::<[f32; 2]>(k.row + 0x108)? != [1., 1.]
            || peek::<u32>(k.row + 0x60)? != 3
        {
            return None;
        }
        let left = peek::<f32>(k.icon + 0x30)?;
        let right = peek::<f32>(k.icon + 0x38)?;
        if !sane(left) || !sane(right) {
            return None;
        }
        let before = [left, right][k.side.mirror()];
        // A new incarnation whose margin happens to match a previous
        // shifted one is not a clean baseline. Don't double-apply.
        if state
            .leases
            .iter()
            .any(|l| l.key.icon == k.icon && l.key != k && l.written.to_bits() == before.to_bits())
        {
            return None;
        }
        let original = state
            .leases
            .iter()
            .find(|l| l.key == k && l.written.to_bits() == before.to_bits())
            .map_or(before, |l| l.original);
        // MeasureOverride 0x5c9b9b0 returns exactly this cache sum. This
        // is before the generic +0x30/+0x38 layout margins; held outlines
        // and native width overrides already contributed to the cache.
        let content = peek::<f32>(k.icon + 0x24c)? + peek::<f32>(k.icon + 0x254)?;
        let desired = peek::<f32>(k.icon + 0x98)?;
        if !sane(content) || !sane(desired) || (content + left + right - desired).abs() > EPS {
            return None;
        }
        let base = content + left + right - before + original;
        let label_w = peek::<f32>(row.label + 0x98)?;
        if !sane(label_w) || label_w <= 0.0 {
            return None;
        }
        let mode = peek::<u32>(row.label + 0x58)?;
        let align = peek::<u32>(row.label + 0x60)?;
        // 0x7bed20 returns natural width only for width AUTO and
        // non-STRETCH. Never treat a stretched JLabel's allotted width
        // as a demand for more text space.
        let natural_label = (mode == AUTO && align != 3).then_some(label_w);
        if mode != AUTO {
            return None;
        }
        let offer_key = peek::<f32>(k.icon + 0xa0)?;
        let offer_label = peek::<f32>(row.label + 0xa0)?;
        let w = peek::<f32>(k.row + 0xb0)?;
        Some(Metric {
            key: k,
            label: row.label,
            base,
            minimum: row.minimum,
            maximum: row.maximum,
            natural_label,
            offer_label,
            offer_key,
            w,
            original,
            before,
            desired,
        })
    }
}

/// Icon width and label X/W are obtained from this same native pass.
/// No projected screen-space cache is used to drive the geometry.
unsafe fn settled(m: Metric, target: f32) -> bool {
    unsafe {
        let Some(off) = peek::<f32>(m.key.icon + 0xa0) else {
            return false;
        };
        if (m.desired - target).abs() > EPS || (off - target).abs() > EPS {
            return false;
        }
        let Some(ix) = peek::<f32>(m.key.icon + 0xa8) else {
            return false;
        };
        let Some(tx) = peek::<f32>(m.label + 0xa8) else {
            return false;
        };
        let Some(tw) = peek::<f32>(m.label + 0xa0) else {
            return false;
        };
        if m.key.side == Side::Right {
            (tx - ix - target - 16.0).abs() <= EPS
        } else {
            (ix - tx - tw - 16.0).abs() <= EPS
        }
    }
}


/// Return true only for objects in the preview family. The normal V5
/// prompt adapter remains exactly as it was anywhere else.
pub(super) unsafe fn visit(e: usize, vt: usize, b: usize) -> bool {
    if !READY_PREVIEW.load(Ordering::Acquire) {
        return false;
    }
    let Some(host) = (unsafe { discover(e, vt, b) }) else {
        unsafe { restore_current(e, vt, b); };
        return false;
    };
    LOCAL.with(|local|{
        let Ok(mut state)=local.try_borrow_mut()else{return;};
        unsafe{
            if state.poisoned||!k3_live()||!controls_shown()||!key_icons_on()||visible(host.root)!=Some(true)||visible(host.group)!=Some(true){
                restore(host,b,&mut state);return;
            }
            let Some((at,n))=children(host.group)else{restore(host,b,&mut state);return;};
            let Some(all)=(0..n).map(|i|peek::<usize>(at+i*8).and_then(|r|pair(host,r,b))).collect::<Option<Vec<_>>>()
                else{restore(host,b,&mut state);return;};
            let clip=clip_ready(host,b);
            if clip.is_none(){
                if BOUND_EVENTS.fetch_add(1,Ordering::Relaxed)<4{
                    tracing::info!(side=?host.side,"PREVIEW_COLS native preview retained (unproved side/viewport clip)");
                }
                restore(host,b,&mut state);return;
            }
            if clip==Some(false)||!clean(host.root)||!clean(host.group)
                ||all.iter().any(|r|visible(r.key.row)==Some(true)&&(!clean(r.key.row)||!clean(r.key.icon)||!clean(r.label))){
                // Native invalidation can issue more than one callback mid
                // pass. Wait briefly for it; never re-use a planned snapshot.
                if state.leases.iter().any(|l|l.key.group==host.group){
                    let now=Instant::now();
                    match state.dirty.iter().find(|(g,_)|*g==host.group){
                        Some((_,t)) if now.duration_since(*t)>Duration::from_millis(300)=>{
                            state.dirty.retain(|p|p.0!=host.group);restore(host,b,&mut state);
                        }
                        None if state.dirty.len()<24=>state.dirty.push((host.group,now)),
                        _=>{},
                    }
                }
                return;
            }
            state.dirty.retain(|p|p.0!=host.group);
            // Recycled heap addresses can shed a lease only after finding
            // the new current widget and confirming the old written field
            // is no longer present. Never inspect cached addresses alone.
            for r in &all{
                if let Some(v)=peek::<f32>(r.key.margin()){
                    state.leases.retain(|l|l.key.icon!=r.key.icon||l.key.side!=r.key.side
                        ||l.written.to_bits()==v.to_bits());
                }
            }
            let m=all.iter().copied().filter(|r|visible(r.key.row)==Some(true))
                .map(|r|metric(r,b,&mut state)).collect::<Option<Vec<_>>>();
            let Some(m)=m else{restore(host,b,&mut state);return;};
            let Some(side_width)=peek::<f32>(host.group+0xb0)else{restore(host,b,&mut state);return;};
            if m.iter().any(|v|(v.w-side_width).abs()>EPS){restore(host,b,&mut state);return;}
            // For marquee-backed STRETCH labels in these stock rows,
            // never cut into the *smallest* current native label slot.
            // Prove that slot from the actual Grid allocation (otherwise
            // retain native). The photo/diagram never lends space.
            let stretched=m.iter().any(|r|r.natural_label.is_none());
            if stretched&&m.iter().any(|r|!sane(r.offer_label)||r.offer_label<=0.0||!sane(r.offer_key)
                ||(r.offer_label+r.offer_key+16.0-r.w).abs()>EPS
                ||(r.offer_key-r.desired.max(r.minimum)).abs()>EPS){
                if BOUND_EVENTS.fetch_add(1,Ordering::Relaxed)<4{
                    tracing::info!(side=?host.side,"PREVIEW_COLS native preview retained (unproved marquee slot)");
                }
                restore(host,b,&mut state);return;
            }
            let least_offer=m.iter().map(|r|r.offer_label).fold(f32::INFINITY,f32::min);
            let samples=m.iter().map(|m|(m.base.max(m.minimum),m.natural_label.unwrap_or(least_offer),m.w)).collect::<Vec<_>>();
            let Some((target,room))=budget(&samples)else{
                if m.len()>=2&&BOUND_EVENTS.fetch_add(1,Ordering::Relaxed)<4{
                    tracing::info!(side=?host.side,width=side_width,rows=m.len(),"PREVIEW_COLS retained native fit (group budget)");
                }
                restore(host,b,&mut state);
                return;
            };
            if m.iter().any(|e|e.maximum>=0.0 && target>e.maximum+0.0005) {
                restore(host,b,&mut state);return;
            }
            let mut changes=Vec::new();
            for r in all{
                let key=r.key;
                let Some(before)=peek::<f32>(key.margin())else{restore(host,b,&mut state);return;};
                let plan=m.iter().find(|m|m.key==key);
                let original=plan.map_or_else(||state.leases.iter().find(|l|l.key==key&&l.written.to_bits()==before.to_bits()).map_or(before,|l|l.original),|m|m.original);
                let after=plan.map_or(original,|m|original+(target-m.base).max(0.));
                if !sane(after)||plan.is_some_and(|m|m.before.to_bits()!=before.to_bits()){
                    restore(host,b,&mut state);return;
                }
                if before.to_bits()!=after.to_bits()&&(after-before).abs()>0.0005 {
                    changes.push(Change{key,original,before,after});
                }
            }
            if changes.is_empty(){
                if m.iter().all(|&w|settled(w,target)){trace(&mut state,host,State::Aligned,m.len(),target,room);}
            }else if commit(&changes,b,&mut state){
                trace(&mut state,host,State::Arranging,m.len(),target,room);
            }else{restore(host,b,&mut state);}
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_widths_share_one_column_per_side_not_one_width_for_both() {
        let left = budget(&[(64., 130., 510.), (94., 190., 510.), (90., 120., 510.)]).unwrap();
        let right = budget(&[(64., 140., 510.), (132., 175., 510.)]).unwrap();
        assert_eq!(left, (94., 400.));
        assert_eq!(right, (132., 362.));
        // 16 is unchanged and the stock text starts right after it.
        assert_eq!(right.0 - 64., 68.);
        assert_eq!(left.0 - 64., 30.);
        assert_ne!(Side::Left.margin_offset(), Side::Right.margin_offset());
    }
    #[test]
    fn fit_fails_as_a_group_in_a_tight_side_or_with_a_bad_measure() {
        assert_eq!(budget(&[(65., 200., 300.), (132., 105., 300.)]), None);
        assert!(budget(&[(65., 152., 300.), (132., 105., 300.)]).is_some());
        assert!(budget(&[(65., 152.01, 300.), (132., 105., 300.)]).is_none());
        assert!(budget(&[(65., 120., 300.), (132., 105., f32::NAN)]).is_none());
        assert!(budget(&[(132., 105., 300.)]).is_none());
    }
    #[test]
    fn larger_measured_art_is_not_clamped_down_to_the_current_space_icon() {
        assert_eq!(
            budget(&[(225., 100., 440.), (132., 175., 440.)]),
            Some((225., 199.))
        );
        assert_eq!(budget(&[(225., 100., 385.), (132., 175., 385.)]), None);
    }
}
