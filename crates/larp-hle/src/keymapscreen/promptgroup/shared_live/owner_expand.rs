//! Ask native AUTO to remeasure via the existing row-margin transaction.
//! The proposed box is never used as the observed owner/renderer clip.
use super::*;
mod trace;
mod sibling_evidence;
pub(super) use trace::{Reject, log_reject, trace_group, trace_request};
const EDGE_EPS: f64 = 0.05;
// Verified native class: fwuiViewbox alignment slots and child-vector reader.
const VIEWBOX: usize = 0x0631_2440;
const VIEWBOX_CHILD_ACCESS: usize = 0x02a3_cf20;
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum Stage { Propose, Verify }
const TRIAL_TIME: Duration = Duration::from_millis(350);

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub owner: usize,
    pub candidate: Rect,
    expansion: Rect,
    pin: f64,
    side: u32,
    top: f64,
    bottom: f64,
    pub width: f64,
    began: Instant,
    pub pending: bool,
    pub settled: bool,
    pub revision_key: u64,
}

impl Request {
    pub fn reached(self, pin: f64, top: f64, bottom: f64, offer: f64, now: Instant) -> bool {
        (self.pending && !self.expired(now) || self.settled)
            && close(self.pin, pin)
            && close(self.top, top)
            && close(self.bottom, bottom)
            && offer.is_finite()
            && offer + EDGE_EPS >= self.width
    }

    pub fn awaiting_width(
        self,
        key: u64,
        pin: f64,
        top: f64,
        bottom: f64,
        offer: f64,
        now: Instant,
    ) -> bool {
        self.pending
            && !self.expired(now)
            && self.revision_key == key
            && close(self.pin, pin)
            && close(self.top, top)
            && close(self.bottom, bottom)
            && offer.is_finite()
            && offer + EDGE_EPS < self.width
    }

    pub fn invalidated(self, owner: Option<usize>, now: Instant) -> bool {
        owner != Some(self.owner) || (self.pending && self.expired(now))
    }

    pub fn blocks(self, revision_key: u64, now: Instant) -> bool {
        self.pending || self.settled || self.revision_key == revision_key || !self.expired(now)
    }

    pub fn expired(self, now: Instant) -> bool {
        now.saturating_duration_since(self.began) >= TRIAL_TIME
    }

    pub unsafe fn still_safe(
        self,
        b: usize,
        group: usize,
        safe_widget: usize,
        scale: [f64; 2],
        measured: Rect,
        safe: Rect,
    ) -> bool {
        let same_owner_anchor = match self.side {
            LEFT => close(measured.left, self.candidate.left),
            RIGHT => close(measured.right, self.candidate.right),
            _ => false,
        };
        same_owner_anchor
            && close(measured.top, self.candidate.top)
            && close(measured.bottom, self.candidate.bottom)
            && contains(
                Rect {
                    left: measured.left - EDGE_EPS,
                    right: measured.right + EDGE_EPS,
                    top: measured.top - EDGE_EPS,
                    bottom: measured.bottom + EDGE_EPS,
                },
                self.candidate,
            )
            && contains(safe, self.candidate)
            && unsafe {
                attachment_and_clear(
                    b,
                    group,
                    self.owner,
                    safe_widget,
                    scale,
                    self.candidate,
                    self.expansion,
                    self.side,
                    Stage::Verify,
                )
            }
            .inspect_err(|reason| unsafe {
                let observed_offer = if self.side == LEFT { measured.right-self.pin } else { self.pin-measured.left };
                log_reject(*reason, b, group, self.revision_key, Stage::Verify, safe_widget, scale,
                    Some((self.candidate,self.expansion)), observed_offer, self.width);
            })
            .is_ok()
    }

    pub(super) fn plan_boxes(self) -> (Rect, Rect) { (self.candidate,self.expansion) }

