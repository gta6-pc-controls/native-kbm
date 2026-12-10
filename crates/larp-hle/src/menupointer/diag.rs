//! The menu pointer: dumps of what is on screen (`diagnostics` builds, `LARP_MENU_POINTER_LOG=1`).

use super::*;

pub(super) const MAX_DUMPS: u32 = 40;
pub(super) const DUMP_SETTLE_US: u64 = 1_500_000;
pub(super) fn signature(roots: &[Root]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100_0000_01b3);
    };
    for r in roots {
        mix(r.nav);
        for i in &r.items {
            mix(i.widget);
        }
    }
    h
}

/// The navigation tree under `nav`, one line per nav (parent, children,
/// "has focus", focused item, widget rect).
///
/// # Safety
/// Inside a call of the title on that screen, the calls' bytes matched at install.
pub(super) unsafe fn log_tree(base: usize, nav: u64, depth: usize, root: u64) {
    // SAFETY: every address here is `nav`, `root` (the caller's promise) or read out of it through
    // the checked `rd`, on the UI's owner thread (the title's own call or its per-frame update),
    // and the title's functions at `base`, whose bytes matched at install.
    unsafe {
        if depth > MAX_DEPTH || !is_nav(base, nav) {
            return;
        }
        // SAFETY: a validated nav.
        let (parent, count, has_focus, active, flags, ready) = (
                rd::<u64>(nav + NAV_PARENT),
                rd::<u16>(nav + NAV_CHILD_COUNT),
                rd::<u8>(nav + NAV_HAS_FOCUS),
                rd::<u8>(nav + NAV_ACTIVE),
                rd::<u8>(nav + NAV_FLAGS),
                rd::<u32>(nav + NAV_READY),
            );
        let widget = nav_widget(nav).unwrap_or(0);
        // SAFETY: the caller's promise.
        let (focused, rect) = (
                focused_widget(base, nav),
                if widget != 0 { widget_rect(base, widget) } else { [0.0; 4] },
            );
        tracing::info!(
            root = format_args!("{root:#x}"),
            depth,
            nav = format_args!("{nav:#x}"),
            parent = format_args!("{parent:#x}"),
            child_navs = count,
            has_focus,
            active,
            flags = format_args!("{flags:#x}"),
            ready,
            focused = format_args!("{focused:#x}"),
            widget = format_args!("{widget:#x}"),
            rect = ?rect,
            "menu pointer: navigation tree"
        );
        // Into the child navs whatever the flags (a list in index mode, 0x400,
        // still holds its item roots' navs: the key page's rows at stages 4..7).
        if count != 0 {
            // SAFETY: the child list holds `count` pointers.
            let list = rd::<u64>(nav + NAV_CHILDREN);
            if ptr_ok(list) {
                for i in 0..u64::from(count.min(64)) {
                    // SAFETY: inside the list; the caller's promise.
                    log_tree(base, rd::<u64>(list + i * 8), depth + 1, root);
                }
            }
        }
    }
}

