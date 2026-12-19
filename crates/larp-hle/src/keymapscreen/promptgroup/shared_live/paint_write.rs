//! Optional, separately leased X correction for two native paint children.
//! Only their left/right margins change. The net layout width stays stock.
use super::{Binding, DIRTY, Id, Revision, Stamp, clean, current_children, live_attachment, stamp};
use super::{
    HORIZONTAL, INVALIDATE_ARRANGE, INVALIDATE_MEASURE, INVALIDATE_PARENT, InvalidateParentFn,
    InvalidateSelfFn, LIMIT_CHAIN, STACK, TEXT, UI_ICON_VTABLE, children, parent, peek, stack,
    visible,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const LIMIT_GROUPS: usize = 32;
const LIMIT_ROWS: usize = 12;
const MAX_SHIFT: f32 = 64.;
const MAX_MARGIN: f32 = 256.;
const CHECK: &[(usize, &[u8])] = &[
    (
        0x0059_1775,
        &[
            0x83, 0x79, 0x1c, 0x00, 0x74, 0x01, 0xc3, 0xc7, 0x02, 0, 0, 0, 0, 0xeb, 0xf7,
        ],
    ),
    (0x0530_ec4d, &[0xc5, 0xba, 0x58, 0x16, 0xeb, 0x8b]),
    (0x0530_ec80, &[0xc5, 0xfa, 0x59, 0xc1, 0xc3]),
    (
        0x007b_cd8a,
        &[
            0xc5, 0xfa, 0x10, 0x41, 0x30, 0x48, 0x89, 0xce, 0xc5, 0xf8, 0x28, 0xf1, 0xe8, 0xe5,
            0x1e, 0xb5,
        ],
    ),
    (
        0x007b_cda8,
        &[0xe8, 0xd3, 0x1e, 0xb5, 0x04, 0xc5, 0xfa, 0x58, 0xc7],
    ),
    (
        0x00b4_6613,
        &[
            0xe8, 0x08, 0x82, 0xb8, 0xff, 0x4c, 0x89, 0xf1, 0xc5, 0x78, 0x29, 0xc1,
        ],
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
static VERIFIED_BASE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn configure(b: usize) -> bool {
    let ok = b != 0
        && unsafe {
            peek::<usize>(b + STACK + 0x110) == Some(b + 0x0059_1740)
                && peek::<usize>(b + STACK + 0x138) == Some(b + 0x00b4_5a20)
                && [UI_ICON_VTABLE, TEXT]
                    .into_iter()
                    .all(|vt| peek::<usize>(b + vt + 0xf0) == Some(b + 0x00b4_5720))
                && CHECK.iter().all(|(rva, sig)| {
                    let mut bytes = [0; 16];
                    crate::memcheck::read_bytes(b + rva, &mut bytes[..sig.len()])
                        && bytes[..sig.len()] == **sig
                })
        };
    VERIFIED_BASE.store(if ok { b } else { 0 }, Ordering::Release);
    ok
}

fn ready(b: usize) -> bool {
    b != 0 && VERIFIED_BASE.load(Ordering::Acquire) == b
}

#[derive(Clone, Copy)]
pub(super) struct Proposal {
    pub(super) id: Id,
    /// Translation from stock when the effective X scale is 1, not an
    /// increment to a previous correction. The caller proves all geometry.
    pub(super) icon_dx: f32,
    pub(super) label_dx: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Unchanged,
    Applied,
    Restored,
    Rejected,
    /// At least one possibly still owned field cannot be resolved by the
    /// current live tree. Never regard an unknown predecessor as stock.
    Blocked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Physical {
    group: usize,
    owner: usize,
    row: usize,
    stamp: Stamp,
    widget: usize,
    class: usize,
    name: u32,
    params: usize,
}

#[derive(Clone, Copy)]
struct Lease {
    key: Physical,
    stock: [f32; 2],
    owned: [Option<f32>; 2],
}
struct Batch {
    group: usize,
    revision: Revision,
    leases: Vec<Lease>,
    blocked: bool,
}
#[derive(Default)]
pub(super) struct State {
    batches: Vec<Batch>,
}
pub(super) fn any(state: &State) -> bool {
    !state.batches.is_empty()
}
pub(super) fn has_leases(group: usize, state: &State) -> bool {
    state.batches.iter().any(|s| s.group == group)
}
pub(super) fn needs_restore(group: usize, state: &State, current: Option<&Revision>) -> bool {
    state
        .batches
        .iter()
        .any(|s| s.group == group && (s.blocked || !current.is_some_and(|now| {
            if super::native_visible_asset::enabled() {
                // The cap-only adjustment is independent of label content.
                // Full current Binding is still required when committing.
                super::same_axis_family(&s.revision, now)
            } else {
                now == &s.revision
            }
        })))
}
/// Measured delta only when all owned entries still contain their exact
/// values in this freshly located row. Some([0,0]) is verified stock for
/// this extension; None means ambiguous ownership, not permission to write.
pub(super) unsafe fn current_delta(state: &State, id: Id) -> Option<[f32; 2]> {
    let b = VERIFIED_BASE.load(Ordering::Acquire);
    if b == 0 || needs_row_restore(id.group, id.row, state) {
        return None;
    }
    let Some(batch) = state.batches.iter().find(|s| s.group == id.group) else {
        return Some([0.; 2]);
    };
    if batch.blocked {
        return None;
    }
    let mut out = [0.; 2];
    for (i, w) in [id.icon, id.label].into_iter().enumerate() {
        for l in batch.leases.iter().filter(|l| l.key.widget == w) {
            if l.key.row != id.row || !unsafe { live(l.key, b) } {
                return None;
            }
            for part in 0..2 {
                let Some(written) = l.owned[part] else {
                    continue;
                };
                if !unsafe { value(l.key, part) }.is_some_and(|v| same(v, written)) {
                    return None;
                }
            }
            out[i] = l.owned[0].map_or(0., |x| x - l.stock[0]);
        }
    }
    Some(out)
}
/// Identity tags from the ledger, never a source of dereference authority.
#[cfg(test)]
pub(super) fn seed_restore_fixture(state: &mut State, group: usize, row: usize) {
    let key = Physical { group, owner: group, row, stamp: Stamp { params: 1, name: 2 },
        widget: 3, class: 4, name: 5, params: 6 };
    state.batches.push(Batch { group, revision: Revision { owner: group, members: Vec::new() },
        leases: vec![Lease { key, stock: [0.; 2], owned: [Some(1.), None] }], blocked: true });
}
pub(super) fn groups_for_row(row: usize, state: &State) -> Vec<usize> {
    state.batches.iter().filter(|batch| batch.leases.iter().any(|l| l.key.row == row))
        .map(|batch| batch.group).collect()
}
pub(super) fn needs_row_restore(group: usize, row: usize, state: &State) -> bool {
    state
        .batches
        .iter()
        .any(|s| s.group != group && s.leases.iter().any(|l| l.key.row == row))
}

fn copy_revision(rev: &Revision) -> Revision {
    Revision {
        owner: rev.owner,
        members: rev
            .members
            .iter()
            .map(|m| Binding {
                id: m.id,
                owner: m.owner,
                stamp: m.stamp,
                icon: m.icon.clone(),
                text: m.text.clone(),
                text_source: m.text_source.clone(),
                text_resource: m.text_resource,
                icon_style: m.icon_style,
                measured: m.measured,
            })
            .collect(),
    }
}
fn same(x: f32, y: f32) -> bool {
    x.to_bits() == y.to_bits()
}
fn compensated(stock: [f32; 2], dx: f32) -> Option<[f32; 2]> {
    if !dx.is_finite()
        || dx.abs() > MAX_SHIFT
        || stock.iter().any(|x| !x.is_finite() || x.abs() > MAX_MARGIN)
    {
        return None;
    }
    if dx == 0. {
        return Some(stock);
    }
    let out = [stock[0] + dx, stock[1] - dx];
    // The engine measures sum(L*1, R*1). No residual budget, even at
    // an exact width limit. Check that both independently rounded shifts
    // still represent the requested translation.
    (out.iter().all(|x| x.is_finite() && x.abs() <= MAX_MARGIN)
        && (out[0] + out[1]) == (stock[0] + stock[1])
        && ((out[0] - stock[0]) - dx).abs() <= 0.001
        && ((stock[1] - out[1]) - dx).abs() <= 0.001)
        .then_some(out)
}

unsafe fn locate_live(
    group: usize,
    row: usize,
    owner: usize,
    widget: usize,
    class: usize,
    b: usize,
) -> Option<Physical> {
    // Verify the current child list before ever dereferencing the requested
    // widget; it may be a comparison against a historical lease.
    unsafe {
        if (group != 0
            && (peek::<usize>(group)? != b + STACK || (owner != group && parent(owner)? != group)))
            || !live_attachment(row, owner, b)
        {
            return None;
        }
        if group != 0 && owner != group {
            let (ptr, n) = children(group)?;
            if !(0..n).any(|i| peek::<usize>(ptr + 8 * i) == Some(owner)) {
                return None;
            }
        }
        let (ptr, n) = children(row)?;
        if !(0..n).any(|i| peek::<usize>(ptr + 8 * i) == Some(widget))
            || peek::<usize>(widget)? != b + class
            || parent(widget)? != row
        {
            return None;
        }
        Some(Physical {
            group,
            owner,
            row,
            stamp: stamp(row, b)?,
            widget,
            class,
            name: peek::<u32>(widget + 0x134)?,
            params: peek::<usize>(widget + 0xe8)?,
        })
    }
}
unsafe fn live(key: Physical, b: usize) -> bool {
    unsafe { locate_live(key.group, key.row, key.owner, key.widget, key.class, b) == Some(key) }
}
unsafe fn unit_clean_chain(mut at: usize) -> bool {
    let mut seen = [0; LIMIT_CHAIN];
    unsafe {
        for i in 0..LIMIT_CHAIN {
            if at == 0
                || seen[..i].contains(&at)
                || peek::<[f32; 2]>(at + 0x108) != Some([1., 1.])
                || !matches!(peek::<u32>(at + 0x68), Some(0 | 1))
                || !clean(at)
            {
                return false;
            }
            seen[i] = at;
            let Some(next) = peek::<usize>(at + 0x70) else {
                return false;
            };
            if next == 0 {
                return true;
            }
            at = next;
        }
    }
    false
}
unsafe fn forward_row(m: &Binding, b: usize) -> bool {
    let id = m.id;
    unsafe {
        let Some((axis, _, rev)) = stack(id.row, b) else {
            return false;
        };
        if axis != HORIZONTAL
            || rev
            || !live_attachment(id.row, m.owner, b)
            || !unit_clean_chain(id.row)
        {
            return false;
        }
        let Some((list, 2)) = children(id.row) else {
            return false;
        };
        if !matches!(id.side, super::LEFT | super::RIGHT) { return false; }
        let pair = if m.icon_style[0] & 2 != 0 {
            [id.icon, id.label]
        } else {
            [id.label, id.icon]
        };
        peek::<[usize; 2]>(list) == Some(pair)
            && visible(id.row) == Some(true)
            && pair.into_iter().all(|at| {
                parent(at) == Some(id.row)
                    && visible(at) == Some(true)
                    && peek::<[f32; 2]>(at + 0x108) == Some([1., 1.])
                    && peek::<u32>(at + 0x148).is_some_and(|bits| bits & DIRTY == 0)
            })
    }
}

fn field_at(key: Physical, part: usize) -> usize {
    key.widget + [0x30, 0x38][part]
}
unsafe fn value(key: Physical, part: usize) -> Option<f32> {
    unsafe { peek::<f32>(field_at(key, part)) }
}
#[derive(Clone, Copy)]
struct Field {
    key: Physical,
    part: usize,
    stock: [f32; 2],
    before: f32,
    after: f32,
}
enum Written {
    All,
    CleanReject,
    Partial(Vec<Field>),
}
/// No title callbacks while a row or even one pair can still be half written.
/// The validator is for a *new* adjustment only; physical identity and
/// exact bits are the entire admission check for restoration/rollback.
unsafe fn write_fields(xs: &[Field], b: usize, forward: impl Fn() -> bool) -> Written {
    run_fields(
        xs,
        forward,
        |f| unsafe { live(f.key, b).then(|| value(f.key, f.part)).flatten() },
        |f, v| unsafe { crate::memcheck::write(field_at(f.key, f.part), v) },
        |f| unsafe { crate::memcheck::writable(field_at(f.key, f.part), 4) },
    )
}

fn run_fields(
    xs: &[Field],
    forward: impl Fn() -> bool,
    read: impl Fn(Field) -> Option<f32>,
    write: impl Fn(Field, f32) -> bool,
    writable: impl Fn(Field) -> bool,
) -> Written {
    let check = |f: Field, expected: f32| read(f).is_some_and(|x| same(x, expected));
    if !forward() || !xs.iter().all(|&f| check(f, f.before) && writable(f)) {
        return Written::CleanReject;
    }
    let mut written = Vec::with_capacity(xs.len());
    for &f in xs {
        if forward() && check(f, f.before) {
            if write(f, f.after) {
                written.push(f);
                continue;
            }
            // If a guarded copy reported failure yet the complete value
            // landed, include it. No unrecognized bit pattern is ours.
            if check(f, f.after) {
                written.push(f);
            }
        }
        return rollback_fields(written, &read, &write);
    }
    if !forward() || !xs.iter().all(|&f| check(f, f.after)) {
        return rollback_fields(written, &read, &write);
    }
    Written::All
}
fn rollback_fields(
    mut fields: Vec<Field>,
    read: &impl Fn(Field) -> Option<f32>,
    write: &impl Fn(Field, f32) -> bool,
) -> Written {
    let mut left = Vec::new();
    for f in fields.drain(..).rev() {
        match read(f) {
            Some(v) if same(v, f.after) => {
                if write(f, f.before) {
                    continue;
                }
            }
            Some(_) => continue, // external takeover, do not touch
            None => {}
        }
        left.push(f);
    }
    if left.is_empty() {
        Written::CleanReject
    } else {
        Written::Partial(left)
    }
}

unsafe fn invalidate(xs: &[Field], b: usize) {
    unsafe {
        for (i, f) in xs.iter().enumerate() {
            if xs[..i].iter().any(|p| p.key == f.key) || !live(f.key, b) {
                continue;
            }
            std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_MEASURE)(f.key.widget);
            if !live(f.key, b) {
                continue;
            }
            std::mem::transmute::<usize, InvalidateSelfFn>(b + INVALIDATE_ARRANGE)(f.key.widget);
            if !live(f.key, b) {
                continue;
            }
            std::mem::transmute::<usize, InvalidateParentFn>(b + INVALIDATE_PARENT)(
                f.key.row,
                f.key.widget,
            );
        }
    }
}
fn record(batch: &mut Batch, xs: &[Field]) {
    for &f in xs {
        let at = batch.leases.iter().position(|l| l.key == f.key);
        let ix = at.unwrap_or_else(|| {
            batch.leases.push(Lease {
                key: f.key,
                stock: f.stock,
                owned: [None; 2],
            });
            batch.leases.len() - 1
        });
        batch.leases[ix].owned[f.part] = (!same(f.after, f.stock[f.part])).then_some(f.after);
    }
    batch
        .leases
        .retain(|l| l.owned.into_iter().any(|v| v.is_some()));
}

/// Only call under the outer shared ledger checkout, with this exact group,
/// revision, clip, clean placement and current child set proved by caller.
/// `still_current` must validate scope/device/revision, not depend on old
/// margin bits that we are deliberately replacing.
pub(super) unsafe fn apply(
    group: usize,
    b: usize,
    state: &mut State,
    revision: &Revision,
    proposals: &[Proposal],
    still_current: impl Fn() -> bool,
) -> Outcome {
    if group == 0 || !ready(b) || proposals.len() > LIMIT_ROWS {
        return Outcome::Rejected;
    }
    if needs_restore(group, state, Some(revision)) {
        return unsafe { restore(group, b, state) };
    }
    let prior = state.batches.iter().position(|s| s.group == group);
    if prior.is_none() && state.batches.len() >= LIMIT_GROUPS {
        return Outcome::Blocked;
    }
    if let Some(i) = prior
        && state.batches[i]
            .leases
            .iter()
            .any(|l| !proposals.iter().any(|p| p.id.row == l.key.row))
    {
        return unsafe { restore(group, b, state) };
    }
    let mut xs = Vec::new();
    let mut keys = Vec::new();
    for p in proposals {
        let id = p.id;
        let Some(m) = revision.members.iter().find(|m| m.id == id) else {
            return Outcome::Rejected;
        };
        if id.group != group
            || !unsafe { forward_row(m, b) }
            || unsafe { stamp(id.row, b) } != Some(m.stamp)
        {
            return Outcome::Rejected;
        }
        for (widget, class, dx) in [
            (id.icon, UI_ICON_VTABLE, p.icon_dx),
            (id.label, TEXT, p.label_dx),
        ] {
            let Some(key) = (unsafe { locate_live(group, id.row, m.owner, widget, class, b) })
            else {
                return Outcome::Rejected;
            };
            if keys.contains(&key) {
                return Outcome::Rejected;
            }
            keys.push(key);
            if state.batches.iter().enumerate().any(|(i, prev)| {
                Some(i) != prior && prev.leases.iter().any(|l| l.key.widget == widget)
            }) {
                return Outcome::Blocked;
            }
            let prev = prior
                .and_then(|i| state.batches[i].leases.iter().find(|l| l.key == key))
                .copied();
            if prior.is_some_and(|i| {
                state.batches[i]
                    .leases
                    .iter()
                    .any(|l| l.key.widget == widget && l.key != key)
            }) {
                return unsafe { restore(group, b, state) };
            }
            let (Some(l), Some(r)) = (unsafe { value(key, 0) }, unsafe { value(key, 1) }) else {
                return Outcome::Rejected;
            };
            let current = [l, r];
            if prev.is_some_and(|s| {
                s.owned
                    .iter()
                    .enumerate()
                    .any(|(i, v)| v.is_some_and(|x| !same(x, current[i])))
            }) {
                return unsafe { restore(group, b, state) };
            }
            let stock = [0, 1].map(|i| {
                prev.and_then(|s| s.owned[i].map(|_| s.stock[i]))
                    .unwrap_or(current[i])
            });
            let Some(after) = compensated(stock, dx) else {
                return Outcome::Rejected;
            };
            for i in 0..2 {
                if !same(current[i], after[i]) {
                    xs.push(Field {
                        key,
                        part: i,
                        stock,
                        before: current[i],
                        after: after[i],
                    });
                }
            }
        }
    }
    if xs.is_empty() {
        return Outcome::Unchanged;
    }
    // The writer repeats identity, expected field bits, scale, attachment
    // and clean layout for every write; no invalidation has started yet.
    let forward = || {
        still_current()
            && proposals.iter().all(|p| {
                revision
                    .members
                    .iter()
                    .find(|m| m.id == p.id)
                    .is_some_and(|m| unsafe { forward_row(m, b) })
            })
    };
    let (kept, blocked) = match unsafe { write_fields(&xs, b, forward) } {
        Written::All => (xs, false),
        Written::CleanReject => return Outcome::Rejected,
        Written::Partial(actual) => (actual, true),
    };
    let ix = prior.unwrap_or_else(|| {
        state.batches.push(Batch {
            group,
            revision: copy_revision(revision),
            leases: vec![],
            blocked: false,
        });
        state.batches.len() - 1
    });
    state.batches[ix].blocked = blocked;
    record(&mut state.batches[ix], &kept);
    if state.batches[ix].leases.is_empty() {
        state.batches.swap_remove(ix);
    }
    unsafe { invalidate(&kept, b) };
    if blocked {
        Outcome::Blocked
    } else {
        Outcome::Applied
    }
}

/// Restore after deactivation, changed binding, lost column, or reset.
/// Only rows re-enumerated from this current tree may authorize writes.
/// Hidden-but-still-attached native rows are allowed on the undo path.
pub(super) unsafe fn restore(group: usize, b: usize, state: &mut State) -> Outcome {
    let Some(ix) = state.batches.iter().position(|s| s.group == group) else {
        return Outcome::Unchanged;
    };
    if !ready(b) {
        return Outcome::Blocked;
    }
    let current = unsafe { current_children(group, b) };
    let batch = &mut state.batches[ix];
    let mut fields = Vec::new();
    for l in &mut batch.leases {
        if !current.contains(&(l.key.row, l.key.owner)) || !unsafe { live(l.key, b) } {
            continue;
        }
        for i in 0..2 {
            let Some(ours) = l.owned[i] else {
                continue;
            };
            let Some(now) = (unsafe { value(l.key, i) }) else {
                continue;
            };
            if same(now, ours) {
                fields.push(Field {
                    key: l.key,
                    part: i,
                    stock: l.stock,
                    before: ours,
                    after: l.stock[i],
                });
            } else {
                l.owned[i] = None; // native/other writer; not ours to restore
            }
        }
    }
    let kept = match unsafe { write_fields(&fields, b, || true) } {
        Written::All => fields,
        Written::Partial(actual) => actual,
        Written::CleanReject => Vec::new(),
    };
    record(batch, &kept);
    let blocked = !batch.leases.is_empty();
    batch.blocked = blocked;
    if !blocked {
        state.batches.swap_remove(ix);
    }
    unsafe { invalidate(&kept, b) };
    if blocked {
        Outcome::Blocked
    } else {
        Outcome::Restored
    }
}

/// Remove an old group's paint lease only when the *current* verified
/// group exposes that same row and both real children. A missing/recycled
/// object or a conflicting historical group never authorizes a pointer
/// write. Membership comes from the destination, never the historical tree.
pub(super) unsafe fn restore_row(group: usize, row: usize, b: usize, state: &mut State) -> Outcome {
    if !needs_row_restore(group, row, state) {
        return Outcome::Unchanged;
    }
    if !ready(b) {
        return Outcome::Blocked;
    }
    let current = unsafe { current_children(group, b) };
    let Some((_, owner)) = current.into_iter().find(|e| e.0 == row) else {
        return Outcome::Blocked;
    };
    unsafe { restore_from(group, row, owner, b, state) }
}
/// Locator-miss cleanup for a verified current row and direct Panel/Stack
/// owner, even when no eligible group above it survives. This is an undo
/// path only; no forward apply can create a scope with group=0.
pub(super) unsafe fn restore_attached(
    row: usize,
    owner: usize,
    b: usize,
    state: &mut State,
) -> Outcome {
    if !needs_row_restore(0, row, state) {
        return Outcome::Unchanged;
    }
    if !ready(b) || !unsafe { live_attachment(row, owner, b) } {
        return Outcome::Blocked;
    }
    unsafe { restore_from(0, row, owner, b, state) }
}
unsafe fn restore_from(
    group: usize,
    row: usize,
    owner: usize,
    b: usize,
    state: &mut State,
) -> Outcome {
    let mut matches = state
        .batches
        .iter()
        .enumerate()
        .filter(|(_, s)| s.leases.iter().any(|l| l.key.row == row));
    let Some((ix, batch)) = matches.next() else {
        return Outcome::Blocked;
    };
    if batch.group == group || matches.next().is_some() {
        return Outcome::Blocked;
    }
    let Some(member) = batch.revision.members.iter().find(|m| m.id.row == row) else {
        return Outcome::Blocked;
    };
    let mut fresh = Vec::new();
    for (w, k) in [(member.id.icon, UI_ICON_VTABLE), (member.id.label, TEXT)] {
        let Some(new) = (unsafe { locate_live(group, row, owner, w, k, b) }) else {
            return Outcome::Blocked;
        };
        if new.stamp != member.stamp {
            return Outcome::Blocked;
        }
        fresh.push(new);
    }
    let batch = &mut state.batches[ix];
    let mut xs = Vec::new();
    for l in batch.leases.iter_mut().filter(|l| l.key.row == row) {
        let Some(new) = fresh
            .iter()
            .find(|&&k| {
                Physical {
                    group: l.key.group,
                    owner: l.key.owner,
                    ..k
                } == l.key
            })
            .copied()
        else {
            return Outcome::Blocked;
        };
        for part in 0..2 {
            let Some(old) = l.owned[part] else {
                continue;
            };
            let Some(now) = (unsafe { value(new, part) }) else {
                continue;
            };
            if same(now, old) {
                xs.push(Field {
                    key: new,
                    part,
                    stock: l.stock,
                    before: old,
                    after: l.stock[part],
                });
            } else {
                l.owned[part] = None;
            }
        }
    }
    let kept = match unsafe { write_fields(&xs, b, || true) } {
        Written::All => xs,
        Written::Partial(actual) => actual,
        Written::CleanReject => Vec::new(),
    };
    for f in &kept {
        if let Some(l) = batch
            .leases
            .iter_mut()
            .find(|l| l.key.row == row && l.key.widget == f.key.widget)
        {
            l.owned[f.part] = None;
        }
    }
    batch
        .leases
        .retain(|l| l.owned.into_iter().any(|x| x.is_some()));
    let unresolved = batch.leases.iter().any(|l| l.key.row == row);
    if batch.leases.is_empty() {
        state.batches.swap_remove(ix);
    }
    unsafe { invalidate(&kept, b) };
    if unresolved {
        Outcome::Blocked
    } else {
        Outcome::Restored
    }
}

#[cfg(test)]
mod tests {
    mod real_pack {
        type Paths = &'static [&'static [(i32, i32)]];
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../larp-game/src/prompts/rdr2_art.rs"));

        pub(super) fn contour(name: &str) -> [f64; 2] {
            let (_, _, layers) = ART.iter().find(|a| a.0 == name).unwrap();
            layers.iter().flat_map(|layer| layer.iter()).flat_map(|line| line.iter())
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo,hi], &(x,_)|
                    [lo.min(f64::from(x)), hi.max(f64::from(x))])
        }
    }

    #[test]
    fn late_draw_uses_baked_pack_ink_and_reversible_margins() {
        use super::super::visible_asset::{Span, Metrics, Order, Row, project, plan};
        use super::super::native_remeasure::{Progress, Windows};
        use std::time::{Duration, Instant};
        let mut w = Windows::default();
        let start = Instant::now();
        w.arm(1, 2, start);
        w.finish(1, Progress::Wait);
        let later = start + Duration::from_millis(24);
        assert!(w.allows(1,2,later));
        assert!(!w.allows(1,3,later));
        let row = |id, name, advance, text| {
            let [left, right] = real_pack::contour(name);
            let cap_slot = Span { left: 2700.-advance, right: 2700. };
            let ink = project(cap_slot, Span { left, right }, Metrics {
                art_advance: advance, desired: advance, fit: 1., instance: 1., pad: 0.,
            }).unwrap();
            Row { id, cap_slot, ink, text_slot: Span { left:2716., right:2716.+text },
                clip: Span { left:2592., right:3144. } }
        };
        let mut rows = [row(1, "SPACE", 108., 120.), row(2, "E", 64., 273.3999938964844)];
        let order = Order::CapBeforeText;
        assert!(plan(order, &rows[..1]).is_none());
        let moves = plan(order, &rows).unwrap();
        assert_eq!([moves[0].dx, moves[1].dx], [16., 0.]);
        let after = compensated([0.,0.], moves[0].dx).unwrap();
        assert_eq!(after, [16., -16.]);
        assert_eq!(rows[0].ink.right + f64::from(after[0]), rows[1].ink.right);
        rows[1].text_slot.right += 45.;
        assert_eq!(plan(order, &rows).unwrap(), moves);
        rows[0].clip.left = rows[0].ink.left + 1.;
        assert!(plan(order, &rows).is_none());
        w.finish(1, Progress::End);
        assert!(!w.allows(1,2,later));
    }

    fn example_fields() -> [Field; 2] {
        let phys = Physical {
            group: 7,
            owner: 7,
            row: 8,
            stamp: Stamp {
                params: 9,
                name: 10,
            },
            widget: 11,
            class: 12,
            name: 13,
            params: 14,
        };
        [
            Field {
                key: phys,
                part: 0,
                stock: [2., 2.],
                before: 2.,
                after: 5.,
            },
            Field {
                key: phys,
                part: 1,
                stock: [2., 2.],
                before: 2.,
                after: -1.,
            },
        ]
    }
    #[test]
    fn simulated_native_pair_writes_only_after_full_preflight() {
        use std::cell::Cell;
        let live = [Cell::new(2.), Cell::new(2.)];
        let called = Cell::new(0);
        let read = |f: Field| Some(live[f.part].get());
        let put = |f: Field, x| {
            called.set(called.get() + 1);
            live[f.part].set(x);
            true
        };
        let out = run_fields(&example_fields(), || true, read, put, |f| f.part == 0);
        assert!(matches!(out, Written::CleanReject));
        assert_eq!(called.get(), 0);
        let out = run_fields(&example_fields(), || true, read, put, |_| true);
        assert!(matches!(out, Written::All));
        assert_eq!([live[0].get(), live[1].get()], [5., -1.]);
    }
    #[test]
    fn simulated_second_half_failure_recovers_only_if_first_is_ours() {
        use std::cell::Cell;
        for overwritten in [false, true] {
            let live = [Cell::new(2.), Cell::new(2.)];
            let out = run_fields(
                &example_fields(),
                || true,
                |f| Some(live[f.part].get()),
                |f, x| {
                    if f.part == 1 {
                        if overwritten {
                            live[0].set(11.);
                        }
                        return false;
                    }
                    live[0].set(x);
                    true
                },
                |_| true,
            );
            assert!(matches!(out, Written::CleanReject));
            assert_eq!(live[0].get(), if overwritten { 11. } else { 2. });
            assert_eq!(live[1].get(), 2.);
        }
    }
    #[test]
    fn simulated_incomplete_rollback_keeps_only_exact_known_transaction_field() {
        use std::cell::Cell;
        let live = [Cell::new(2.), Cell::new(2.)];
        let out = run_fields(
            &example_fields(),
            || true,
            |f| Some(live[f.part].get()),
            |f, x| {
                if f.part == 0 && x == 5. {
                    live[0].set(x);
                    true
                } else {
                    false
                }
            },
            |_| true,
        );
        let Written::Partial(held) = out else {
            panic!("must preserve possible ownership");
        };
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].part, 0);
        assert_eq!(live[0].get(), 5.);
        assert_eq!(live[1].get(), 2.);
    }

    use super::*;
    #[test]
    fn compensation_is_from_stock_and_preserves_the_native_width_at_1x() {
        for (m, d) in [
            ([20., 0.], -4.),
            ([2., 2.], 3.),
            ([0., 0.], -38.),
            ([-1., 5.], 1.25),
        ] {
            let x = compensated(m, d).unwrap();
            assert_eq!(x[0] + x[1], m[0] + m[1]);
            assert_eq!(x[0] - m[0], d);
            assert_eq!(m[1] - x[1], d);
        }
        assert_eq!(compensated([0., 0.], 65.), None);
        assert_eq!(compensated([0., 0.], f32::NAN), None);
        assert_eq!(compensated([f32::INFINITY, 0.], 1.), None);
        assert_eq!(compensated([256., 0.], 1.), None);
    }
    #[test]
    fn exact_binding_changes_including_visibility_end_an_active_lease() {
        let mut s = State::default();
        let r = Revision {
            owner: 7,
            members: Vec::new(),
        };
        s.batches.push(Batch {
            group: 1,
            revision: copy_revision(&r),
            leases: Vec::new(),
            blocked: false,
        });
        assert!(has_leases(1, &s));
        assert!(!has_leases(2, &s));
        assert!(!needs_restore(1, &s, Some(&r)));
        assert!(needs_restore(1, &s, None));
        let r2 = Revision {
            owner: 8,
            members: Vec::new(),
        };
        assert!(needs_restore(1, &s, Some(&r2)));
        s.batches[0].blocked = true;
        assert!(needs_restore(1, &s, Some(&r)));
    }
}