    // The transaction establishes permission to use native AUTO space; its initial
    // width is NOT a permanent minimum for later content. Both measurements are
    // from this callback, in layout units. Merely widening the owner is not enough.
    pub fn for_current_layout(
        self, revision: u64, required: f64, natural: f64, group: Rect,
        owner: Rect, safe: Rect,
    ) -> Option<Self> {
        let padded = |r: Rect| Rect {
            left: r.left - EDGE_EPS, right: r.right + EDGE_EPS,
            top: r.top - EDGE_EPS, bottom: r.bottom + EDGE_EPS,
        };
        let group_width = group.right - group.left;
        if !(self.pending ^ self.settled)
            || ![required, natural, group_width].into_iter()
                .all(|v| v.is_finite() && v > 0. && v <= 16_384.)
            || required + EDGE_EPS < natural || group_width + EDGE_EPS < required
            || !close(group.top, self.top) || !close(group.bottom, self.bottom)
            || group.bottom <= group.top || !contains(padded(owner), group)
            || !contains(padded(safe), group)
        {
            return None;
        }
        if self.pending && (self.revision_key != revision || !close(self.width, required)) {
            return None;
        }
        // Retain the ORIGINAL pinned owner edge (which may include native
        // padding), but use today's actual GROUP free edge and stock width.
        // Thus if native retains extra real space we test it too, while a
        // shorter, valid strip never inherits the previous frame's collision.
        let mut next = self;
        next.width = required;
        next.revision_key = revision;
        match self.side {
            RIGHT if close(group.right, self.pin) => {
                let stock = self.pin - natural;
                if self.pending && !close(stock, self.expansion.right) {
                    return None;
                }
                next.candidate.left = group.left.min(self.pin - required);
                next.expansion.left = next.candidate.left;
                next.expansion.right = stock.max(next.expansion.left);
            }
            LEFT if close(group.left, self.pin) => {
                let stock = self.pin + natural;
                if self.pending && !close(stock, self.expansion.left) {
                    return None;
                }
                next.candidate.right = group.right.max(self.pin + required);
                next.expansion.right = next.candidate.right;
                next.expansion.left = stock.min(next.expansion.right);
            }
            _ => return None,
        }
        (contains(padded(owner), next.candidate) && contains(safe, next.candidate))
            .then_some(next)
    }

