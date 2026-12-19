//! Reserve a native column by adding the unused portion of its advance
//! to the **outside margin on the whole prompt row**. No UIText, UIIcon,
//! child list, wrap mode, or pixel coordinate is modified. The native
//! StackPanel measures the wider row, then moves the row and both children.
//
//! This runs only from the existing guarded V4 layout callback. Shapes
//! that cannot be validated retain stock placement. Live ownership is
//! never recovered by walking cached pointers.

use super::super::shared_auto::{
    self as geometry, Anchor, Decision, Input, Mode, Occupied, Order, Presence, Rect,
};
use super::*;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

mod native_remeasure;
mod callback_admission;
mod native_visible_asset;
mod visible_asset;
mod paint_write;

static PAINT_ROOT_IDS: std::sync::LazyLock<std::collections::hash_map::RandomState> =
    std::sync::LazyLock::new(std::collections::hash_map::RandomState::new);
static RETIRE_LOGS: AtomicU32 = AtomicU32::new(0);

pub(super) unsafe fn note_asset_draw(k: usize, list: usize, b: usize, style: [u8; 5]) {
    if native_visible_asset::enabled() {
        unsafe { native_visible_asset::note_draw(k, list, b, style) };
    }
}

const SAFE: usize = 0x061a_16d0;
const GET_RECT: usize = 0x0059_1260;
const SIZE_RAW: u32 = 0;
const DIRTY: u32 = 0x0f00;
const LIMIT_CHAIN: usize = 16;
const FLAGS: &str = "LARP_PROMPT_SHARED_AUTO";
const CHECK: &[(usize, &[u8])] = &[
    (0x058c_9670, &[0x48, 0x8b, 0x8e, 0x60, 0x01, 0x00, 0x00]),
    (
        GET_RECT,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x48, 0x89, 0xcf, 0x48, 0x8b, 0x49, 0x70,
        ],
    ),
    (
        0x0053_0eaf0,
        &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x60],
    ),
    (
        INVALIDATE_MEASURE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x48, 0x8b, 0x49, 0x70,
        ],
    ),
    (
        INVALIDATE_ARRANGE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x48, 0x8b, 0x49, 0x70,
        ],
    ),
    (
        INVALIDATE_PARENT,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xd6, 0x48, 0x8b, 0x01,
        ],
    ),
];
mod denial_session;
mod width_audit;
mod owner_expand;
static WIDTH_LOGS: AtomicU32 = AtomicU32::new(0);
static SELECTED: AtomicBool = AtomicBool::new(false);
static CHECKED: AtomicBool = AtomicBool::new(false);
static PENDING_LOGS: AtomicU32 = AtomicU32::new(0);
static EPOCH: AtomicU64 = AtomicU64::new(1);

pub(super) fn enabled() -> bool {
    SELECTED.load(Ordering::Relaxed)
}

