//! One refusal per continuously observed presentation. No timers, object
//! scans, scene identifiers or retained-pointer dereferences.
use super::*;

#[derive(Clone, Copy, Debug)]
enum Observation {
    Unknown,
    Ended,
    Live { owner: usize, key: Option<u64> },
}

fn keep(active: bool, owner: usize, key: u64, o: Observation) -> bool {
    if active { return true; } // active requests/leases are owned by rollback
    match o {
        Observation::Ended => false,
        Observation::Live { owner: current, key: published } => {
            current == owner && published.is_none_or(|new| new == key)
        }
        Observation::Unknown => true,
    }
}

// A lock-free negative filter for passive group-level zero-flag callbacks.
// Membership merely permits an exact identity comparison under the ledger
// lock. No widget is read unless that current callback matches a real denial.
static HINT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
fn bucket(id: usize) -> (usize, u64) {
    let x = id ^ id.rotate_right(13) ^ id.rotate_right(29);
    (((x >> 9) & 7), 1_u64 << ((x >> 3) & 63))
}
pub(super) fn mark(group: usize) {
    let (i, bit) = bucket(group);
    HINT[i].fetch_or(bit, Ordering::Relaxed);
}
pub(super) fn maybe(group: usize) -> bool {
    let (i, bit) = bucket(group);
    HINT[i].load(Ordering::Relaxed) & bit != 0
}
fn refresh(group: usize, state: &Ledger) {
    let (i, _) = bucket(group);
    let mut mask = 0;
    for (g, r) in &state.expansion {
        if !r.settled {
            let (other,b) = bucket(*g);
            if other == i { mask |= b; }
        }
    }
    HINT[i].store(mask, Ordering::Relaxed);
}

/// Return true only for a completely inspected, clean empty/invisible
/// row list. A missing binding, dirty publication, partial traversal or
/// missing effective visibility is NOT proof that the display ended.
unsafe fn no_visible_slots(g: usize, b: usize) -> Option<bool> {
    unsafe {
        if !clean(g) { return None; }
        if peek::<u32>(g+0x16c)? == 0 { return Some(true); }
        let (list, n) = children(g)?;
        for i in 0..n {
            let row = peek::<usize>(list + i*8)?;
            if parent(row)? != g { return None; }
            if !visible(row)? { continue; }
            if peek::<usize>(row)? != b + PANEL || !clean(row) { return Some(false); }
            if peek::<u32>(row+0x16c)? == 0 { continue; }
            let (items, n) = children(row)?;
            for j in 0..n {
                let item = peek::<usize>(items + j*8)?;
                if parent(item)? != row { return None; }
                if visible(item)? { return Some(false); }
            }
        }
        Some(true)
    }
}

/// Must receive a currently visited object (not an address obtained from the ledger).
pub(super) unsafe fn observe(group: usize, b: usize, state: &mut Ledger, current: Option<&Revision>) {
    if !maybe(group) { return; }
    if !state.expansion.iter().any(|(id,r)| *id==group && !r.pending && !r.settled) {
        // Current group pending -> retain its hint until restore; a settled
        // group cannot become an inactive refusal when it retires.
        if !state.expansion.iter().any(|(id,r)| *id==group && r.pending) { refresh(group,state); }
        return;
    }
    unsafe {
        if peek::<usize>(group) != Some(b + STACK) { return; }
        let o = match (peek::<usize>(group+0x70), visible(group)) {
            (Some(0), _) | (_, Some(false)) => Observation::Ended,
            (Some(owner), Some(true)) => {
                // A visible member's missing string is not an empty group.
                // Do not publish empty or transient revisions as a new token.
                let key = current.filter(|r| r.owner == owner && !r.members.is_empty() && clean(group))
                    .map(Revision::expansion_key);
                if key.is_none() && no_visible_slots(group, b)==Some(true) {
                    Observation::Ended
                } else {
                    Observation::Live { owner, key }
                }
            }
            _ => Observation::Unknown,
        };
        state.expansion.retain(|(id,r)| {
            *id != group || keep(r.pending || r.settled, r.owner, r.revision_key, o)
        });
        // Axis/paint leases and any cleanup debt remain untouched.
        refresh(group,state);
    }
}

pub(super) unsafe fn observe_current_ancestry(mut at: usize, b: usize, state: &mut Ledger) {
    if !state.expansion.iter().any(|(_,r)| !r.pending && !r.settled) { return; }
    unsafe {
        for _ in 0..4 {
            if peek::<usize>(at) == Some(b + STACK) { observe(at,b,state,None); }
            let Some(up)=parent(at) else { return; };
            if up==at { return; }
            at=up;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refusal_is_scoped_to_one_observed_display_not_elapsed_time() {
        let owner=7;
        let key=19;
        let continuous=Observation::Live{owner,key:Some(key)};
        let mut denied=vec![key];
        for _ in 0..1000 {
            denied.retain(|k|keep(false,owner,*k,continuous));
            assert_eq!(denied, [key]);
        }
        denied.retain(|k|keep(false,owner,*k,Observation::Unknown));
        denied.retain(|k|keep(false,owner,*k,Observation::Live{owner,key:None}));
        assert_eq!(denied,[key]);
        denied.retain(|k|keep(false,owner,*k,Observation::Ended));
        assert!(denied.is_empty(), "same owner/slots/text may request again immediately on reopen");
    }

    #[test]
    fn verified_republication_retires_only_the_inactive_old_denial() {
        let key=47;
        for replacement in [Observation::Ended, Observation::Live{owner:8,key:None},
                    Observation::Live{owner:7,key:Some(48)}] {
            assert!(!keep(false,7,key,replacement));
            assert!(keep(true,7,key,replacement), "a pending/settled transaction must still be restored");
        }
    }
}
