//! Gate on *live native callbacks*, not a timer. Cleanup for expired
//! speculative writes is a debt, not permission to continue layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route { Skip, Layout, CleanupOnly }

pub(super) fn listen(fresh_windows: bool, unsettled_writes: bool, restore_due: bool) -> bool {
    fresh_windows || unsettled_writes || restore_due
}

/// Persistent group numbers are only compared to the group from this
/// callback. No pointer read, forced callback or layout run for another group.
pub(super) fn route(
    flags: u32,
    current: usize,
    fresh_window: bool,
    restore_due: bool,
    pending: impl IntoIterator<Item = (usize, bool)>,
) -> Route {
    if restore_due {
        return Route::CleanupOnly;
    }
    let mut has_current_pending = false;
    for (group, expired) in pending {
        if group == current {
            if expired {
                return Route::CleanupOnly;
            }
            has_current_pending = true;
        }
    }
    if flags != 0 || has_current_pending || fresh_window {
        Route::Layout
    } else {
        Route::Skip
    }
}

/// A locator miss may expose one reparented row. Never restore unrelated
/// leases sharing its address just because a different group is overdue.
pub(super) fn only_owed(ids: &[usize], mut owed: impl FnMut(usize) -> bool) -> bool {
    !ids.is_empty() && ids.iter().all(|id| owed(*id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_callback_cannot_consume_expired_groups_next_zero_flag_cleanup() {
        let (a, b) = (17usize, 29usize);
        let start = std::time::Instant::now();
        let deadline = start + std::time::Duration::from_millis(350);
        let after = start + std::time::Duration::from_millis(365);
        let writes = vec![(a, deadline)];
        let current = |now| writes.iter().map(move |(id, end)| (*id, now >= *end));
        assert_eq!(route(0, a, true, false, current(start)), Route::Layout);
        // B gets the first callback after ordinary remeasure windows expired.
        assert_eq!(route(1, b, false, false, current(after)), Route::Layout);
        assert_eq!(route(0, b, false, false, current(after)), Route::Skip);
        assert!(listen(false, !writes.is_empty(), false));
        // The current A callback owes a restore even if its owner changed.
        // Scope it to cleanup for zero AND nonzero flags: never confirm or write more.
        assert_eq!(route(0, a, false, false, current(after)), Route::CleanupOnly);
        assert_eq!(route(1, a, true, false, current(after)), Route::CleanupOnly);
        assert!(!listen(false, false, false)); // only after A's successful rollback
    }

    #[test]
    fn unlocated_current_row_requires_exclusive_cleanup_debt() {
        let a=17; let b=29; let owed=|g| g==a;
        assert!(!only_owed(&[], owed));
        assert!(only_owed(&[a,a], owed));
        assert!(!only_owed(&[b], owed));
        assert!(!only_owed(&[a,b], owed));
    }

    #[test]
    fn residual_restore_takes_priority_over_layout_even_with_a_fresh_ticket() {
        assert!(listen(false, false, true));  // rollback helpers still owe work
        assert_eq!(route(1, 41, true, true, [(41, false)]), Route::CleanupOnly);
        assert_eq!(route(0, 41, true, true, []), Route::CleanupOnly);
        assert_eq!(route(0, 55, false, false, []), Route::Skip);
        assert_eq!(route(0, 41, false, false, []), Route::Skip);
    }
}