pub(super) unsafe fn configure(b: usize, ready: bool) {
    let want = std::env::var_os(FLAGS).is_some_and(|s| s == "1");
    SELECTED.store(want, Ordering::Relaxed);
    if !want {
        return;
    }
    // SAFETY: only this already mapped title image. Check entry signatures
    // before using any of the native helper ABIs.
    let checks = ready
        && unsafe {
            CHECK.iter().all(|(rva, sig)| {
                let mut v = [0; 16];
                crate::memcheck::read_bytes(b + rva, &mut v[..sig.len()]) && v[..sig.len()] == **sig
            }) && peek::<usize>(b + SAFE + 0x130) == Some(b + 0x005c_6160)
                && peek::<usize>(b + STACK + 0xf0) == Some(b + 0x00b4_5720)
                && peek::<usize>(b + PANEL + 0xf0) == Some(b + 0x00b4_5720)
        };
    CHECKED.store(checks, Ordering::Release);
    if checks {
        let asset_requested = std::env::var_os("LARP_PROMPT_ASSET_EDGE_AUTO").is_some_and(|v|v=="1");
        if asset_requested {
            let supported = native_visible_asset::configure(b);
            tracing::info!(supported,"SHARED_AUTO X generated-asset edge adapter");
        }
    }
    if checks {
        tracing::info!(
            "SHARED_AUTO X active: order-derived axis, native anchor and remeasure; bounded fallback"
        );
    } else {
        tracing::warn!(
            "SHARED_AUTO unavailable: native signature mismatch; stock prompt placement retained"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    params: usize,
    name: u32,
}

#[derive(Clone, Copy, Debug)]
struct Lease {
    id: Id,
    stamp: Stamp,
    original: f32,
    written: f32,
}
#[derive(Debug, PartialEq, Eq)]
struct Binding {
    id: Id,
    owner: usize,
    stamp: Stamp,
    // Exact bounded bytes, never logged. Pointer equality alone fails
    // when the native publisher reuses string storage in place.
    icon: Vec<u8>,
    text: Option<Vec<u8>>,
    text_source: Option<Vec<u8>>,
    text_resource: (u32, u8),
    icon_style: [u32; 3],
    // Native advance exists before the optional per-draw size table.
    measured: [u32; 4],
}

#[derive(Debug, PartialEq, Eq)]
struct Revision {
    owner: usize,
    members: Vec<Binding>,
}
impl Revision {
    fn expansion_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h=std::collections::hash_map::DefaultHasher::new();
        self.owner.hash(&mut h);
        for m in &self.members {
            (m.id.row,m.id.icon,m.id.label,m.id.side,m.owner,m.stamp.params,m.stamp.name).hash(&mut h);
            (&m.icon,&m.text,&m.text_source,m.text_resource,m.icon_style).hash(&mut h);
        }
        h.finish()
    }
}
#[derive(Default)]
struct Ledger {
    leases: Vec<Lease>,
    revisions: Vec<(usize, Revision)>,
    reserve: Vec<(usize, f64)>,
    last: Vec<(usize, Reason)>,
    log_windows: Vec<(usize,Instant,u8)>,
    widths_logged: Vec<(usize, width_audit::Key)>,
    edge_status: Vec<(usize, u64, native_visible_asset::Stage, Option<paint_write::Outcome>)>,
    expansion: Vec<(usize, owner_expand::Request)>,
    pending: Vec<(usize, Instant)>,
    remeasure: native_remeasure::Windows,
    // At most one debt per outstanding group; 96 row leases and 32 paint batches maximum.
    // Store identity and timestamp only. No cached object becomes a write target.
    restore_debt: Vec<(usize, Instant)>,
    paint_pending: Vec<(usize, Instant)>,
    poisoned: Vec<usize>,
    paint: paint_write::State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    ResetRemeasure,
    BindingChanged,
    Arranging,
    LayoutBoxesAligned,
    NoColumn,
    Controller,
    PendingMeasure,
    PendingExpired,
    UntrustedBounds,
    StockFit,
    OverflowUnresolved,
    CommitRejected,
    ExpandGuarded,
    ExpandRequested,
    ExpandRefused,
    ExpandSettled,
}
impl Ledger {
    fn has_claims(&self, group: usize) -> bool {
        self.leases.iter().any(|l| l.id.group == group) || paint_write::has_leases(group, &self.paint)
    }

    fn needs_restore(&self, group: usize) -> bool {
        self.restore_debt.iter().any(|&(id, _)| id == group) && self.has_claims(group)
    }

    fn restore_due(&self, group: usize, now: Instant) -> bool {
        self.restore_debt.iter().any(|&(id, first)| id == group
            && now.saturating_duration_since(first) < Duration::from_millis(350))
            && self.has_claims(group)
    }

    fn any_restore_due(&self, now: Instant) -> bool {
        self.restore_debt.iter().any(|&(id, first)|
            now.saturating_duration_since(first) < Duration::from_millis(350) && self.has_claims(id))
    }

    // Full scope: even a successful no-op transaction is not a completed undo if
    // a live row or paint lease still belongs to this group. Partial scope:
    // residuals cover only the specific row/paint entries requested for undo.
    fn finish_restore(&mut self, group: usize, transaction_ok: bool, residual: bool, now: Instant) -> bool {
        let ok = transaction_ok && !residual;
        let axes = &self.leases;
        let paint = &self.paint;
        // Retirement of reparented claims can occur while another group is current.
        self.restore_debt.retain(|(id, _)| axes.iter().any(|l| l.id.group == *id)
            || paint_write::has_leases(*id, paint));
        if !ok {
            if self.has_claims(group) && !self.restore_debt.iter().any(|&(id, _)| id == group) {
                self.restore_debt.push((group, now));
                REMEASURE_WAITING.store(true, Ordering::Relaxed);
            }
            self.log(group, Reason::CommitRejected, 0., 0., 0., 0);
        }
        ok
    }

    fn log(
        &mut self,
        group: usize,
        cause: Reason,
        before_width: f64,
        width: f64,
        available: f64,
        n: usize,
    ) {
        if let Some(last) = self.last.iter_mut().find(|s| s.0 == group) {
            if last.1 == cause {
                return;
            }
            last.1 = cause;
        } else {
            if self.last.len() == 64 {
                self.last.remove(0);
            }
            self.last.push((group, cause));
        }
        let group_key = owner_expand::trace_group(group);
        let expand = self.expansion.iter().rev().find(|(id,_)|*id==group);
        let request = expand.map(|(_,r)| owner_expand::trace_request(group, r.revision_key));
        let major = matches!(cause, Reason::ExpandRequested | Reason::ExpandSettled | Reason::ExpandRefused | Reason::ExpandGuarded | Reason::CommitRejected)
            || (cause == Reason::LayoutBoxesAligned && expand.is_some());
        let now = Instant::now();
        let within = if major { true } else if let Some(w) = self.log_windows.iter_mut().find(|w|w.0==group) {
            if now.saturating_duration_since(w.1) >= Duration::from_secs(2) { w.1=now; w.2=0; }
            let allow=w.2<8;
            w.2=w.2.saturating_add(1);
            allow
        } else {
            if self.log_windows.len()>=128 {self.log_windows.remove(0);}
            self.log_windows.push((group,now,1));
            true
        };
        if within {
            tracing::info!(
                ?cause, group=group_key, ?request,
                before_width,
                width,
                available,
                n,
                frame = larp_gpu::frame::current(),
                "SHARED_AUTO group"
            );
        }
    }
}
// UI callbacks for a persistent group can run on different workers.
// Take the lock without waiting: invalidation can call back into layout.
static OWNED: std::sync::LazyLock<Mutex<Ledger>> =
    std::sync::LazyLock::new(|| Mutex::new(Ledger::default()));

#[cfg(test)]
fn requires_reset<T: Eq>(leased: bool, previous: Option<&T>, current: Option<&T>) -> bool {
    leased && (current.is_none() || previous != current)
}

fn same_axis_family(a: &Revision, b: &Revision) -> bool {
    a.owner == b.owner && a.members.len() == b.members.len()
        && a.members.iter().zip(&b.members).all(|(x, y)| {
            x.id == y.id && x.owner == y.owner && x.stamp == y.stamp
                && x.icon == y.icon && x.icon_style == y.icon_style
        })
}

// Only the size table published by a single-icon draw may catch up.
// Never grant a paint lease from this predicate. Full current bindings,
// margin bits, the original deadline and the measured strip still apply.
fn draw_publication(old: &Revision, new: &Revision) -> bool {
    old.owner == new.owner && old.members.len() == new.members.len()
        && new.members.len() >= 2 && !same_axis_family(old, new)
        && old.members.iter().zip(&new.members).all(|(a,b)| {
            let [style, count, width] = b.icon_style;
            let advance = f32::from_bits(width);
            a.id == b.id && a.owner == b.owner && a.stamp == b.stamp
                && a.icon == b.icon && a.text == b.text && a.text_source == b.text_source
                && a.text_resource == b.text_resource && a.measured == b.measured
                && a.icon_style[0] == style
                && (a.icon_style == b.icon_style
                    || (a.icon_style[1] <= 1 && count == 1 && (1. ..=1024.).contains(&advance)))
        })
}

// A label-only update still gets fresh native measurement and full
// commit-time identity checks, but doesn't drop/re-add owned padding.
fn axis_reset(leased: bool, previous: Option<&Revision>, current: Option<&Revision>) -> bool {
    leased && !previous.zip(current).is_some_and(|(a, b)| same_axis_family(a, b))
}

#[derive(Clone, Copy)]
struct CurrentLeaseProof {
    id: Id,
    owner: usize,
    stamp: Stamp,
    live_margin: f32,
}

fn may_replace_live_axis(
    previous: &Revision, current: &Revision, group: usize,
    leases: &[Lease], physical: &[CurrentLeaseProof],
) -> bool {
    if previous.owner != current.owner || current.members.len() < 2 {
        return false;
    }
    let mut saw_lease = false;
    for l in leases.iter().filter(|l| l.id.group == group) {
        saw_lease = true;
        let Some(old) = previous.members.iter().find(|m| m.id == l.id && m.stamp == l.stamp) else {
            return false;
        };
        if physical.iter().filter(|p| p.id == l.id && p.owner == old.owner
            && p.stamp == l.stamp && p.live_margin.to_bits() == l.written.to_bits()).count() != 1
        {
            return false;
        }
    }
    saw_lease
}

unsafe fn current_axis_proofs(group: &Group, b: usize) -> Vec<CurrentLeaseProof> {
    // The caller has just collected this current group and its full set
    // of row pairs, including hidden rows. Old leases never source a read.
    group.rows[..group.n].iter().filter_map(|r| unsafe {
        let id = r.id;
        let owner = parent(id.row)?;
        if !identity(id, owner, b) || !live_attachment(id.row, owner, b) {
            return None;
        }
        Some(CurrentLeaseProof { id, owner, stamp: stamp(id.row, b)?,
            live_margin: peek(margin_at(id))? })
    }).collect()
}

unsafe fn binding_bytes(mut p: usize) -> Option<Vec<u8>> {
    if p == 0 {
        return None;
    }
    let mut out = Vec::new();
    while out.len() < 512 {
        let mut bytes = [0; 64];
        let n = (4096 - (p & 4095)).min(bytes.len()).min(512 - out.len());
        if !unsafe { crate::memcheck::read_bytes(p, &mut bytes[..n]) } {
            return None;
        }
        if let Some(z) = bytes[..n].iter().position(|&b| b == 0) {
            out.extend_from_slice(&bytes[..z]);
            return (!out.is_empty()).then_some(out);
        }
        out.extend_from_slice(&bytes[..n]);
        p = p.checked_add(n)?;
    }
    None
}

unsafe fn revision(group: usize, g: &Group, b: usize) -> Option<Revision> {
    let mut members = Vec::new();
    unsafe {
        let owner = parent(group)?;
        for row in g.rows[..g.n].iter().filter(|r| r.visible) {
            let id = row.id;
            let row_owner = parent(id.row)?;
            if !identity(id, row_owner, b) || !live_attachment(id.row, row_owner, b) {
                return None;
            }
            // 0x58C9670 reads UIIcon+160. UIText 0x1561B30 reads
            // +1B0 or calls 0xB853B0 (raw +190 / resource ID +198).
            let effective = peek::<usize>(id.label + 0x1b0)?;
            let raw = peek::<usize>(id.label + 0x190)?;
            let text_resource = (
                peek::<u32>(id.label + 0x198)?,
                peek::<u8>(id.label + 0x1dc)?,
            );
            let text = if effective == 0 {
                None
            } else {
                Some(binding_bytes(effective)?)
            };
            let text_source = if raw == 0 {
                None
            } else {
                Some(binding_bytes(raw)?)
            };
            if text.is_none() && text_source.is_none() && text_resource.0 == 0 {
                return None;
            }
            members.push(Binding {
                id,
                owner: row_owner,
                stamp: stamp(id.row, b)?,
                icon: binding_bytes(peek::<usize>(id.icon + 0x160)?)?,
                text,
                text_source,
                text_resource,
                measured: [row.key.to_bits(), row.label.to_bits(), row.gap.to_bits(),
                    peek::<f32>(id.row + 0x4c)?.to_bits()],
                icon_style: [
                    (peek::<u32>(id.icon + 0x23c)? & 1) | (u32::from(row.icon_first) << 1),
                    peek::<u32>(id.icon + 0x200)?,
                    peek::<f32>(id.icon + 0x1d0)?.to_bits(),
                ],
            });
        }
        Some(Revision { owner, members })
    }
}

fn margin_at(id: Id) -> usize {
    // 0x530eaf0: native LEFT uses x += +0x30 (0x530ec4d);
    // RIGHT uses x += offer-width-+0x38 (0x530ec53).
    id.row + if id.side == LEFT { 0x30 } else { 0x38 }
}

#[derive(Clone, Copy)]
struct Change {
    id: Id,
    owner: usize,
    stamp: Stamp,
    cleanup: bool,
    original: f32,
    before: f32,
    after: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Commit {
    All,
    Rejected,
    RollbackIncomplete,
}

/// Do not call any of the title's functions before the entire batch lands.
/// A partial write attempts to restore every earlier field in reverse
/// order. Geometry invalidation happens afterwards, not inside the batch.
pub(super) trait TransactionChange: Copy {
    fn before(self) -> f32;
    fn after(self) -> f32;
}
impl TransactionChange for Change {
    fn before(self) -> f32 {
        self.before
    }
    fn after(self) -> f32 {
        self.after
    }
}
pub(super) fn transact<C: TransactionChange>(
    changes: &[C],
    mut check: impl FnMut(C) -> bool,
    mut set: impl FnMut(C, f32) -> bool,
) -> Commit {
    if !changes.iter().copied().all(&mut check) {
        return Commit::Rejected;
    }
    for (i, c) in changes.iter().copied().enumerate() {
        if !set(c, c.after()) {
            let mut complete = true;
            for p in changes[..i].iter().copied().rev() {
                complete &= set(p, p.before());
            }
            return if complete {
                Commit::Rejected
            } else {
                Commit::RollbackIncomplete
            };
        }
    }
    Commit::All
}

unsafe fn identity(id: Id, owner: usize, b: usize) -> bool {
    // SAFETY: these addresses are gathered afresh in the current callback.
    // The ledger may compare identities but never supplies a pointer here.
    unsafe {
        owner != 0
            && parent(id.row) == Some(owner)
            && (owner == id.group
                || (peek::<usize>(owner) == Some(b + PANEL) && parent(owner) == Some(id.group)))
            && peek::<usize>(id.row) == Some(b + STACK)
            && peek::<usize>(id.icon) == Some(b + UI_ICON_VTABLE)
            && peek::<usize>(id.label) == Some(b + TEXT)
            && parent(id.icon) == Some(id.row)
            && parent(id.label) == Some(id.row)
    }
}

unsafe fn live_attachment(row: usize, owner: usize, b: usize) -> bool {
    unsafe {
        let (Some(v), Some(n), Some(p)) = (
            peek::<usize>(owner),
            peek::<u32>(owner + 0x16c),
            peek::<usize>(owner + 0x170),
        ) else {
            return false;
        };
        (v == b + STACK || v == b + PANEL)
            && p != 0
            && (1..=64).contains(&n)
            && peek::<usize>(row) == Some(b + STACK)
            && parent(row) == Some(owner)
            && (0..n as usize).any(|i| peek::<usize>(p + i * 8) == Some(row))
    }
}

unsafe fn stamp(row: usize, b: usize) -> Option<Stamp> {
    // SAFETY: only a freshly verified StackPanel row. Do NOT use +0x130:
    // the native dispatch list compacts and reassigns that index.
    unsafe {
        let params = peek::<usize>(row + 0xe8)?;
        if params == 0 || peek::<usize>(params) != Some(b + PARAMS) {
            return None;
        }
        Some(Stamp {
            params,
            name: peek::<u32>(row + 0x134)?,
        })
    }
}

fn same_row(s: &Lease, c: Change) -> bool {
    s.id.row == c.id.row && s.id.side == c.id.side && s.stamp == c.stamp
}

unsafe fn commit(
    changes: &[Change],
    b: usize,
    state: &mut Ledger,
    validate_forward: impl Fn() -> bool,
) -> bool {
    if changes.is_empty() {
        return true;
    }
    // Do not evict an active lease: that would leave a row carrying stock-
    // unknown padding. Refuse new batches if already exceptionally full.
    let new = changes
        .iter()
        .copied()
        .filter(|&c| {
            c.after.to_bits() != c.original.to_bits()
                && !state.leases.iter().any(|s| same_row(s, c))
        })
        .count();
    if new > 0 && state.leases.len() + new > 96 {
        return false;
    }
    let accepts = |c: Change| unsafe {
        stamp(c.id.row, b) == Some(c.stamp)
            && if c.cleanup {
                live_attachment(c.id.row, c.owner, b)
            } else {
                identity(c.id, c.owner, b)
            }
    };
    let result = unsafe {
        transact(
            changes,
            |c| {
                accepts(c)
                    && peek::<f32>(margin_at(c.id))
                        .is_some_and(|n| n.to_bits() == c.before.to_bits())
                    && crate::memcheck::writable(margin_at(c.id), 4)
            },
            |c, value| {
                let forward = value.to_bits() == c.after.to_bits();
                let expected = if forward { c.before } else { c.after };
                accepts(c)
                    && (!forward || validate_forward())
                    && peek::<f32>(margin_at(c.id))
                        .is_some_and(|live| live.to_bits() == expected.to_bits())
                    && crate::memcheck::write(margin_at(c.id), value)
            },
        )
    };
    if result == Commit::Rejected {
        return false;
    }
    for c in changes {
        // Rollback may fail if the UI memory disappears. Only track and
        // invalidate a still live field we can prove we changed.
        if !accepts(*c) || unsafe { peek::<f32>(margin_at(c.id)) } != Some(c.after) {
            continue;
        }
        state.leases.retain(|s| !same_row(s, *c));
        if c.after.to_bits() != c.original.to_bits() {
            state.leases.push(Lease {
                id: c.id,
                stamp: c.stamp,
                original: c.original,
                written: c.after,
            });
        }
        unsafe {
            std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_MEASURE)(c.id.row);
            std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_ARRANGE)(c.id.row);
            std::mem::transmute::<usize, InvalidateParentFn>(b + INVALIDATE_PARENT)(
                c.owner, c.id.row,
            );
        }
    }
    if result == Commit::RollbackIncomplete {
        for c in changes {
            if !state.poisoned.contains(&c.id.group) && state.poisoned.len() < 96 {
                state.poisoned.push(c.id.group);
            }
        }
        tracing::warn!("SHARED_AUTO live rollback incomplete; no new adjustments for this group");
        return false;
    }
    true
}