    pub fn axis_matches(self, side: u32) -> bool {
        self.side == side
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= EDGE_EPS
}

fn contains(outer: Rect, inner: Rect) -> bool {
    [
        outer.left,
        outer.right,
        outer.top,
        outer.bottom,
        inner.left,
        inner.right,
        inner.top,
        inner.bottom,
    ]
    .into_iter()
    .all(f64::is_finite)
        && outer.left <= inner.left
        && outer.right >= inner.right
        && outer.top <= inner.top
        && outer.bottom >= inner.bottom
}

fn clear(a: Rect, b: Rect) -> bool {
    // A real empty growth strip cannot intersect any sibling.
    b.left == b.right || a.right <= b.left || a.left >= b.right || a.bottom <= b.top || a.top >= b.bottom
}

fn bounds(
    side: u32,
    pin: f64,
    measured: Rect,
    safe: Rect,
    width: f64,
    natural: f64,
) -> Option<(Rect, Rect)> {
    if ![pin, width, natural].into_iter().all(f64::is_finite)
        || natural <= 0.
        || width <= natural + EDGE_EPS
        || width > 16_384.
    {
        return None;
    }
    let mut next = measured;
    let mut new_area = measured;
    match side {
        LEFT if pin >= measured.left - EDGE_EPS && close(measured.right - pin, natural) => {
            next.right = pin + width;
            new_area.left = measured.right;
            new_area.right = next.right;
        }
        RIGHT if pin <= measured.right + EDGE_EPS && close(pin - measured.left, natural) => {
            next.left = pin - width;
            new_area.right = measured.left;
            new_area.left = next.left;
        }
        _ => return None,
    }
    (contains(safe, next)
        && next.right > next.left
        && new_area.right > new_area.left
        && next.bottom > next.top)
        .then_some((next, new_area))
}

// An intrinsic width is not a clipping boundary. At proposal time only,
// permit a checked, same-anchor AUTO wrapper whose growing edge is exactly
// the child's growing edge. It then has no independent width reservation.
// Every other ancestor must already contain the candidate. At verification
// time there is no exception: native layout must actually have grown.
fn ancestor_accepts(
    outer: Rect,
    child: Rect,
    candidate: Rect,
    side: u32,
    intrinsic: bool,
    stage: Stage,
) -> bool {
    // Projected f32 origins and widths are added in f64. An unchanged
    // pinned edge can therefore differ from its ancestor by a fraction
    // of a layout unit. Normalize only the containment probe, never the
    // proposed box, growing edge, safe zone or sibling collision strip.
    const PIN_ROUNDOFF: f64 = 0.0005;
    let probe = match side {
        RIGHT if candidate.right == child.right
            && candidate.right > outer.right
            && candidate.right - outer.right <= PIN_ROUNDOFF
            && candidate.left < outer.right =>
        {
            Rect { right: outer.right, ..candidate }
        }
        LEFT if candidate.left == child.left
            && candidate.left < outer.left
            && outer.left - candidate.left <= PIN_ROUNDOFF
            && candidate.right > outer.left =>
        {
            Rect { left: outer.left, ..candidate }
        }
        _ => candidate,
    };
    if contains(outer, probe) {
        return true;
    }
    if stage != Stage::Propose
        || !intrinsic
        || !contains(outer, child)
        || candidate.top < outer.top
        || candidate.bottom > outer.bottom
    {
        return false;
    }
    match side {
        RIGHT => {
            candidate.right <= outer.right
                && close(child.right, outer.right)
                && close(child.left, outer.left)
        }
        LEFT => {
            candidate.left >= outer.left
                && close(child.left, outer.left)
                && close(child.right, outer.right)
        }
        _ => false,
    }
}

unsafe fn intrinsic_wrapper(widget: usize, side: u32) -> bool {
    unsafe {
        peek::<u32>(widget + 0x58) == Some(AUTO)
            && peek::<u32>(widget + 0x60) == Some(side)
            && unbounded_x(widget)
            && peek::<[f32; 2]>(widget + 0x108) == Some([1., 1.])
    }
}

/// All nodes are reached from the current callback; no cached addresses are used to read memory.
/// A provisional request uses only the existing row-margin transaction.
pub(super) unsafe fn propose(
    b: usize,
    group: usize,
    owner: usize,
    safe_widget: usize,
    scale: [f64; 2],
    side: u32,
    pin: f64,
    top: f64,
    bottom: f64,
    measured: Rect,
    safe: Rect,
    width: f64,
    natural: f64,
) -> Result<Request, Reject> {
    let (candidate, expansion) =
        bounds(side, pin, measured, safe, width, natural).ok_or_else(||
            Reject::new("StockGeometry","InvalidSizeOrAnchorOrSafe",0,owner).rects(Some(safe),Some(measured)))?;
    unsafe {
        let failed = if !intrinsic_wrapper(owner, side) { Some("OwnerNotUnboundedSameAnchorAuto") }
            else if !unbounded_x(group) { Some("GroupWidthBounded") }
            else if top < measured.top - EDGE_EPS || bottom > measured.bottom + EDGE_EPS { Some("VerticalEscape") }
            else { None };
        if let Some(why) = failed {
            return Err(Reject::new("OwnerContract",why,0,owner).rects(Some(measured),None).plan(candidate,expansion));
        }
        attachment_and_clear(
            b,
            group,
            owner,
            safe_widget,
            scale,
            candidate,
            expansion,
            side,
            Stage::Propose,
        ).map_err(|e| e.plan(candidate,expansion))?;
        Ok(Request {
            owner,
            candidate,
            expansion,
            pin,
            side,
            top,
            bottom,
            width,
            began: Instant::now(),
            pending: true,
            settled: false,
            revision_key: 0,
        })
    }
}

unsafe fn attachment_and_clear(
    b: usize,
    group: usize,
    owner: usize,
    safe_widget: usize,
    scale: [f64; 2],
    candidate: Rect,
    expansion: Rect,
    side: u32,
    stage: Stage,
) -> Result<(), Reject> {
    let normalize = |r: Rect| Rect {
        left: r.left / scale[0],
        right: r.right / scale[0],
        top: r.top / scale[1],
        bottom: r.bottom / scale[1],
    };
    unsafe {
        // Confirm the group is a current unique child; every other visible
        // child must also have current, trustworthy, non-overlapping bounds.
        check_siblings(b, owner, group, safe_widget, scale, expansion, 0)?;
        let mut child = owner;
        let mut child_rect = normalize(projected(child, b).ok_or_else(|| Reject::new("AncestorBoundary","OwnerProjectionInvalid",0,owner))?);
        for depth in 0..LIMIT_CHAIN {
            let depth = depth + 1; // zero is reserved for the immediate owner
            let up = parent(child).ok_or_else(|| Reject::new("Attachment","ParentMissing",depth,child))?;
            let vt = peek::<usize>(up).ok_or_else(|| Reject::new("Attachment","TypeMissing",depth,up))?;
            let viewbox = vt == b + VIEWBOX
                && peek::<usize>(vt + 0x110) == Some(b + 0x0059_1830)
                && peek::<usize>(vt + 0x118) == Some(b + 0x0059_1860)
                && peek::<usize>(vt + 0x2e8) == Some(b + VIEWBOX_CHILD_ACCESS)
                && peek::<u32>(up + 0x58) == Some(SIZE_RAW);
            if up != safe_widget
                && vt != b + PANEL
                && !viewbox
                && !stack(up, b).is_some_and(|s| s.0 == VERTICAL)
            {
                return Err(Reject::new("AncestorType", "NoVerifiedContainerContract", depth, up));
            }
            if !clean(up) {
                return Err(Reject::new("AncestorDirty","NativeLayoutNotClean",depth,up));
            }
            let outer = normalize(projected(up, b).ok_or_else(|| Reject::new("AncestorBoundary","ProjectionInvalid",depth,up))?);
            let intrinsic = up != safe_widget && !viewbox && intrinsic_wrapper(up, side);
            if !ancestor_accepts(outer, child_rect, candidate, side, intrinsic, stage) {
                let detail = if !intrinsic { "FixedOrNonIntrinsicBoundary" }
                    else if stage == Stage::Verify { "NativeDidNotContainCandidate" }
                    else { "IntrinsicEdgesOrHeightMismatch" };
                return Err(Reject::new("AncestorBoundary",detail,depth,up).rects(Some(outer),Some(child_rect)));
            }
            check_siblings(b, up, child, safe_widget, scale, expansion, depth)?;
            if up == safe_widget {
                return Ok(());
            }
            child = up;
            child_rect = outer;
        }
    }
    Err(Reject::new("ChainDepth","SafeWidgetNotReached",LIMIT_CHAIN,owner))
}

// Exact plain AUTO panel only. Guard both the native extents and every
// child's effective visibility; an unknown or non-empty subtree blocks.
unsafe fn empty_panel(panel: usize, b: usize) -> bool {
    unsafe {
        if peek::<usize>(panel) != Some(b + PANEL)
            || !clean(panel)
            || peek::<u32>(panel + 0x58) != Some(AUTO)
            || peek::<u32>(panel + 0x5c) != Some(AUTO)
            || peek::<u16>(panel + 0xc0) != Some(0)
            || peek::<f32>(panel + 0x98) != Some(0.)
            || peek::<f32>(panel + 0x9c) != Some(0.)
        {
            return false;
        }
        if peek::<u32>(panel + 0x16c) == Some(0) {
            return true;
        }
        children(panel).is_some_and(|(list, n)| {
            (0..n).all(|i| {
                peek::<usize>(list + i * 8).is_some_and(|child| {
                    parent(child) == Some(panel) && visible(child) == Some(false)
                })
            })
        })
    }
}

unsafe fn check_siblings(
    b: usize,
    container: usize,
    child: usize,
    safe_widget: usize,
    scale: [f64; 2],
    expansion: Rect,
    depth: usize,
) -> Result<(), Reject> {
    unsafe {
        let base_fault=|kind,detail| Reject::new(kind,detail,depth,container);
        let (list, n) = children(container).ok_or_else(|| base_fault("Attachment","ChildVectorUnavailable"))?;
        let mut attached = 0;
        for i in 0..n {
            let p = peek::<usize>(list + i * 8)
                .ok_or_else(||base_fault("Attachment","ChildUnreadable").sibling(i,0,None,None))?;
            let sibling_fault=|kind,detail,visible,ready| base_fault(kind,detail).sibling(i,p,visible,ready);
            if parent(p) != Some(container) {
                return Err(sibling_fault("Attachment","ChildBacklinkMismatch",None,None));
            }
            if p == child {
                attached += 1;
            } else if visible(p).ok_or_else(||sibling_fault("Sibling","VisibilityUnknown",None,None))? {
                // An exact plain panel has no artwork of its own; an empty,
                // clean panel reserves no painted strip. A projected zero
                // rectangle on any other widget is not evidence of emptiness.
                if empty_panel(p, b) {
                    continue;
                }
                let (sibling_safe, _, _, ready) = guarded_chain(p, b).ok_or_else(||sibling_fault("Sibling","ProjectionChainUnverified",Some(true),None))?;
                // projected() has already mapped both into this safe
                // widget's common viewport; normalize both with group scale.
                if !ready || sibling_safe != safe_widget {
                    return Err(sibling_fault("Sibling",if !ready { "NativeLayoutNotClean" } else { "DifferentSafeWidget" },Some(true),Some(ready)));
                }
                let r = projected(p, b).ok_or_else(||sibling_fault("Sibling","ProjectionInvalid",Some(true),Some(true)))?;
                let bounds = Rect {
                    left: r.left / scale[0],
                    right: r.right / scale[0],
                    top: r.top / scale[1],
                    bottom: r.bottom / scale[1],
                };
                if !clear(bounds, expansion) {
                    return Err(sibling_fault("Sibling","Overlap",Some(true),Some(true)).sib_box(bounds));
                }
            }
        }
        if attached != 1 {
            return Err(base_fault("Attachment","TargetNotUnique"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(l: f64, r: f64) -> Rect {
        Rect {
            left: l,
            right: r,
            top: 50.,
            bottom: 150.,
        }
    }
    // P9R zh 20261219-233718-353-38864, frames 1693, 7165, 7842, 8049.
    // Projected rectangles in design units, including the original f32 residue.
    #[test]
    fn projected_pinned_edge_replays_native_ancestor_rejections() {
        let outer = Rect { left: 320., top: 182., right: 3776., bottom: 2126. };
        for (top, native_left, expanded_left, right) in [
            (1814., 3353.60009765625, 3305.60009765625, 3776.0000915527344),
            (1710., 3448.300048828125, 3406.300064086914, 3776.0000610351563),
            (1606., 3395.60009765625, 3353.60009765625, 3776.0000915527344),
        ] {
            let child = Rect { top, left: native_left, right, ..outer };
            let candidate = Rect { left: expanded_left, ..child };
            assert!(!contains(outer, candidate));
            let mirror = |r: Rect| Rect { left: -r.right, right: -r.left, ..r };
            for stage in [Stage::Propose, Stage::Verify] {
                let measured = if stage == Stage::Verify { candidate } else { child };
                assert!(ancestor_accepts(outer, measured, candidate, RIGHT, false, stage));
                assert!(ancestor_accepts(mirror(outer), mirror(measured), mirror(candidate), LEFT, false, stage));
            }
        }
    }

    #[test]
    fn pin_roundoff_never_permits_movement_or_other_overflow() {
        for stage in [Stage::Propose, Stage::Verify] {
            for side in [LEFT, RIGHT] {
                let outer = rect(0., 100.);
                let pinned = |d: f64| if side == RIGHT { rect(10., 100. + d) } else { rect(-d, 90.) };
                let p = pinned(0.0001);
                let accepts = |child, next| ancestor_accepts(outer, child, next, side, false, stage);
                assert!(accepts(p, p));
                assert!(!accepts(pinned(0.), p));
                assert!(!accepts(p, Rect { top: p.top - 0.00001, ..p }));
                assert!(!accepts(p, Rect { bottom: p.bottom + 0.00001, ..p }));
                let grown = if side == RIGHT {
                    Rect { left: -0.00001, ..p }
                } else {
                    Rect { right: 100.00001, ..p }
                };
                assert!(!accepts(p, grown));
                for d in [0.001, 1., f64::INFINITY] {
                    assert!(!accepts(pinned(d), pinned(d)));
                }
                assert!(!contains(outer, p));
                assert!(!clear(rect(20., 30.), rect(29.99999, 40.)));
            }
        }
    }


    #[test]
    fn p7_book_asks_for_42_only_on_the_free_side() {
        let (r, s) = bounds(
            RIGHT,
            1000.,
            rect(672.3, 1000.),
            rect(10., 1000.),
            369.7,
            327.7,
        )
        .unwrap();
        assert!(close(r.left, 630.3) && r.right == 1000. && close(s.right - s.left, 42.));
        assert_eq!((r.top, r.bottom), (50., 150.));
        assert!(
            bounds(
                RIGHT,
                1000.,
                rect(672.3, 1000.),
                rect(640., 1000.),
                369.7,
                327.7
            )
            .is_none()
        );
    }
    #[test]
    fn radio_no_extra_request_and_free_side_mirrors_left() {
        assert!(bounds(LEFT, 0., rect(0., 552.), rect(0., 800.), 397.4, 353.4).is_none());
        let (r, s) = bounds(LEFT, 100., rect(100., 200.), rect(10., 900.), 160., 100.).unwrap();
        assert_eq!((r.left, r.right, s.left, s.right), (100., 260., 200., 260.));
        assert!(!clear(rect(240., 270.), s) && clear(rect(260., 270.), s));
        assert!(!contains(rect(0., 250.), r));
    }
    #[test]
    fn remeasure_refuses_clamp_pin_drift_y_drift_or_expiry() {
        let now = Instant::now();
        let r = Request {
            owner: 5,
            candidate: rect(630.3, 1000.),
            expansion: rect(630.3, 672.3),
            pin: 1000.,
            side: RIGHT,
            top: 50.,
            bottom: 150.,
            width: 369.7,
            began: now,
            pending: true,
            settled: false,
            revision_key: 0,
        };
        assert!(r.reached(1000., 50., 150., 369.7, now));
        assert!(!r.reached(1000., 50., 150., 327.7, now));
        assert!(!r.reached(999., 50., 150., 369.7, now));
        assert!(!r.reached(1000., 50., 151., 369.7, now));
        assert!(!r.reached(1000., 50., 150., 369.7, now + TRIAL_TIME));
        let settled = Request {
            pending: false,
            settled: true,
            ..r
        };
        assert!(settled.reached(1000., 50., 150., 369.7, now + TRIAL_TIME));
        assert!(!settled.reached(999., 50., 150., 369.7, now + TRIAL_TIME));
        let refused = Request {
            pending: false,
            settled: false,
            revision_key: 42,
            ..r
        };
        assert!(refused.blocks(42, now + TRIAL_TIME));
        assert!(refused.blocks(43, now));
        assert!(!refused.blocks(43, now + TRIAL_TIME));
    }
    #[test]
    fn intrinsic_ancestors_can_grow_but_native_result_must_contain_the_candidate() {
        let stock = rect(3512.3, 3840.);
        let requested = rect(3470.3, 3840.);
        assert!(ancestor_accepts(
            stock,
            stock,
            requested,
            RIGHT,
            true,
            Stage::Propose
        ));
        assert!(!ancestor_accepts(
            stock,
            stock,
            requested,
            RIGHT,
            true,
            Stage::Verify
        ));
        assert!(ancestor_accepts(
            requested,
            requested,
            requested,
            RIGHT,
            true,
            Stage::Verify
        ));
        assert!(!ancestor_accepts(
            stock,
            stock,
            requested,
            RIGHT,
            false,
            Stage::Propose
        ));
        let off_anchor = rect(3512.3, 3839.);
        assert!(!ancestor_accepts(
            stock,
            off_anchor,
            requested,
            RIGHT,
            true,
            Stage::Propose
        ));
        assert!(!ancestor_accepts(
            stock,
            stock,
            Rect {
                top: stock.top - 1.,
                ..requested
            },
            RIGHT,
            true,
            Stage::Propose
        ));
    }

    #[test]
    fn intrinsic_growth_is_mirrored_and_leaves_sibling_clearance_authoritative() {
        let stock = rect(0., 327.7);
        let requested = rect(0., 369.7);
        let strip = rect(327.7, 369.7);
        assert!(ancestor_accepts(
            stock,
            stock,
            requested,
            LEFT,
            true,
            Stage::Propose
        ));
        assert!(clear(rect(400., 500.), strip));
        assert!(!clear(rect(350., 500.), strip));
        assert!(!ancestor_accepts(
            stock,
            stock,
            requested,
            RIGHT,
            true,
            Stage::Propose
        ));
    }

    // Coverage: same pinned family, changed text, real and stale swept strips,
    // wrong group despite roomy owner, strict first publication, both sides,
    // native pinned-side padding, wider actual group, and empty growth strip.
    fn width_request(side: u32, pin: f64, pending: bool) -> Request {
        let (candidate, expansion) = match side {
            RIGHT => (rect(pin - 369.7, pin + 11.), rect(pin - 369.7, pin - 327.7)),
            LEFT => (rect(pin - 11., pin + 369.7), rect(pin + 327.7, pin + 369.7)),
            _ => unreachable!(),
        };
        Request {
            owner: 5, candidate, expansion, pin, side, top: 50., bottom: 150.,
            width: 369.7, began: Instant::now(), pending, settled: !pending, revision_key: 71,
        }
    }

    fn width_native_plan(label: f64, pin: f64, room: f64) -> (f64, f64) {
        let mk = |id, k:f64, t:f64, top:f64| {
            let bottom = top + 40.;
            geometry::Row {
                id, epoch: 3, presence: Presence::Visible, order: Order::TextThenIcon,
                native: Rect { left: pin-k-t, right: pin, top, bottom },
                icon: Occupied { width:k, top, bottom },
                text: Occupied { width:t, top, bottom }, gap: 0., no_wrap: true,
            }
        };
        let rows = [mk(1,129.,120.,50.), mk(2,87.,label,100.)];
        let plan = geometry::native_axis(Input {
            epoch: 3, mode: Mode::Keyboard, anchor: Anchor::Right(pin),
            parent: Some(rect(pin-room,pin+11.)), safe_zone: Some(rect(0.,4000.)), rows: &rows,
        }, None);
        let Decision::Aligned { width, gap_end, .. } = plan else { panic!("expected aligned plan") };
        (width, gap_end)
    }

    #[test]
    fn p9r_width_settled_shrink_uses_same_axis_and_current_strip() {
        let pin=3776.;
        let safe=rect(0.,4000.);
        let r=width_request(RIGHT,pin,false);
        let (w0,a0)=width_native_plan(240.7,pin,369.7);
        let (w1,a1)=width_native_plan(200.7,pin,329.7);
        assert!(close(w0,369.7) && close(w1,329.7) && close(a0,3647.) && close(a1,a0));
        let g=rect(pin-w1,pin);
        let owner=rect(g.left,pin+11.);
        let c=r.for_current_layout(72,w1,287.7,g,owner,safe).unwrap();
        assert!(c.reached(pin,50.,150.,w1,r.began+TRIAL_TIME));
        assert!(close(c.candidate.left,pin-w1) && c.candidate.right==pin+11.);
        assert!(close(c.expansion.left,pin-w1) && close(c.expansion.right,pin-287.7));
        assert!(!clear(rect(3410.,3420.),r.expansion) && clear(rect(3410.,3420.),c.expansion));
        assert!(clear(rect(3470.,3475.),r.expansion) && !clear(rect(3470.,3475.),c.expansion));
        assert!(r.for_current_layout(72,w1,287.7,g,rect(g.left+1.,pin+11.),safe).is_none());
    }

    #[test]
    fn p9r_width_pending_must_observe_both_native_group_and_owner() {
        let pin=3776.;
        let safe=rect(0.,4000.);
        let r=width_request(RIGHT,pin,true);
        let g=rect(pin-369.7,pin);
        let o=r.candidate;
        assert!(r.for_current_layout(71,369.7,327.7,g,o,safe).is_some());
        let narrow=rect(pin-327.7,pin);
        assert!(r.reached(pin,50.,150.,369.7,r.began));
        assert!(r.for_current_layout(71,369.7,327.7,narrow,o,safe).is_none());
        assert!(r.awaiting_width(71,pin,50.,150.,327.7,r.began));
        assert!(!r.awaiting_width(71,pin,50.,150.,327.7,r.began+TRIAL_TIME));
        assert!(r.for_current_layout(72,369.7,327.7,g,o,safe).is_none());
        assert!(r.for_current_layout(71,329.7,287.7,g,o,safe).is_none());
        assert!(r.for_current_layout(71,369.7,327.7,g,rect(pin-329.7,pin+11.),safe).is_none());
        assert!(r.for_current_layout(71,369.7,327.7,g,o,rect(pin-320.,4000.)).is_none());
    }

    #[test]
    fn p9r_width_left_mirror_retains_real_overallocation_and_empty_strip() {
        let pin=90.;
        let safe=rect(0.,1000.);
        let r=width_request(LEFT,pin,false);
        let g=rect(pin,pin+355.);
        let o=rect(pin-11.,pin+355.);
        let c=r.for_current_layout(73,329.7,287.7,g,o,safe).unwrap();
        assert!(close(c.candidate.left,pin-11.) && close(c.candidate.right,g.right));
        assert!(!clear(rect(pin+340.,pin+350.),c.expansion)); // native really occupies this much
        let g2=rect(pin,pin+329.7);
        let v=r.for_current_layout(74,329.7,329.7,g2,o,safe).unwrap();
        assert!(close(v.expansion.left,v.expansion.right));
        assert!(clear(rect(v.expansion.left-1.,v.expansion.right+1.),v.expansion));
        assert!(r.for_current_layout(74,f64::NAN,329.7,g2,o,safe).is_none());
        assert!(r.for_current_layout(74,329.7,287.7,rect(pin+1.,pin+332.),o,safe).is_none());
        let moved=Rect { top:51.,..g2 };
        assert!(r.for_current_layout(74,329.7,287.7,moved,o,safe).is_none());
    }

    #[test]
    fn owner_native_anchor_padding_is_preserved_on_both_sides() {
        let (r, strip) =
            bounds(RIGHT, 420., rect(92.3, 435.), rect(0., 500.), 369.7, 327.7).unwrap();
        assert!(close(r.left, 50.3) && close(r.right, 435.) && close(strip.right, 92.3));
        let (l, strip) = bounds(LEFT, 80., rect(65., 407.7), rect(0., 500.), 369.7, 327.7).unwrap();
        assert!(close(l.left, 65.) && close(l.right, 449.7) && close(strip.left, 407.7));
        assert!(bounds(RIGHT, 440., rect(112.3, 435.), rect(0., 500.), 369.7, 327.7).is_none());
    }
    #[test]
    fn negotiation_expires_but_settled_alignment_lives_until_owner_changes() {
        let now = Instant::now();
        let mut r = Request {
            owner: 42,
            candidate: rect(0., 10.),
            expansion: rect(0., 1.),
            pin: 10.,
            side: RIGHT,
            top: 0.,
            bottom: 10.,
            width: 10.,
            began: now,
            pending: true,
            settled: false,
            revision_key: 0,
        };
        let late = now + TRIAL_TIME + Duration::from_millis(1);
        assert!(!r.invalidated(Some(42), now));
        assert!(r.invalidated(Some(42), late));
        r.pending = false;
        r.settled = true;
        assert!(!r.invalidated(Some(42), late));
        assert!(r.invalidated(Some(43), late));
        assert!(r.invalidated(None, now));
    }
    #[test]
    fn pending_waits_only_for_the_same_published_geometry_and_until_deadline() {
        let now = Instant::now();
        let r = Request {
            owner: 42,
            candidate: rect(3470.3, 3840.),
            expansion: rect(3470.3, 3512.3),
            pin: 3840.,
            side: RIGHT,
            top: 10.,
            bottom: 30.,
            width: 369.7,
            began: now,
            pending: true,
            settled: false,
            revision_key: 901,
        };
        assert!(r.awaiting_width(901, 3840., 10., 30., 327.7, now + Duration::from_millis(10)));
        assert!(!r.awaiting_width(902, 3840., 10., 30., 327.7, now));
        assert!(!r.awaiting_width(901, 3840., 10., 31., 327.7, now));
        assert!(!r.awaiting_width(901, 3840., 10., 30., 327.7, now + TRIAL_TIME));
        assert!(r.reached(3840., 10., 30., 369.7, now + Duration::from_millis(20)));
    }
}