/// # Safety
/// Inside a call of the title on that screen, the calls' bytes matched at install.
pub(super) unsafe fn dump(base: usize, roots: &[Root], why: &str, thread: u32, mouse: [f32; 2]) {
    // SAFETY: every address here is `roots` (the caller's promise) or read out of it through the
    // checked `rd`, on the UI's owner thread (the title's own call or its per-frame update), and
    // the title's functions at `base`, whose bytes matched at install.
    unsafe {
        for r in roots {
            // SAFETY: validated navs (this look).
            let (has_focus, children) = (rd::<u8>(r.nav + NAV_HAS_FOCUS), rd::<u16>(r.nav + NAV_CHILD_COUNT));
            tracing::info!(
                why,
                frame = larp_gpu::frame::current(),
                nav = format_args!("{:#x}", r.nav),
                widget = format_args!("{:#x}", r.widget),
                has_focus,
                child_navs = children,
                items = r.items.len(),
                focused = format_args!("{:#x}", r.focused),
                canvas = ?r.canvas,
                thread,
                mouse = ?mouse,
                ui_point = ?ui_point(&r.canvas, mouse),
                "menu pointer: navigation root on screen (canvas = the top widget's rect {{x, y, w, h}}; the mouse goes in as a share of it [I])"
            );
            // SAFETY: the caller's promise.
            log_tree(base, r.nav, 0, r.nav);
            // SAFETY: the caller's promise.
            log_hotkeys(base, &r.canvas);
            for cell in &TAB_LIVE {
                let t = cell.load(Ordering::Acquire);
                if t == 0 || !is_behaviour(base, t, TAB_VTABLE, BEHAVIOUR_BYTES) {
                    continue;
                }
                let Some(w) = nav_widget(t) else {
                    continue;
                };
                // SAFETY: the caller's promise; a validated widget and tab.
                let (rect, focused) = (widget_rect(base, w), rd::<u8>(t + 0xa1));
                tracing::info!(
                    tab = format_args!("{t:#x}"),
                    widget = format_args!("{w:#x}"),
                    visible = widget_visible(w),
                    tab_focused_a1 = focused,
                    rect = ?rect,
                    "menu pointer: tab on screen (click = its selectable's activation)"
                );
            }
            for i in r.items.iter().take(64) {
                // SAFETY: validated leaf navs (this look).
                let (ready, grid_a, grid_b, idx_a, idx_b, flags) = (
                        rd::<u32>(i.leaf + NAV_READY),
                        rd::<i32>(i.leaf + NAV_GRID),
                        rd::<i32>(i.leaf + NAV_GRID + 4),
                        rd::<i32>(i.leaf + NAV_FOCUS_INDEX),
                        rd::<i32>(i.leaf + NAV_FOCUS_INDEX + 4),
                        rd::<u8>(i.leaf + NAV_FLAGS),
                    );
                // SAFETY: the caller's promise; a live item of this look.
                let (keeps, state, behaviour) = focus_state(base, i.widget);
                // SAFETY: as above.
                let ranged = behaviour_of(base, i.widget, RANGED_TYPE_ID);
                if ranged != 0 {
                    // The row's children (bar, arrows) with their rects, to replace the zones.
                    // SAFETY: as above.
                    let children = widget_children(base, i.widget);
                    let list: Vec<String> = children
                        .iter()
                        .take(16)
                        // SAFETY: as above; children of a live item.
                        .map(|&c| format!("{c:#x}={:?}", widget_rect(base, c)))
                        .collect();
                    // SAFETY: the ranged behaviour (0xd0 bytes).
                    let (value, step, min, max) = (rd::<f64>(ranged + 0xa0), rd::<f64>(ranged + 0xa8), rd::<f64>(ranged + 0xb8), rd::<f64>(ranged + 0xc0));
                    tracing::info!(
                        item = format_args!("{:#x}", i.widget),
                        behaviour = format_args!("{ranged:#x}"),
                        value,
                        step,
                        min,
                        max,
                        rect = ?i.rect,
                        children = %list.join(" "),
                        "menu pointer: value item (ranged behaviour) and its children"
                    );
                }
                let beh_bytes: String = if ptr_ok(behaviour) {
                    // SAFETY: the focus behaviour (0x48 bytes at least).
                    (0..0x50).step_by(4).map(|o| format!("{:08x}", rd::<u32>(behaviour + o))).collect::<Vec<_>>().join(" ")
                } else {
                    String::new()
                };
                tracing::info!(
                    root = format_args!("{:#x}", r.nav),
                    leaf = format_args!("{:#x}", i.leaf),
                    item = format_args!("{:#x}", i.widget),
                    index = i.index,
                    focused = i.widget == r.focused,
                    focus_kept_by_widget = keeps,
                    focus_state = state,
                    focus_behaviour = format_args!("{behaviour:#x}"),
                    focus_behaviour_00_50 = %beh_bytes,
                    rect = ?i.rect,
                    rect_ok = rect_ok(&i.rect),
                    visible = widget_visible(i.widget),
                    leaf_ready = ready,
                    leaf_grid = format_args!("{grid_a},{grid_b}"),
                    leaf_focus_index = format_args!("{idx_a},{idx_b}"),
                    leaf_flags = format_args!("{flags:#x}"),
                    "menu pointer: focusable item"
                );
            }
        }
    }
}

/// # Safety
/// Inside a call of the title on a screen, the calls' bytes matched at install.
pub(super) unsafe fn log_hotkeys(base: usize, canvas: &[f32; 4]) {
    // SAFETY: every address here is the title objects this look found (the caller's promise) or
    // read out of it through the checked `rd`, on the UI's owner thread (the title's own call or
    // its per-frame update), and the title's functions at `base`, whose bytes matched at install.
    unsafe {
        let now = now_us();
        for (cell, seen) in HOT_LIVE.iter().zip(HOT_SEEN.iter()) {
            let h = cell.load(Ordering::Acquire);
            if h == 0 || now.saturating_sub(seen.load(Ordering::Relaxed)) > 3_000_000 {
                continue;
            }
            if !is_behaviour(base, h, HOTKEY_VTABLE, HOTKEY_BYTES) {
                continue;
            }
            let Some(widget) = nav_widget(h) else {
                continue;
            };
            // SAFETY: the caller's promise; a validated widget.
            let rect = widget_rect(base, widget);
            // SAFETY: inside the behaviour (0xa8 bytes).
            let raw: Vec<String> = (0x38..0xa8).step_by(4).map(|o| format!("{:08x}", rd::<u32>(h + o))).collect();
            tracing::info!(
                hotkey = format_args!("{h:#x}"),
                widget = format_args!("{widget:#x}"),
                visible = widget_visible(widget),
                rect = ?rect,
                canvas = ?canvas,
                fields_38_a8 = %raw.join(" "),
                "menu pointer: hotkey behaviour on screen (tabs: LB/RB candidates)"
            );
        }
    }
}