/// Enumerate live StackPanel rows even if they no longer contain exactly
/// one icon/label, lie in a horizontal former group, or have a new parent.
unsafe fn current_children(group: usize, b: usize) -> Vec<(usize, usize)> {
    let mut rows = Vec::new();
    unsafe {
        let mut visit = |owner: usize| {
            let (Some(n), Some(list)) = (peek::<u32>(owner + 0x16c), peek::<usize>(owner + 0x170))
            else {
                return;
            };
            if list == 0 || !(1..=64).contains(&n) {
                return;
            }
            for i in 0..n as usize {
                if let Some(row) = peek::<usize>(list + i * 8).filter(|&r| r != 0)
                    && peek::<usize>(row) == Some(b + STACK)
                    && parent(row) == Some(owner)
                {
                    rows.push((row, owner));
                }
            }
        };
        visit(group);
        if let Some((list, n)) = children(group) {
            for i in 0..n {
                if let Some(p) = peek::<usize>(list + i * 8).filter(|&p| p != 0)
                    && peek::<usize>(p) == Some(b + PANEL)
                    && parent(p) == Some(group)
                {
                    visit(p);
                }
            }
        }
    }
    rows
}

unsafe fn restoration_plan(live: &[(usize, usize)], b: usize, state: &mut Ledger) -> Vec<Change> {
    let mut changes = Vec::new();
    for &(row, owner) in live {
        if !unsafe { live_attachment(row, owner, b) } {
            continue;
        }
        let Some(stamp) = (unsafe { stamp(row, b) }) else {
            continue;
        };
        for &lease in state
            .leases
            .iter()
            .filter(|l| l.id.row == row && l.stamp == stamp)
        {
            let Some(current) = (unsafe { peek::<f32>(margin_at(lease.id)) }) else {
                continue;
            };
            if current.to_bits() == lease.written.to_bits() {
                changes.push(Change {
                    id: lease.id,
                    owner,
                    stamp,
                    cleanup: true,
                    original: lease.original,
                    before: current,
                    after: lease.original,
                });
            }
        }
        state.leases.retain(|l| {
            l.id.row != row
                || l.stamp != stamp
                || unsafe { peek::<f32>(margin_at(l.id)) }
                    .is_none_or(|v| v.to_bits() == l.written.to_bits())
        });
    }
    changes
}

unsafe fn restore_members(live: &[(usize, usize)], b: usize, state: &mut Ledger) -> bool {
    let changes = unsafe { restoration_plan(live, b, state) };
    unsafe { commit(&changes, b, state, || true) }
}

unsafe fn revert(group: usize, b: usize, state: &mut Ledger) -> bool {
    // Successful leases must not become rejection tombstones on normal slot
    // teardown; the very same native slots can publish the same group again.
    state.edge_status.retain(|e| e.0 != group);
    state.expansion.retain(|(id, req)| *id != group || !req.settled);
    for (id, req) in &mut state.expansion {
        if *id == group { req.pending = false; req.settled = false; }
    }
    unsafe { denial_session::observe(group, b, state, None) };
    state.reserve.retain(|(g, _)| *g != group);
    // SAFETY: Walk from the currently seen group; never follow a cached
    // lease. An owned live row may have become structurally ineligible.
    if paint_write::has_leases(group,&state.paint) {
        let r=unsafe { paint_write::restore(group,b,&mut state.paint) };
        if matches!(r,paint_write::Outcome::Blocked | paint_write::Outcome::Rejected) {
            return false;
        }
    }
    if state.leases.is_empty() {
        return true;
    }
    let rows = unsafe { current_children(group, b) };
    unsafe { restore_members(&rows, b, state) }
}

/// Revert checks attachments through the current callback. Only after the transaction
/// and both ledgers agree may the caller report its original terminal/stock outcome.
unsafe fn rollback_checked(group: usize, b: usize, state: &mut Ledger) -> bool {
    let wrote_back = unsafe { revert(group, b, state) };
    state.finish_restore(group, wrote_back, state.has_claims(group), Instant::now())
}

// A locator miss may expose just one current row after a reparent. A partial success
// may retire that row, never claim that the rest of the old group is now stock.
unsafe fn restore_attached_checked(row: usize, owner: usize, b: usize, state: &mut Ledger) {
    let mut groups = paint_write::groups_for_row(row, &state.paint);
    for axis in state.leases.iter().filter(|l| l.id.row == row) {
        if !groups.contains(&axis.id.group) { groups.push(axis.id.group); }
    }
    if groups.is_empty() { return; }
    let ax = unsafe { restore_members(&[(row, owner)], b, state) };
    let pa = unsafe { paint_write::restore_attached(row, owner, b, &mut state.paint) };
    let ok = ax && matches!(pa, paint_write::Outcome::Restored | paint_write::Outcome::Unchanged);
    let paint_left = paint_write::groups_for_row(row, &state.paint);
    for id in groups {
        let left = paint_left.contains(&id)
            || state.leases.iter().any(|l| l.id.row == row && l.id.group == id);
        state.finish_restore(id, ok, left, Instant::now());
    }
}

pub(super) unsafe fn cleanup_current(e: usize, vt: usize, b: usize) {
    if !CHECKED.load(Ordering::Acquire) {
        return;
    }
    {
        let Ok(mut state) = OWNED.try_lock() else {
            return;
        };
        // May be the final visibility/detach notification even after all leases were restored.
        unsafe { denial_session::observe_current_ancestry(e, b, &mut state) };
        if state.leases.is_empty() && !paint_write::any(&state.paint) {
            return;
        }
        // We reached this from the same current callback but the group no
        // longer passes locate. Restore any matching live rows still found
        // through the new ancestry regardless of their old child shape.
        unsafe {
            let row = if vt == b + STACK || vt == b + PANEL {
                Some(e)
            } else {
                parent(e)
            };
            let Some(row) = row else {
                return;
            };
            if paint_write::has_leases(row, &state.paint)
                || state.leases.iter().any(|l| l.id.group == row) {
                rollback_checked(row, b, &mut state);
            }
            if let Some(owner) = parent(row) {
                if paint_write::has_leases(owner, &state.paint)
                    || state.leases.iter().any(|l| l.id.group == owner) {
                    rollback_checked(owner, b, &mut state);
                }
                restore_attached_checked(row, owner, b, &mut state);
                if let Some(group) = parent(owner)
                    && peek::<usize>(owner) == Some(b + PANEL)
                    && (paint_write::has_leases(group, &state.paint)
                        || state.leases.iter().any(|l| l.id.group == group))
                {
                    rollback_checked(group, b, &mut state);
                }
            }
        }
    }
}

fn renderer_clip(parent: Rect, safe: Rect, [sx, sy]: [f64; 2]) -> Option<Rect> {
    let clip = Rect {
        left: parent.left.max(safe.left) * sx,
        right: parent.right.min(safe.right) * sx,
        top: parent.top.max(safe.top) * sy,
        bottom: parent.bottom.min(safe.bottom) * sy,
    };
    ([sx, sy].into_iter().all(|v| v.is_finite() && v > 0.0)
        && [parent, safe, clip].into_iter().all(|r| {
            [r.left, r.right, r.top, r.bottom].into_iter().all(f64::is_finite)
                && r.left < r.right && r.top < r.bottom
        })).then_some(clip)
}

fn scale_ok(v: [f32; 2]) -> bool {
    v.into_iter().all(|x| (0.1..=16.0).contains(&x))
}
fn clean(e: usize) -> bool {
    // SAFETY: callers only supply currently checked title widgets.
    unsafe { peek::<u32>(e + 0x148).is_some_and(|v| v & DIRTY == 0) }
}

// The exact getter calls only the H/V align resolver methods (plus the
// reflected StackParams type query). Before calling it check the complete
// live ancestry, and whitelist those read-only vtable entries. No gameplay
// functions, old projected-position cache or uncontrolled vtable call.
pub(super) unsafe fn guarded_chain(e: usize, b: usize) -> Option<(usize, usize, [f64; 2], bool)> {
    let mut seen = [0; LIMIT_CHAIN];
    let mut at = e;
    let mut safe = 0;
    let mut scale = [1.0; 2];
    let mut all_clean = true;
    let mut direction = None;
    unsafe {
        for i in 0..LIMIT_CHAIN {
            if at == 0 || seen[..i].contains(&at) {
                return None;
            }
            seen[i] = at;
            let vt = peek::<usize>(at)?;
            let rv = vt.checked_sub(b)?;
            if !(0x05f4_1000..0x067e_2000).contains(&rv) {
                return None;
            }
            let hv = (
                peek::<usize>(vt + 0x110)?.checked_sub(b)?,
                peek::<usize>(vt + 0x118)?.checked_sub(b)?,
            );
            if !matches!(
                hv,
                (0x4380, 0x4380) | (0x591740, 0x591790) | (0x591830, 0x591860)
            ) {
                return None;
            }
            if hv == (0x591740, 0x591790) && stack(at, b).is_none() {
                return None;
            }
            if let Some(v) = peek::<u32>(at + 0x68).filter(|&v| v != 0)
                && direction.is_none()
            {
                direction = Some(v);
            }
            let s = peek::<[f32; 2]>(at + 0x108)?;
            if !scale_ok(s) || visible(at) != Some(true) {
                return None;
            }
            scale[0] *= f64::from(s[0]);
            scale[1] *= f64::from(s[1]);
            all_clean &= clean(at);
            if rv == SAFE {
                if safe != 0 {
                    return None;
                }
                safe = at;
            }
            at = peek::<usize>(at + 0x70)?;
            if at == 0 {
                return (safe != 0
                    && direction.unwrap_or(1) == 1
                    && scale.into_iter().all(|s| (0.05..=20.).contains(&s)))
                .then_some((safe, seen[i], scale, all_clean));
            }
        }
    }
    None
}

unsafe fn unbounded_x(e: usize) -> bool {
    // SAFETY: caller already matched a currently visible StackPanel/Panel.
    unsafe {
        peek::<f32>(e + 0x40).is_some_and(|w| w.is_finite() && w < 0.)
            && peek::<f32>(e + 0x50) == Some(0.)
    }
}

pub(super) unsafe fn projected(e: usize, b: usize) -> Option<Rect> {
    // SAFETY: caller verified the complete live chain and the getter's
    // pure align-vtable branches for this object.
    let mut out = [0_f32; 4];
    unsafe {
        std::mem::transmute::<usize, unsafe extern "C" fn(usize, *mut [f32; 4])>(b + GET_RECT)(
            e, &mut out,
        );
    }
    let [x, y, w, h] = out.map(f64::from);
    (out.into_iter().all(f32::is_finite) && w > 0.0 && h > 0.0 && w <= 16384. && h <= 16384.)
        .then_some(Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        })
}

fn same_edges(actual: Option<[f64; 2]>, expected: Rect) -> bool {
    actual.is_some_and(|[l, r]| {
        (l - expected.left).abs() <= 0.15 && (r - expected.right).abs() <= 0.15
    })
}

#[derive(Clone, Copy)]
struct LiveRow {
    id: Id,
    row: Row,
    margin: [f32; 2],
    original: f32,
    height: f32,
}

unsafe fn analysis(
    group: usize,
    g: &Group,
    b: usize,
    state: &mut Ledger,
    observed: &Revision,
    continuous: bool,
) -> Result<Reason, (Reason, f64, f64, f64, usize)> {
    let fail = |r| (r, 0., 0., 0., 0);
    let mut rows = Vec::new();
    let mut live = Vec::new();
    let mut natural = 0.0_f64;
    let mut hsum = 0.0_f64;
    let mut common_margin = None;
    let mut gaps = None;
    let mut positions = Vec::new();
    let side = g.rows[0].id.side;
    let epoch = EPOCH.fetch_add(1, Ordering::Relaxed);
    unsafe {
        let (safe, viewport, scale, is_clean) =
            guarded_chain(group, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        let owner = parent(group).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        let owner_vt = peek::<usize>(owner).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        if owner_vt != b + PANEL && stack(owner, b).is_none_or(|(axis, _, _)| axis != VERTICAL) {
            return Err(fail(Reason::NoColumn));
        }
        let group_m = [peek::<f32>(group + 0x30), peek::<f32>(group + 0x38)];
        if !group_m.into_iter().all(|m| m.is_some_and(sane))
            || peek::<u32>(group + 0x58) != Some(AUTO)
        {
            return Err(fail(Reason::NoColumn));
        }
        let group_dims = stack(group, b).ok_or_else(|| fail(Reason::NoColumn))?;
        if !sane(group_dims.1) {
            return Err(fail(Reason::NoColumn));
        }
        // Unmeasured transient topology is not a usable approximation.
        // Keep an already accepted lease while this same group reflows.
        if !is_clean {
            if PENDING_LOGS.fetch_add(1, Ordering::Relaxed) < 8 {
                tracing::info!(group_flags=?peek::<u32>(group+0x148),owner_flags=?peek::<u32>(owner+0x148),
                    safe_flags=?peek::<u32>(safe+0x148),"SHARED_AUTO unstable ancestor; waiting for native layout");
            }
            return Err(fail(Reason::PendingMeasure));
        }
        for &row in &g.rows[..g.n] {
            let id = row.id;
            let owner = parent(id.row).ok_or_else(|| fail(Reason::NoColumn))?;
            let stamp = stamp(id.row, b).ok_or_else(|| fail(Reason::NoColumn))?;
            if !identity(id, owner, b) {
                return Err(fail(Reason::NoColumn));
            }
            if !row.visible {
                continue;
            }
            if !clean(id.row) || !clean(id.icon) || !clean(id.label) || !clean(owner) {
                if PENDING_LOGS.fetch_add(1, Ordering::Relaxed) < 8 {
                    tracing::info!(row_flags=?peek::<u32>(id.row+0x148),icon_flags=?peek::<u32>(id.icon+0x148),
                        text_flags=?peek::<u32>(id.label+0x148),"SHARED_AUTO unstable row; waiting for native layout");
                }
                return Err(fail(Reason::PendingMeasure));
            }
            if peek::<u32>(id.row + 0x60) != Some(side)
                || peek::<u32>(id.row + 0x58) != Some(AUTO)
                || peek::<u32>(id.row + 0x5c) != Some(SIZE_RAW)
                || peek::<[f32; 2]>(id.row + 0x108) != Some([1., 1.])
                || !unbounded_x(id.row)
                || peek::<f32>(id.row + 0x34) != Some(0.)
                || peek::<f32>(id.row + 0x3c) != Some(0.)
                || !matches!(peek::<u32>(id.row + 0x68), Some(0 | 1))
                || peek::<u32>(id.label + 0x58) != Some(AUTO)
                || !matches!(peek::<u8>(id.label + 0x1ce), Some(0 | 2))
            {
                return Err(fail(Reason::NoColumn));
            }
            // Plain transparent alternatives are measured like their one
            // active row. Reject transforms and margins on that wrapper.
            if owner != group
                && (peek::<[f32; 2]>(owner + 0x108) != Some([1., 1.])
                    || margins(owner) != Some(0.)
                    || peek::<u32>(owner + 0x58) != Some(AUTO)
                    || !unbounded_x(owner)
                    || peek::<f32>(owner + 0x34) != Some(0.)
                    || peek::<f32>(owner + 0x3c) != Some(0.)
                    || !matches!(peek::<u32>(owner + 0x68), Some(0 | 1))
                    || peek::<u32>(owner + 0x60) != Some(side))
            {
                return Err(fail(Reason::NoColumn));
            }
            let (Some(ml), Some(mr), Some(height)) = (
                peek::<f32>(id.row + 0x30),
                peek::<f32>(id.row + 0x38),
                peek::<f32>(id.row + 0x4c),
            ) else {
                return Err(fail(Reason::NoColumn));
            };
            if !sane(ml)
                || !sane(mr)
                || !sane(height)
                || height <= 0.0
                || !sane(row.key)
                || row.key <= 0.0
                || !sane(row.label)
                || row.label <= 0.0
                || !sane(row.gap)
            {
                return Err(fail(Reason::NoColumn));
            }
            let current = if side == LEFT { ml } else { mr };
            let other = if side == LEFT { mr } else { ml };
            if state.leases.iter().any(|s| {
                s.id.row == id.row
                    && s.stamp == stamp
                    && s.id.side != side
                    && s.written.to_bits() == other.to_bits()
            }) {
                // A reused native component now follows the other anchor:
                // restore the old outer edge for the whole group first.
                return Err(fail(Reason::NoColumn));
            }
            if [id.icon, id.label]
                .into_iter()
                .any(|w| peek::<f32>(w + 0x9c).is_none_or(|h| !sane(h) || h > height + 0.05))
            {
                return Err(fail(Reason::UntrustedBounds));
            }
            if state.leases.iter().any(|s| {
                s.id.row == id.row
                    && s.id.side == id.side
                    && s.stamp != stamp
                    && s.written.to_bits() == current.to_bits()
            }) {
                // May have recycled a layout object; do not stack padding on
                // a value whose ownership we cannot establish.
                return Err(fail(Reason::UntrustedBounds));
            }
            let original = state
                .leases
                .iter()
                .find(|s| {
                    s.id.row == id.row
                        && s.id.side == id.side
                        && s.stamp == stamp
                        && s.written.to_bits() == current.to_bits()
                })
                .map_or(current, |s| s.original);
            let stock = [
                if side == LEFT { original } else { ml },
                if side == RIGHT { original } else { mr },
            ];
            if common_margin.is_some_and(|v| v != stock) || gaps.is_some_and(|v| v != row.gap) {
                return Err(fail(Reason::NoColumn));
            }
            common_margin = Some(stock);
            gaps = Some(row.gap);
            natural = natural.max(
                f64::from(row.key)
                    + f64::from(row.label)
                    + f64::from(row.gap)
                    + f64::from(stock[0])
                    + f64::from(stock[1]),
            );
            hsum += f64::from(height);
            live.push(LiveRow {
                id,
                row,
                margin: stock,
                original,
                height,
            });
        }
        if live.len() < 2 {
            return Err(fail(Reason::NoColumn));
        }
        hsum += f64::from(group_dims.1) * (live.len() - 1) as f64;

        let whole = projected(group, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        let pr = projected(owner, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        let safe_widget = safe;
        let safe_rect = projected(safe, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        let viewport_rect = projected(viewport, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        // uiSafezone uses viewport dimensions, not its own widget
        // dimensions. Only use its ratios when both are the same box.
        if peek::<[u32; 2]>(safe + 0x60) != Some([3, 3])
            || [
                safe_rect.left - viewport_rect.left,
                safe_rect.top - viewport_rect.top,
                safe_rect.right - viewport_rect.right,
                safe_rect.bottom - viewport_rect.bottom,
            ]
            .into_iter()
            .any(|d| d.abs() > 0.1)
        {
            return Err(fail(Reason::UntrustedBounds));
        }
        let ratio = peek::<[f32; 2]>(safe + 0x1f0).ok_or_else(|| fail(Reason::UntrustedBounds))?;
        if !ratio.into_iter().all(|r| (0.7..=1.0).contains(&r)) {
            return Err(fail(Reason::UntrustedBounds));
        }
        let mx = (1. - f64::from(ratio[0])) * (safe_rect.right - safe_rect.left) * 0.5;
        let my = (1. - f64::from(ratio[1])) * (safe_rect.bottom - safe_rect.top) * 0.5;
        let mut pr = Rect {
            left: pr.left / scale[0],
            top: pr.top / scale[1],
            right: pr.right / scale[0],
            bottom: pr.bottom / scale[1],
        };
        let safe = Rect {
            left: (safe_rect.left + mx) / scale[0],
            top: (safe_rect.top + my) / scale[1],
            right: (safe_rect.right - mx) / scale[0],
            bottom: (safe_rect.bottom - my) / scale[1],
        };
        let pin = (if side == LEFT {
            whole.left
        } else {
            whole.right
        }) / scale[0];
        let y = whole.top / scale[1];
        let y_end = whole.bottom / scale[1];
        // The actual allocated parent is the ceiling, not the widest
        // stock row. Also honor the group's native max and safe area.
        let max = peek::<f32>(group + 0x40)
            .filter(|v| v.is_finite())
            .ok_or_else(|| fail(Reason::UntrustedBounds))?;
        // Capture the independent offers before the native max clips the parent.
        let pin_distance = |bounds: Rect| {
            if side == LEFT { bounds.right - pin } else { pin - bounds.left }
        };
        let parent_offer = pin_distance(pr);
        let safe_offer = pin_distance(safe);
        if max >= 0. {
            if side == LEFT {
                pr.right = pr.right.min(pin + f64::from(max));
            } else {
                pr.left = pr.left.max(pin - f64::from(max));
            }
        }
        // No latent vertical changes. This captures the measured native
        // height contract of the existing fixed-height vertical group.
        if (y_end - y - hsum).abs() > 0.05 {
            return Err(fail(Reason::UntrustedBounds));
        }
        let (top, bottom) = (y, y_end);
        let order = if live[0].row.icon_first {
            Order::IconThenText
        } else {
            Order::TextThenIcon
        };
        for l in &live {
            let child = projected(l.id.row, b).ok_or_else(|| fail(Reason::UntrustedBounds))?;
            let (r_top, r_bottom) = (child.top / scale[1], child.bottom / scale[1]);
            let expected_width =
                f64::from(l.row.key) + f64::from(l.row.label) + f64::from(l.row.gap);
            if ((child.right - child.left) / scale[0] - expected_width).abs() > 0.1 {
                return Err(fail(Reason::UntrustedBounds));
            }
            if r_top < top - 0.05
                || r_bottom > bottom + 0.05
                || (r_bottom - r_top - f64::from(l.height)).abs() > 0.05
            {
                return Err(fail(Reason::UntrustedBounds));
            }
            // Prove the existing row uses this anchor before shifting it.
            // The delta is relative to the native margin (including any
            // currently owned lease), never last frame's projection.
            let current = peek::<f32>(margin_at(l.id)).ok_or_else(|| fail(Reason::NoColumn))?;
            let actual = if side == LEFT { child.left / scale[0] } else { child.right / scale[0] };
            let stock_edge = if side == LEFT { pin + f64::from(current) } else { pin - f64::from(current) };
            if (actual - stock_edge).abs() > 0.15 {
                return Err(fail(Reason::UntrustedBounds));
            }
            let mut k = f64::from(l.row.key);
            let mut t = f64::from(l.row.label);
            let gap = f64::from(l.row.gap);
            // Fixed outer margins belong to each outside box. These never
            // feed back our added contribution: from each child read directly.
            if l.row.icon_first {
                k += f64::from(l.margin[0]);
                t += f64::from(l.margin[1]);
            } else {
                t += f64::from(l.margin[0]);
                k += f64::from(l.margin[1]);
            }
            let w = k + gap + t;
            let (left, right) = if side == LEFT {
                (pin, pin + w)
            } else {
                (pin - w, pin)
            };
            rows.push(geometry::Row {
                id: l.id.row as u64,
                epoch,
                presence: Presence::Visible,
                order: if l.row.icon_first { Order::IconThenText } else { Order::TextThenIcon },
                native: Rect {
                    left,
                    top: r_top,
                    right,
                    bottom: r_bottom,
                },
                icon: Occupied {
                    width: k,
                    top: r_top,
                    bottom: r_bottom,
                },
                text: Occupied {
                    width: t,
                    top: r_top,
                    bottom: r_bottom,
                },
                gap,
                no_wrap: true,
            });
            positions.push((child.left / scale[0], child.right / scale[0]));
        }
        let available = if side == LEFT {
            pr.right.min(safe.right) - pin
        } else {
            pin - pr.left.max(safe.left)
        };
        let anchor = if side == LEFT {
            Anchor::Left(pin)
        } else {
            Anchor::Right(pin)
        };
        let opposite = matches!((side, order),
            (LEFT, Order::TextThenIcon) | (RIGHT, Order::IconThenText));
        let previous_width = state.reserve.iter().find(|(g, _)| *g == group).map(|(_, w)| *w);
        let d = geometry::native_axis(Input {
            epoch,
            mode: Mode::Keyboard,
            anchor,
            parent: Some(pr),
            safe_zone: Some(safe),
            rows: &rows,
        }, previous_width);
        if WIDTH_LOGS.load(Ordering::Relaxed) < 120 {
            let offer = width_audit::Offers {
                parent: parent_offer, max: (max >= 0.).then_some(f64::from(max)), safe: safe_offer,
            };
            let (reject, native_fits, planned_width) = match &d {
                Decision::Native { reason, fits } => (Some(*reason), Some(*fits), None),
                Decision::Aligned { width, .. } => (None, None, Some(*width)),
            };
            // Report the minimum requested width; planned_width also includes
            // any intentional reserve retained by native_axis on success.
            let (mut widest_icon, mut widest_text) = (0.0_f64, 0.0_f64);
            for row in &rows {
                widest_icon = widest_icon.max(row.icon.width);
                widest_text = widest_text.max(row.text.width);
            }
            let gap = rows[0].gap;
            let required = widest_icon + gap + widest_text;
            let key = width_audit::Key::new(reject, live.len(), offer, required);
            if width_audit::new_sample(&mut state.widths_logged, group, key)
                && WIDTH_LOGS.fetch_add(1, Ordering::Relaxed) < 120
            {
                tracing::info!(
                    ?reject, ?native_fits, ?planned_width, required, natural, available,
                    widest_icon, widest_text, gap, n = live.len(),
                    anchor = if side == LEFT { "left" } else { "right" },
                    ?order, parent_offer, group_max = ?offer.max, safe_offer,
                    measured_group_width = (whole.right - whole.left) / scale[0],
                    limiting_bits = offer.limiting(),
                    owner_width_mode = ?peek::<u32>(owner + 0x58),
                    frame = larp_gpu::frame::current(),
                    "SHARED_AUTO width"
                );
            }
        }
        let trial = state.expansion.iter().find(|(id,r)| *id == group && (r.pending || r.settled))
            .map(|(_,r)| {
                // Revalidate a copy only. Waiting on dirty layout preserves
                // both the original ledger identity and request start time.
                let mut trial = *r;
                if continuous { trial.revision_key = observed.expansion_key(); }
                trial
            });
        if let Some(r) = trial {
            let now = Instant::now();
            let key = observed.expansion_key();
            // whole is projected(group); pr is projected(owner) with any native
            // max applied. Never substitute the owner's offer for actual group width.
            let measured_group = Rect {
                left: whole.left / scale[0], right: whole.right / scale[0], top: y, bottom: y_end,
            };
            let measured_width = measured_group.right - measured_group.left;
            let actual_offer = available.min(measured_width);
            let required = match &d {
                Decision::Aligned { width, .. } => Some(*width),
                Decision::Native { .. } => None,
            };
            let same = owner == r.owner && r.axis_matches(side);
            if same && r.awaiting_width(key, pin, y, y_end, actual_offer, now) {
                return Err((Reason::PendingMeasure, natural, r.width, actual_offer, live.len()));
            }
            let valid = same && required
                .and_then(|w| r.for_current_layout(key, w, natural, measured_group, pr, safe))
                .is_some_and(|current|
                    current.reached(pin,y,y_end,actual_offer,now)
                    && current.still_safe(b,group,safe_widget,scale,pr,safe));
            if !valid {
                return Err((Reason::ExpandRefused, natural, required.unwrap_or(r.width), actual_offer, live.len()));
            }
        }
        let mut proposal = None;
        let mut candidate_checked = false;
        let mut d = d;
        // Do not widen a fixed allocation, override any clamp, or reattempt
        // the same physical owner's declined negotiation on each callback.
        if trial.is_none() && max < 0. && parent_offer + 0.05 < safe_offer
            && matches!(d, Decision::Native { reason: geometry::Reason::InsufficientWidth,
                fits: geometry::NativeFits::Yes })
            && !state.leases.iter().any(|l| l.id.group == group)
            && !paint_write::has_leases(group,&state.paint)
        {
            let revision_key = observed.expansion_key();
            let now = Instant::now();
            let prior = state.expansion.iter().position(|(id,r)| *id == group && r.owner == owner);
            let slot = match prior {
                Some(i) if !state.expansion[i].1.blocks(revision_key,now) => Some(i),
                Some(_) => None,
                None if state.expansion.len() < 96 => Some(state.expansion.len()),
                None => None, // Live/denied presentation slots are retired by verified end, never by elapsed time.
            };
            if let Some(slot) = slot {
                candidate_checked = true;
                let required = rows.iter().map(|r|r.icon.width).fold(0.,f64::max)
                    + rows.iter().map(|r|r.text.width).fold(0.,f64::max) + rows[0].gap;
                match owner_expand::propose(b,group,owner,safe_widget,scale,side,pin,y,y_end,pr,safe,required,natural) {
                    Ok(mut req) => {
                        let plan = geometry::native_axis(Input {
                            epoch, mode: Mode::Keyboard, anchor, parent: Some(req.candidate),
                            safe_zone: Some(safe), rows: &rows,
                        }, None);
                        if matches!(plan, Decision::Aligned { .. }) {
                            req.revision_key = revision_key;
                            proposal = Some((slot,req));
                            d = plan;
                        } else {
                            owner_expand::log_reject(owner_expand::Reject::synthetic(owner), b, group, revision_key, owner_expand::Stage::Propose,
                                safe_widget, scale, Some(req.plan_boxes()), natural, required);
                        }
                    }
                    Err(reason) => owner_expand::log_reject(reason, b, group, revision_key, owner_expand::Stage::Propose,
                        safe_widget, scale, None, natural, required),
                }
            }
        }
        let Decision::Aligned {
            width, placements, ..
        } = d
        else {
            let reason = match d {
                _ if trial.is_some() => Reason::ExpandRefused,
                _ if candidate_checked => Reason::ExpandGuarded,
                Decision::Native {
                    fits: geometry::NativeFits::No,
                    ..
                } => Reason::OverflowUnresolved,
                Decision::Native {
                    fits: geometry::NativeFits::Yes,
                    ..
                } => Reason::StockFit,
                _ => Reason::UntrustedBounds,
            };
            return Err((reason, natural, 0., available, live.len()));
        };
        let pads: Vec<_> = live.iter().zip(&placements).map(|(l, p)| {
            let extra = if side == LEFT {
                p.icon.left.min(p.text.left) - pin
            } else {
                pin - p.icon.right.max(p.text.right)
            };
            (l.id, extra.max(0.0))
        }).collect();
        let mut changes = Vec::new();
        for &r in &g.rows[..g.n] {
            let id = r.id;
            let Some(owner) = parent(id.row) else {
                return Err(fail(Reason::NoColumn));
            };
            let Some(before) = peek::<f32>(margin_at(id)) else {
                return Err(fail(Reason::NoColumn));
            };
            let stamp = stamp(id.row, b).ok_or_else(|| fail(Reason::NoColumn))?;
            let own = state.leases.iter().find(|l| {
                l.id.row == id.row
                    && l.id.side == id.side
                    && l.stamp == stamp
                    && l.written.to_bits() == before.to_bits()
            });
            let orig = own.map_or(before, |s| s.original);
            let after = if let Some((_, extra)) = pads.iter().find(|(key, _)| *key == id) {
                debug_assert!(live.iter().any(|l| l.id == id && orig == l.original));
                orig + *extra as f32
            } else {
                orig
            };
            if !sane(after) || !sane(before) {
                return Err(fail(Reason::NoColumn));
            }
            if before.to_bits() != after.to_bits() {
                changes.push(Change {
                    id,
                    owner,
                    stamp,
                    cleanup: false,
                    original: orig,
                    before,
                    after,
                });
            } else if let Some(lease) = state.leases.iter_mut().find(|l| {
                l.id.row == id.row
                    && l.id.side == id.side
                    && l.stamp == stamp
                    && l.written.to_bits() == before.to_bits()
            }) {
                lease.id = id;
            }
        }
        // Re-read authoritative bindings immediately before confirming or
        // writing. Do not commit a result calculated across a publication.
        let still_current = || {
            Group::collect(group, b)
                .and_then(|snapshot| revision(group, &snapshot, b))
                .as_ref()
                == Some(observed)
        };
        if !still_current() {
            return Err(fail(Reason::BindingChanged));
        }
        if let Some((_,req)) = proposal {
            // Row's desired width plus this anchor-side margin is the actual
            // request. If it will not make the owner remeasure, never write it.
            let want = rows.iter().zip(&pads)
                .map(|(r, (_,extra))| r.native.right-r.native.left + extra)
                .fold(0.,f64::max);
            if changes.is_empty() || !want.is_finite() || (want-req.width).abs() > 0.05 {
                return Err((Reason::ExpandRefused,natural,width,available,live.len()));
            }
        }
        // A trial finishes only on one clean post-arrange pass. Do not
        // renegotiate a changing margin or use the guessed bounds for paint.
        if trial.is_some_and(|r| r.pending) && !changes.is_empty() {
            return Err((Reason::ExpandRefused,natural,width,available,live.len()));
        }
        let status = if changes.is_empty() {
            // Report settled, not just writes made, only after native
            // projection confirms every content box on the new strip.
            for (((l, (left, right)), placement), (_, extra)) in
                live.iter().zip(positions).zip(placements).zip(pads)
            {
                let expected = if side == LEFT {
                    pin + f64::from(l.margin[0]) + extra
                } else {
                    pin - f64::from(l.margin[1]) - extra
                };
                let got = if side == LEFT { left } else { right };
                // Row ownership alone cannot prove the middle gap. Verify
                // the actual projected glyph and label *layout boxes* too.
                // Add declared margins back, matching native advances.
                let edges = |widget, outer: [f32; 2]| -> Option<[f64; 2]> {
                    let rect = projected(widget, b)?;
                    let ml = peek::<f32>(widget + 0x30)? + outer[0];
                    let mr = peek::<f32>(widget + 0x38)? + outer[1];
                    Some([
                        rect.left / scale[0] - f64::from(ml),
                        rect.right / scale[0] + f64::from(mr),
                    ])
                };
                let leading = [l.margin[0], 0.];
                let trailing = [0., l.margin[1]];
                let (key_outer, text_outer) = if l.row.icon_first {
                    (leading, trailing)
                } else {
                    (trailing, leading)
                };
                if placement.id != l.id.row as u64
                    || (expected - got).abs() > 0.15
                    || !same_edges(edges(l.id.icon, key_outer), placement.icon)
                    || !same_edges(edges(l.id.label, text_outer), placement.text)
                {
                    return Err((
                        Reason::UntrustedBounds,
                        natural,
                        width,
                        available,
                        live.len(),
                    ));
                }
            }
            Reason::LayoutBoxesAligned
        } else {
            Reason::Arranging
        };
        if !commit(&changes, b, state, &still_current) {
            return Err((
                Reason::CommitRejected,
                natural,
                width,
                available,
                live.len(),
            ));
        }
        if continuous && let Some((_, req)) = state.expansion.iter_mut().find(|(id,_)| *id == group) {
            req.revision_key = observed.expansion_key();
            tracing::info!(group=owner_expand::trace_group(group), n=live.len(),
                frame=larp_gpu::frame::current(), "SHARED_AUTO DrawTableRetained");
        }
        if let Some((slot,req)) = proposal {
            if slot == state.expansion.len() { state.expansion.push((group,req)); }
            else { state.expansion[slot] = (group,req); }
            arm_remeasure(group,state);
            denial_session::mark(group);
            state.log(group,Reason::ExpandRequested,natural,width,available,live.len());
            return Ok(Reason::Arranging);
        }
        if let Some(r) = state.expansion.iter_mut().find(|(id,r)| *id == group && r.pending) {
            r.1.pending = false;
            r.1.settled = true;
            state.log(group,Reason::ExpandSettled,natural,width,available,live.len());
        }
        // Plain (non-expanding) two-column writes also need a clean callback.
        if status == Reason::Arranging && native_visible_asset::enabled() {
            arm_remeasure(group, state);
        }
        let mut remeasure_after_paint = false;
        if status == Reason::LayoutBoxesAligned
            && native_visible_asset::enabled()
        {
            // Parent and safe are both in unscaled units. Project the
            // entire intersection once to match projected(row) in the asset-edge adapter.
            let mut report = native_visible_asset::Report::default();
            let outcome = renderer_clip(pr, safe, scale).and_then(|clip| {
                native_visible_asset::apply(
                    group, b, &mut state.paint, observed, &live, order, clip, still_current,
                    &mut report,
                )
            });
            if native_visible_asset::enabled() {
                let key = (group, observed.expansion_key(), report.stage, outcome);
                let first = !state.edge_status.iter().any(|e| *e == key);
                if first {
                    state.edge_status.retain(|e| e.0 != group);
                    if state.edge_status.len() >= 96 { state.edge_status.remove(0); }
                    state.edge_status.push(key);
                    tracing::info!(group=owner_expand::trace_group(group), stage=?report.stage,
                        row=report.row, ?outcome, hints=report.hints, dx=?report.dx, n=live.len(),
                        frame=larp_gpu::frame::current(), "SHARED_AUTO AssetEdge");
                }
                // Layout can precede the last draw. A missing proof never
                // authorizes a write. Revisit only this live group/owner on
                // native callbacks, without restarting the same wait.
                if report.stage == native_visible_asset::Stage::WaitDraw && outcome.is_none() {
                    if first { arm_remeasure(group, state); }
                    remeasure_after_paint = state.remeasure.allows(group, owner, Instant::now());
                }
            }
            if native_visible_asset::enabled()
                && matches!(outcome, Some(paint_write::Outcome::Applied | paint_write::Outcome::Restored))
            {
                // A cap-only margin write invalidates the same live tree.
                // Permit its bounded clean follow-up, not a second write on
                // a stale/temporarily unpublished binding.
                arm_remeasure(group, state);
                remeasure_after_paint = true;
            }
            let complete = matches!(outcome, Some(paint_write::Outcome::Applied | paint_write::Outcome::Unchanged));
            if complete || !paint_write::has_leases(group, &state.paint) {
                state.paint_pending.retain(|(g, _)| *g != group);
            } else if let Some((_, at)) = state.paint_pending.iter().find(|(g, _)| *g == group) {
                if at.elapsed() > Duration::from_millis(200) {
                    let undo = paint_write::restore(group, b, &mut state.paint);
                    let left = paint_write::has_leases(group, &state.paint);
                    let ok = matches!(undo, paint_write::Outcome::Restored | paint_write::Outcome::Unchanged);
                    state.paint_pending.retain(|(g, _)| *g != group);
                    if !state.finish_restore(group, ok, left, Instant::now()) {
                        return Err((Reason::CommitRejected, natural, width, available, live.len()));
                    }
                }
            } else if state.paint_pending.len() < 32 {
                state.paint_pending.push((group, Instant::now()));
            }
        }
        state.reserve.retain(|(g, _)| *g != group);
        if opposite && state.reserve.len() < 96 {
            state.reserve.push((group, width));
        }
        state.log(group, status, natural, width, available, live.len());
        Ok(if remeasure_after_paint { Reason::Arranging } else { status })
    }
}

pub(super) unsafe fn observe_denied_zero(e: usize, vt: usize) {
    if e == 0 || !CHECKED.load(Ordering::Relaxed) || !denial_session::maybe(e) { return; }
    let b = base();
    if b == 0 || vt != b + STACK { return; }
    if let Ok(mut state) = OWNED.try_lock() {
        unsafe { denial_session::observe(e, b, &mut state, None) };
    }
}

static REMEASURE_WAITING: AtomicBool = AtomicBool::new(false);

pub(super) fn accept_layout_callback(flags: u32) -> bool {
    // This is only a cheap fast gate. The zero-flag path subsequently
    // checks the *current* group's owner and the ticket's expiry.
    native_remeasure::admit_callback(flags, REMEASURE_WAITING.load(Ordering::Relaxed))
}

pub(super) unsafe fn update(group: usize, b: usize, flags: u32) {
    if !CHECKED.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut state) = OWNED.try_lock() else {
        return;
    };
    let now = Instant::now();
    state.remeasure.prune(now);
    let fresh_window = flags == 0 && state.remeasure.any()
        && unsafe { parent(group) }.is_some_and(|owner| state.remeasure.allows(group, owner, now));
    let admission = callback_admission::route(
        flags, group, fresh_window, state.restore_due(group, now),
        state.expansion.iter().filter(|(_, r)| r.pending).map(|(id, r)| (*id, r.expired(now))),
    );
    if admission != callback_admission::Route::Skip {
        unsafe { update_live(group, b, &mut state, admission == callback_admission::Route::CleanupOnly) };
    }
    // Do not let B prune A's cleanup by looking at A's expired negotiation
    // deadline. Debt survives until a matching current attachment is seen.
    REMEASURE_WAITING.store(callback_admission::listen(
        state.remeasure.any(), state.expansion.iter().any(|(_, r)| r.pending),
        state.any_restore_due(Instant::now()),
    ), Ordering::Relaxed);
}

/// A failed locator cannot authorize layout. Look only at the live callback
/// and its current short owner chain. Ledger IDs are never dereferenced.
pub(super) unsafe fn cleanup_due_unlocated(e: usize, vt: usize, b: usize) {
    if !CHECKED.load(Ordering::Acquire) { return; }
    let Ok(mut state) = OWNED.try_lock() else { return; };
    let now = Instant::now();
    let expired = |s: &Ledger, id| s.expansion.iter()
        .any(|(g, r)| *g == id && r.pending && r.expired(now));
    let due = |s: &Ledger, id| expired(s, id) || s.restore_due(id, now);
    // Ordinary remeasure windows can admit a zero callback, but are not debts.
    if !state.expansion.iter().any(|(_,r)| r.pending && r.expired(now))
        && !state.any_restore_due(now) { return; }
    unsafe {
        let row = if vt == b + STACK || vt == b + PANEL { Some(e) } else { parent(e) };
        let Some(row) = row else { return; };
        if !matches!(peek::<usize>(row), Some(t) if t == b+STACK || t == b+PANEL) { return; }
        let owner = parent(row);
        let g = owner.filter(|p| peek::<usize>(*p) == Some(b+PANEL)).and_then(|p| parent(p));
        if let Some(current) = [Some(row), owner, g].into_iter().flatten()
            .find(|id| due(&state, *id) && peek::<usize>(*id) == Some(b + STACK))
        {
            // update_live's debt/expiry branch runs before any forward analysis.
            update_live(current, b, &mut state, true);
        } else if let Some(owner) = owner {
            // Reparented row, old group not reachable: reclaim exactly the
            // currently attached row. Never use its old tag to find other members.
            let mut owners = paint_write::groups_for_row(row, &state.paint);
            for l in state.leases.iter().filter(|l| l.id.row == row) {
                if !owners.contains(&l.id.group) { owners.push(l.id.group); }
            }
            if !callback_admission::only_owed(&owners, |id| due(&state, id)) { return; }
            restore_attached_checked(row, owner, b, &mut state);
            // Stop forward negotiation even after partial recovery. Leftover
            // claims remain an explicit, bounded cleanup debt, not a pass.
            for id in owners {
                if !expired(&state, id) { continue; }
                for (tag, r) in &mut state.expansion {
                    if *tag == id && r.pending { r.pending = false; r.settled = false; }
                }
                state.reserve.retain(|(g, _)| *g != id);
                state.remeasure.finish(id, native_remeasure::Progress::End);
                let residual=state.has_claims(id);
                // A detached-row undo cannot certify the whole original group. Preserve its transaction verdict.
                if residual { state.finish_restore(id, false, true, now); }
            }
        }
    }
    REMEASURE_WAITING.store(callback_admission::listen(
        state.remeasure.any(), state.expansion.iter().any(|(_, r)| r.pending),
        state.any_restore_due(Instant::now())), Ordering::Relaxed);
}

unsafe fn arm_remeasure(group: usize, state: &mut Ledger) {
    // The live caller owns this group now. Stored integers are identity
    // tags only; zero-flag retries re-discover the group via the callback.
    if let Some(owner) = unsafe { parent(group) } {
        state.remeasure.arm(group, owner, Instant::now());
    }
}

unsafe fn update_live(group: usize, b: usize, state: &mut Ledger, cleanup_only: bool) {
    unsafe {
        // Never compute or apply a new layout in a callback that retries a prior undo.
        if state.needs_restore(group) {
            if rollback_checked(group, b, state) {
                state.log(group, Reason::ResetRemeasure, 0., 0., 0., 0);
                arm_remeasure(group, state);
            }
            return;
        }
        if let Some(req) = state.expansion.iter().find(|(id,r)| *id == group && (r.pending || r.settled))
            .map(|(_,r)| *r)
            && req.invalidated(parent(group), Instant::now())
        {
            let restored = rollback_checked(group,b,state);
            state.remeasure.finish(group,native_remeasure::Progress::End);
            state.log(group,if restored { Reason::ExpandRefused } else { Reason::CommitRejected },
                0.,req.width,0.,0);
            return;
        }
        // The restore-debt and invalidated-request branches above are
        // the only work an overdue permit may authorize. Do not fall through
        // into binding collection, new margin writes or successful settlement.
        if cleanup_only { return; }
        let mut g = Group::collect(group, b);
        let mut now = g.as_ref().and_then(|g| revision(group, g, b));
        denial_session::observe(group, b, state, now.as_ref());
        if now.is_none() && native_visible_asset::enabled()
            && (paint_write::has_leases(group, &state.paint)
                || state.expansion.iter().any(|(id,r)| *id == group && r.pending))
            && parent(group).is_some_and(|owner|
                state.remeasure.allows(group, owner, Instant::now()))
            && guarded_chain(group, b).is_some_and(|(_,_,_,ready)| !ready)
        {
            // No verified replacement yet, and this same current owner is
            // explicitly dirty within the existing write's bounded window.
            // This is not a detach. In particular don't undo the just-written
            // cap and then apply it on every subsequent clean layout.
            return;
        }
        let previous = state.revisions.iter().find(|p| p.0 == group).map(|p| &p.1);
        let mut leased = state.leases.iter().any(|l| l.id.group == group);
        let continuous = leased && !paint_write::has_leases(group, &state.paint)
            && previous.zip(now.as_ref()).zip(g.as_ref()).is_some_and(|((old, new), fresh)| {
                draw_publication(old, new)
                    && state.expansion.iter().any(|(id, r)| *id == group
                        && r.owner == new.owner && (r.settled
                            || (r.pending && r.revision_key == old.expansion_key())))
                    && may_replace_live_axis(old, new, group, &state.leases,
                        &current_axis_proofs(fresh, b))
            });
        let family_unchanged = continuous || previous.zip(now.as_ref()).is_some_and(|(a, b)| same_axis_family(a, b));
        if !family_unchanged {
            state.reserve.retain(|(g, _)| *g != group);
        }
        let paint_reset = paint_write::needs_restore(group, &state.paint, now.as_ref());
        let axis_reset_needed = !continuous && axis_reset(leased, previous, now.as_ref());
        // A different visible set can reuse the exact same physical prompt
        // slots. If we can prove every owned margin still belongs to one of
        // them, atomically replace it from its original value in analysis.
        // This avoids temporarily reverting and being left at stock until
        // the game happens to emit another 0x5913A0 callback.
        let replace_in_one_pass = axis_reset_needed && !paint_reset
            && !state.expansion.iter().any(|(id,r)| *id == group && (r.pending || r.settled))
            && !paint_write::has_leases(group, &state.paint)
            // Other groups' claims are still inspected and retired by the
            // existing reparenting guards before any call to analysis.
            && previous.zip(now.as_ref()).zip(g.as_ref()).is_some_and(|((from, to), fresh)| {
                may_replace_live_axis(from, to, group, &state.leases,
                    &current_axis_proofs(fresh, b))
            });
        if (axis_reset_needed && !replace_in_one_pass) || paint_reset {
            // Different binding, visibility or owner: restore only freshly
            // attached leases before observing a clean native layout again.
            let restored = rollback_checked(group, b, state);
            state.pending.retain(|p| p.0 != group);
            leased = state.leases.iter().any(|l| l.id.group == group);
            if restored && !leased && !paint_write::has_leases(group, &state.paint) {
                state.revisions.retain(|p| p.0 != group);
                state.log(group, Reason::ResetRemeasure, 0., 0., 0., 0);
                arm_remeasure(group, state);
                // Actual native margin restores set dirty bits (0x66a450,
                // 0x66a390). Never consume the pre-restore measurement.
                // A reset that only retired metadata may already be clean.
                if guarded_chain(group, b).is_none_or(|(_, _, _, ready)| !ready) {
                    return;
                }
                g = Group::collect(group, b);
                now = g.as_ref().and_then(|g| revision(group, g, b));
            } else {
                state.log(group, Reason::CommitRejected, 0., 0., 0., 0);
                state.remeasure.finish(group, native_remeasure::Progress::End);
                return;
            }
        }
        // A physically attached row may move to a *different* group. End
        // its old lease first even when the destination has no leases.
        let attached = current_children(group, b);
        let reparented: Vec<_> = attached
            .iter().copied()
            .filter(|&(row, _)| {
                state
                    .leases
                    .iter()
                    .any(|l| l.id.row == row && l.id.group != group)
            })
            .collect();
        for (row, _) in attached {
            if paint_write::needs_row_restore(group,row,&state.paint) {
                let old = paint_write::groups_for_row(row, &state.paint);
                let r=paint_write::restore_row(group,row,b,&mut state.paint);
                let left = paint_write::groups_for_row(row, &state.paint);
                let tx = matches!(r, paint_write::Outcome::Restored | paint_write::Outcome::Unchanged);
                let mut clean = tx;
                for id in old.into_iter().filter(|&id| id != group) {
                    clean &= state.finish_restore(id, tx, left.contains(&id), Instant::now());
                }
                if clean { arm_remeasure(group, state); }
                else { state.log(group, Reason::CommitRejected, 0., 0., 0., 0); }
                if RETIRE_LOGS.load(Ordering::Relaxed)<80 && RETIRE_LOGS.fetch_add(1,Ordering::Relaxed)<80 {
                    tracing::info!(?r,"VISIBLE_AUTO reparented row retired before measuring destination");
                }
                return;
            }
        }

        if !reparented.is_empty() {
            // Store row/group identity only. Probe current ancestry again inside restore_members.
            let old: Vec<_> = state.leases.iter().filter(|l| l.id.group != group
                && reparented.iter().any(|(row, _)| l.id.row == *row))
                .map(|l| (l.id.group,l.id.row)).collect();
            let tx = restore_members(&reparented, b, state);
            let mut ok = tx;
            for (id, row) in old {
                let left = state.leases.iter().any(|l| l.id.group == id && l.id.row == row);
                ok &= state.finish_restore(id, tx, left, Instant::now());
            }
            if ok { arm_remeasure(group, state); }
            state.log(
                group,
                if ok {
                    Reason::ResetRemeasure
                } else {
                    Reason::CommitRejected
                },
                0.,
                0.,
                0.,
                0,
            );
            return;
        }
        let r = if state.poisoned.contains(&group) {
            Err((Reason::CommitRejected, 0., 0., 0., 0))
        } else if !key_icons_on() {
            Err((Reason::Controller, 0., 0., 0., 0))
        } else if let (Some(g), Some(rev)) = (&g, &now) {
            analysis(group, g, b, state, rev, continuous)
        } else {
            Err((Reason::BindingChanged, 0., 0., 0., 0))
        };
        let progress = match &r {
            Ok(Reason::Arranging) | Err((Reason::PendingMeasure | Reason::BindingChanged, ..)) => {
                native_remeasure::Progress::Wait
            }
            _ => native_remeasure::Progress::End,
        };
        state.remeasure.finish(group, progress);
        if let Err((mut reason, natural, width, offer, n)) = r {
            // Wait only while the same claims are attached to the same
            // published group. A changed binding never takes this path.
            if reason == Reason::PendingMeasure && leased {
                let now = Instant::now();
                let since = state.pending.iter().find(|p| p.0 == group).map(|p| p.1);
                if since.is_some_and(|t| now.duration_since(t) > Duration::from_millis(350)) {
                    reason = Reason::PendingExpired;
                    state.remeasure.finish(group, native_remeasure::Progress::End);
                } else if since.is_none() && state.pending.len() < 96 {
                    state.pending.push((group, now));
                }
            }
            if reason != Reason::PendingMeasure {
                state.pending.retain(|p| p.0 != group);
                state.reserve.retain(|(g, _)| *g != group);
                if !rollback_checked(group, b, state) {
                    reason = Reason::CommitRejected;
                }
            }
            state.log(group, reason, natural, width, offer, n);
        } else {
            state.pending.retain(|p| p.0 != group);
            if let Some(rev) = now {
                // Record even on the first Arranging callback, not just
                // after projection. Every lease belongs to this revision.
                state.revisions.retain(|p| p.0 != group);
                if state.leases.iter().any(|l| l.id.group == group)
                    || state.reserve.iter().any(|(g, _)| *g == group) {
                    state.revisions.push((group, rev));
                }
            }
        }
        state
            .revisions
            .retain(|(g, _)| state.leases.iter().any(|l| l.id.group == *g)
                || state.reserve.iter().any(|(k, _)| *k == *g));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_successful_empty_restore_batch_never_hides_a_live_margin() {
        let now = Instant::now();
        let mut state = Ledger::default();
        let id = Id { group: 7, row: 11, icon: 12, label: 13, side: RIGHT };
        state.leases.push(Lease { id, stamp: Stamp { params: 14, name: 15 }, original: 0., written: 42. });
        // Empty plan: no game objects or native writes are touched in this test.
        assert!(unsafe { commit(&[], 0, &mut state, || true) });
        assert!(!state.finish_restore(7, true, state.has_claims(7), now));
        assert_eq!(state.last.last(), Some(&(7, Reason::CommitRejected)));
        assert!(state.restore_due(7, now));
        assert!(!state.restore_due(8, now));
        assert!(state.needs_restore(7));
        let deadline = now + Duration::from_millis(350);
        assert!(!state.finish_restore(7, false, true, now + Duration::from_millis(340)));
        assert!(!state.any_restore_due(deadline), "retry failures cannot extend the zero-callback window");
        assert!(state.needs_restore(7), "later native work stays cleanup-only even without a zero callback");
        state.leases.clear();
        assert!(state.finish_restore(7, true, state.has_claims(7), deadline));
        assert!(state.restore_debt.is_empty());
    }

    #[test]
    fn paint_residual_is_not_a_successful_restore_or_a_new_native_layout() {
        let mut state = Ledger::default();
        let now = Instant::now();
        paint_write::seed_restore_fixture(&mut state.paint,17,29);
        assert_eq!(paint_write::groups_for_row(29,&state.paint), vec![17]);
        assert!(state.leases.is_empty());
        assert!(!state.finish_restore(17, true, state.has_claims(17), now));
        assert!(state.needs_restore(17));
        assert_eq!(state.last.last(), Some(&(17, Reason::CommitRejected)));
        assert!(!state.finish_restore(17, false, false, now));
        state.paint = Default::default();
        assert!(state.finish_restore(17, true, state.has_claims(17), now));
        assert!(!state.any_restore_due(now));
    }

    #[test]
    fn publication_preserves_measured_axis_only_for_the_same_single_draw() {
        let make = || Revision { owner: 8, members: (1..=4).map(|row| Binding {
            id: Id { group: 9, row, icon: row+5, label: row+10, side: RIGHT },
            owner: 9, stamp: Stamp { params: row, name: 1 },
            icon: vec![row as u8], text: Some(vec![row as u8]), text_source: None,
            text_resource: (0, 0), icon_style: [0; 3],
            measured: [129f32, 240.7, 0., 104.].map(f32::to_bits),
        }).collect() };
        let mut prev = make();
        let mut next = make();
        for i in [2, 3, 1, 0] {
            next.members[i].icon_style = [0, 1, (if i == 2 {108f32} else {64f32}).to_bits()];
            assert!(axis_reset(true, Some(&prev), Some(&next)));
            assert!(draw_publication(&prev, &next));
            assert!(!draw_publication(&next, &prev));
            prev.members[i].icon_style = next.members[i].icon_style;
        }
        for case in 0..11 {
            let mut cur = make();
            let m = &mut cur.members[0];
            m.icon_style = [0, 1, 108f32.to_bits()];
            match case {
                0 => m.icon.push(3),
                1 => m.stamp.name += 1,
                2 => m.owner += 1,
                3 => m.measured[0] += 1,
                4 => m.text = None,
                5 => m.icon_style[1] = 2,
                6 => m.icon_style[0] ^= 2,
                7 => m.icon_style[2] = f32::NAN.to_bits(),
                8 => cur.owner += 1,
                9 => cur.members.truncate(3),
                _ => m.id.side = LEFT,
            }
            assert!(!draw_publication(&make(), &cur));
        }
    }

    #[test]
    fn replacement_reuses_only_current_stamp_owners_and_our_live_margin() {
        fn binding(row: usize, who: usize, token: u8) -> Binding {
            Binding {
                id: Id { group: 50, row, icon: row+100, label: row+200, side: RIGHT },
                owner: who, stamp: Stamp { params: row+500, name: row as u32 },
                icon: vec![token], text: Some(vec![token]), text_source: None,
                text_resource: (0, 0), icon_style: [0, 1, 0], measured: [0; 4],
            }
        }
        // Reprinted 4 rows use the same physical row slots; the old
        // fifth slot is hidden, but still a currently proven child.
        let previous = Revision { owner: 80,
            members: (1..=5).map(|i| binding(i, 50, 11)).collect() };
        let mut current = Revision { owner: 80,
            members: (1..=4).map(|i| binding(i, 50, 44)).collect() };
        let leases: Vec<_> = previous.members.iter().map(|m| {
            Lease { id: m.id, stamp: m.stamp, original: 0., written: 38. }
        }).collect();
        let mut actual: Vec<_> = previous.members.iter().map(|m| {
            CurrentLeaseProof { id: m.id, owner: m.owner, stamp: m.stamp, live_margin: 38. }
        }).collect();
        assert!(axis_reset(true, Some(&previous), Some(&current)), "P5 would revert first");
        assert!(may_replace_live_axis(&previous, &current, 50, &leases, &actual),
            "can replace then verify transactionally from originals without a second callback");
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual[..4]),
            "unobserved old physical margin must not be dropped");
        actual.push(actual[4]);
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual),
            "two proofs for one old margin are ambiguous");
        actual.pop();
        actual[4].live_margin = 37.;
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual));
        actual[4].live_margin = 38.;
        actual[4].stamp.params += 1;
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual));
        actual[4].stamp.params -= 1;
        actual[4].owner += 1;
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual));
        actual[4].owner -= 1;
        current.owner += 1;
        assert!(!may_replace_live_axis(&previous, &current, 50, &leases, &actual));
    }

    #[test]
    fn visible_clip_intersects_before_projecting_nonuniform_scale() {
        let parent = Rect { left: 20., top: 30., right: 100., bottom: 90. };
        let safe = Rect { left: 50., top: 10., right: 120., bottom: 75. };
        for [sx, sy] in [[1., 1.], [1.25, 0.75], [0.5, 2.0]] {
            let out = renderer_clip(parent, safe, [sx, sy]).unwrap();
            assert_eq!([out.left,out.right,out.top,out.bottom], [50.*sx,100.*sx,30.*sy,75.*sy]);
        }
        assert!(renderer_clip(parent, safe, [0., 1.]).is_none());
        assert!(renderer_clip(parent, Rect { left: 110., ..safe }, [1., 1.]).is_none());
    }

    #[test]
    fn commit_preflights_every_member_and_rolls_back_first_on_second_failure() {
        use std::cell::Cell;
        let c = |row| Change {
            id: Id {
                row,
                ..Id::default()
            },
            owner: 0,
            stamp: Stamp { params: 0, name: 0 },
            cleanup: false,
            original: 0.,
            before: 0.,
            after: 38.,
        };
        let cells = Cell::new([0., 0.]);
        let set = |ch: Change, v| {
            if ch.id.row == 1 && v > 0.0 {
                return false;
            }
            let mut values = cells.get();
            values[ch.id.row] = v;
            cells.set(values);
            true
        };
        assert_eq!(
            transact(&[c(0), c(1)], |ch| ch.id.row == 0, set),
            Commit::Rejected
        );
        assert_eq!(cells.get(), [0., 0.]);
        assert_eq!(transact(&[c(0), c(1)], |_| true, set), Commit::Rejected);
        assert_eq!(cells.get(), [0., 0.]);
        assert_eq!(transact(&[c(0)], |_| true, set), Commit::All);
        assert_eq!(cells.get(), [38., 0.]);
    }

    #[test]
    fn lost_pair_or_reparented_row_still_has_live_cleanup() {
        // Own test buffers (not a running title). Build a valid current
        // parent-list path even though the row has lost its two-child pair.
        fn u64at(buf: &mut [u8], at: usize, v: usize) {
            buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        fn u32at(buf: &mut [u8], at: usize, v: u32) {
            buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let b = 0x1_4000_0000usize;
        let mut group = Box::new([0u8; 0x208]);
        let mut row = Box::new([0u8; 0x208]);
        let mut params = Box::new([0u8; 0x28]);
        let group_addr = group.as_ptr() as usize;
        let row_addr = row.as_ptr() as usize;
        let params_addr = params.as_ptr() as usize;
        let list = [row_addr];
        u64at(&mut *group, 0, b + STACK);
        u32at(&mut *group, 0x16c, 1);
        u64at(&mut *group, 0x170, list.as_ptr() as usize);
        u64at(&mut *row, 0, b + STACK);
        u64at(&mut *row, 0x70, group_addr);
        u32at(&mut *row, 0x16c, 3);
        u64at(&mut *params, 0, b + PARAMS);
        u64at(&mut *row, 0xe8, params_addr);
        u32at(&mut *row, 0x134, 0x1234);
        u32at(&mut *row, 0x38, 38.0_f32.to_bits());
        let id = Id {
            group: 42,
            row: row_addr,
            side: RIGHT,
            ..Id::default()
        };
        let mut ledger = Ledger {
            leases: vec![Lease {
                id,
                stamp: Stamp {
                    params: params_addr,
                    name: 0x1234,
                },
                original: 0.,
                written: 38.,
            }],
            ..Ledger::default()
        };
        // Compaction modifies +0x130; the authoring params are unchanged.
        u32at(&mut *row, 0x130, 100);
        let found = unsafe { current_children(group_addr, b) };
        assert_eq!(found, vec![(row_addr, group_addr)]);
        let changes = unsafe { restoration_plan(&found, b, &mut ledger) };
        assert_eq!(changes.len(), 1);
        assert_eq!(
            (
                changes[0].owner,
                changes[0].before,
                changes[0].after,
                changes[0].cleanup
            ),
            (group_addr, 38., 0., true)
        );
        // If the native style replaced the value, never restore over it.
        u32at(&mut *row, 0x38, 1.0_f32.to_bits());
        assert!(unsafe { restoration_plan(&found, b, &mut ledger) }.is_empty());
        assert!(ledger.leases.is_empty());
        std::hint::black_box((&group, &row, &params, &list));
    }

    #[test]
    fn native_slot_reuse_and_hidden_rows_retire_the_entire_previous_revision() {
        fn row(row: usize, icon: &[u8], title: &[u8]) -> Binding {
            Binding {
                id: Id {
                    group: 21,
                    row,
                    side: RIGHT,
                    ..Id::default()
                },
                owner: 21,
                stamp: Stamp {
                    params: 11,
                    name: 7,
                },
                icon: icon.to_vec(),
                text: Some(title.to_vec()),
                text_source: None,
                text_resource: (0, 0),
                icon_style: [0, 1, 64], measured: [0; 4],
            }
        }
        let water = Revision {
            owner: 20,
            members: vec![row(1, b"Ctrl", b"Dive"), row(2, b"Space", b"Surface")],
        };
        let hide = Revision {
            owner: 20,
            members: vec![row(1, b"Ctrl", b"Dive")],
        };
        let ball = Revision {
            owner: 20,
            members: vec![row(1, b"LMB", b"Shoot"), row(2, b"RMB", b"Aim")],
        };
        let same_key = Revision {
            owner: 20,
            members: vec![row(1, b"Ctrl", b"Alt"), row(2, b"Space", b"Surface")],
        };
        for next in [&hide, &ball, &same_key] {
            assert!(requires_reset(true, Some(&water), Some(next)));
        }
        assert!(requires_reset(true, Some(&water), None));
        assert!(requires_reset(true, None, Some(&ball)));
        assert!(!requires_reset(true, Some(&water), Some(&water)));
        assert!(!requires_reset(false, Some(&water), Some(&ball)));
        assert!(axis_reset(true, Some(&water), Some(&hide)));
        assert!(axis_reset(true, Some(&water), Some(&ball)));
        assert!(axis_reset(true, Some(&water), None));
        assert!(!axis_reset(true, Some(&water), Some(&same_key)));
        assert!(!axis_reset(false, Some(&water), Some(&ball)));

    }

    #[test]
    fn final_projection_must_match_each_child_not_just_the_row() {
        let right = Rect {
            left: 100.,
            right: 155.,
            top: 30.,
            bottom: 45.,
        };
        assert!(same_edges(Some([100.02, 155.04]), right));
        assert!(!same_edges(Some([100.00, 152.]), right));
        assert!(!same_edges(Some([62., 117.]), right));
        assert!(!same_edges(None, right));
    }

    #[test]
    fn exposed_margin_is_outside_not_text_gutter() {
        for (side, offset) in [(LEFT, 0x30), (RIGHT, 0x38)] {
            assert_eq!(
                margin_at(Id {
                    row: 0x2000,
                    side,
                    ..Id::default()
                }),
                0x2000 + offset
            );
        }
    }
}
