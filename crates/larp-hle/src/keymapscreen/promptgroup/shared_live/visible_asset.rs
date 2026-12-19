//! Horizontal asset-edge planner. All positions are in one native layout X space.
//! Asset ink is metadata from the same generated image, not a guessed key width
//! or a captured pixel. The planner never writes UI memory or changes the slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub(crate) left: f64,
    pub(crate) right: f64,
}

const EPS: f64 = 0.015;
const LAYOUT_EPS: f64 = 0.18;
const MAX_SHIFT: f64 = 24.0;
const MAX_ROWS: usize = 12;

impl Span {
    fn valid(self) -> bool {
        self.left.is_finite()
            && self.right.is_finite()
            && (0.015..=16384.).contains(&self.width())
    }

    pub(crate) fn width(self) -> f64 {
        self.right - self.left
    }

    pub(crate) fn shift(self, dx: f64) -> Self {
        Self { left: self.left + dx, right: self.right + dx }
    }

    fn contains(self, other: Self) -> bool {
        self.valid()
            && other.valid()
            && other.left + EPS >= self.left
            && other.right - EPS <= self.right
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    CapBeforeText,
    TextBeforeCap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    /// Width of this registered asset's native layout art box (design units).
    pub(crate) art_advance: f64,
    /// Independently read UIIcon+0x24c. The title rounds the fitted extent.
    pub(crate) desired: f64,
    /// UIIcon+0x244 is base fit: UIIcon+0x248 is the extra instance scale.
    pub(crate) fit: f64,
    pub(crate) instance: f64,
    /// UIIcon+0x254. The native sprite offset is half of this times instance.
    pub(crate) pad: f64,
}

/// Using the title's ordinary single-icon X geometry, project the exact asset
/// contour into an unmodified layout slot. Only invariant native fields are
/// modeled; the caller must first verify the live asset, chain and layout.
pub(crate) fn project(
    stock_slot: Span,
    asset_ink_x_twips: Span,
    m: Metrics,
) -> Option<Span> {
    if !stock_slot.valid()
        || !asset_ink_x_twips.valid()
        || !(1. ..=1024.).contains(&m.art_advance)
        || !(1. ..=1024.).contains(&m.desired)
        || !(0.125..=4.0).contains(&m.fit)
        || !(0.125..=4.0).contains(&m.instance)
        || !(0. ..=128.).contains(&m.pad)
        || (m.art_advance * m.fit - m.desired).abs() > 0.51
        || ((m.desired + m.pad) * m.instance - stock_slot.width()).abs() > 1.01
    {
        return None;
    }
    let art = Span {
        left: asset_ink_x_twips.left / 20.,
        right: asset_ink_x_twips.right / 20.,
    };
    if !(Span { left: 0., right: m.art_advance }).contains(art) {
        return None;
    }
    let base = stock_slot.left + 0.5 * m.instance * m.pad;
    let scale = m.fit * m.instance;
    let out = Span {
        left: base + scale * art.left,
        right: base + scale * art.right,
    };
    stock_slot.contains(out).then_some(out)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) id: u64,
    /// Both slots are unmodified native layout boxes from the same arrangement.
    pub(crate) cap_slot: Span,
    pub(crate) text_slot: Span,
    /// Intersected native parent/row/safe bounds, in that same X space.
    pub(crate) clip: Span,
    /// Projected asset ink, including any painted label inside the asset.
    pub(crate) ink: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Move {
    pub(crate) id: u64,
    /// Absolute X translation from unmodified native icon margin, not additive.
    pub(crate) dx: f32,
}

fn cap_edge(s: Span, order: Order) -> f64 {
    match order {
        Order::CapBeforeText => s.right,
        Order::TextBeforeCap => s.left,
    }
}

fn text_edge(s: Span, order: Order) -> f64 {
    match order {
        Order::CapBeforeText => s.left,
        Order::TextBeforeCap => s.right,
    }
}

fn gap(icon: f64, text: f64, order: Order) -> f64 {
    match order {
        Order::CapBeforeText => text - icon,
        Order::TextBeforeCap => icon - text,
    }
}

/// Align only the already-verified group's faces nearest the existing native
/// text gap. Pick the painted edge *nearest* the seam that already fits, so
/// the other caps move inward inside their own slots (toward the seam).
/// Keep native slot dimensions and text absolutely fixed. A single unverified
/// or unsafe row rejects the whole group, never half a column.
pub(crate) fn plan(order: Order, rows: &[Row]) -> Option<Vec<Move>> {
    if !(2..=MAX_ROWS).contains(&rows.len()) {
        return None;
    }
    let first = *rows.first()?;
    let slot_axis = cap_edge(first.cap_slot, order);
    let text_axis = text_edge(first.text_slot, order);
    let mut target = cap_edge(first.ink, order);
    for (i, r) in rows.iter().enumerate() {
        if r.id == 0
            || rows[..i].iter().any(|p| p.id == r.id)
            || !r.cap_slot.contains(r.ink)
            || !r.clip.contains(r.ink)
            || !r.clip.contains(r.text_slot)
            || (cap_edge(r.cap_slot, order) - slot_axis).abs() > LAYOUT_EPS
            || (text_edge(r.text_slot, order) - text_axis).abs() > LAYOUT_EPS
            || gap(cap_edge(r.cap_slot, order), text_edge(r.text_slot, order), order) < 0.0
        {
            return None;
        }
        let edge = cap_edge(r.ink, order);
        target = match order {
            Order::CapBeforeText => target.max(edge),
            Order::TextBeforeCap => target.min(edge),
        };
    }
    rows.iter().map(|r| {
        let edge = cap_edge(r.ink, order);
        let shift = target - edge;
        let dx = if shift.abs() <= EPS { 0. } else { shift as f32 };
        let moved = r.ink.shift(f64::from(dx));
        (shift.abs() <= MAX_SHIFT
            && (cap_edge(moved, order) - target).abs() <= EPS
            && r.cap_slot.contains(moved)
            && r.clip.contains(moved)
            && gap(cap_edge(moved, order), text_edge(r.text_slot, order), order) >= 0.)
            .then_some(Move { id: r.id, dx })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(left: f64, right: f64) -> Span { Span { left, right } }

    fn m(width: f64) -> Metrics {
        Metrics { art_advance: width, desired: width, fit: 1., instance: 1., pad: 0. }
    }

    fn row(id: u64, cap_slot: Span, text_slot: Span, ink: Span) -> Row {
        Row { id, cap_slot, text_slot, ink, clip: s(0., 3840.) }
    }

    fn radio_rows() -> [Row; 2] {
        let clip = s(2592., 3144.);
        [
            Row { clip, ..row(1, s(2592., 2728.), s(2744., 2800.),
                project(s(2592.,2728.),s(80.,2320.),m(136.)).unwrap()) },
            Row { clip, ..row(2, s(2664., 2728.), s(2744., 3017.4),
                project(s(2664.,2728.),s(50.,1230.),m(64.)).unwrap()) },
        ]
    }

    #[test]
    fn radio_explains_existing_screenshot_and_keeps_measured_widths() {
        let groups = radio_rows();
        assert_eq!(groups[1].ink.right-groups[0].ink.right, 17.5);
        let screenshot_scale = 2560./3840.;
        let predicted_diff = (groups[1].ink.right-groups[0].ink.right)*screenshot_scale;
        assert!((predicted_diff-12.).abs() < 0.5);
        let p = plan(Order::CapBeforeText, &groups).unwrap();
        assert_eq!(p, [Move{id:1,dx:17.5}, Move{id:2,dx:0.}]);
        assert_eq!(groups[0].ink.shift(f64::from(p[0].dx)).right, groups[1].ink.right);
        assert_eq!(groups[0].cap_slot.width(), 136.);
        assert_eq!(groups[1].cap_slot.width(), 64.);
        assert_eq!(groups[0].text_slot.left, groups[1].text_slot.left);
    }

    #[test]
    fn handles_text_first_without_using_any_anchor_or_key_name() {
        let rows = [
            row(10,s(500.,636.),s(405.,484.),s(504.,616.)),
            row(11,s(500.,564.),s(455.,484.),s(502.5,561.5)),
        ];
        assert_eq!(plan(Order::TextBeforeCap,&rows).unwrap(),
            [Move{id:10,dx:-1.5},Move{id:11,dx:0.}]);
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
    }

    #[test]
    fn measured_pad_and_fractional_fit_are_not_stock_or_screen_scale() {
        let fit = Metrics { art_advance:136.,desired:128.,fit:0.9375,instance:1.,pad:23. };
        let x = project(s(3623.,3774.),s(80.,2320.),fit).unwrap();
        assert_eq!(x,s(3638.25,3743.25));
        let other = Metrics{art_advance:96.,desired:90.,..fit};
        let y = project(s(3623.,3736.),s(80.,1520.),other).unwrap();
        assert_eq!(x.left,y.left);
        let rows = [
            row(1,s(3623.,3774.),s(3480.,3607.),x),
            row(2,s(3623.,3736.),s(3574.,3607.),y),
        ];
        assert!(plan(Order::TextBeforeCap,&rows).unwrap().iter().all(|p|p.dx==0.));
        let at_half = Metrics { instance:0.5, ..fit };
        let half = project(s(10.,85.5),s(80.,2320.),at_half).unwrap();
        assert_eq!(half,s(17.625,70.125));
    }

    #[test]
    fn deliberate_label_only_growth_keeps_existing_cap_axis() {
        let mut rows = radio_rows();
        let exact = plan(Order::CapBeforeText,&rows);
        rows[0].text_slot.right += 130.;
        rows[1].text_slot.right -= 80.;
        assert_eq!(plan(Order::CapBeforeText,&rows),exact);
    }

    #[test]
    fn reapplying_from_verified_stock_is_idempotent() {
        let orig = radio_rows();
        let p = plan(Order::CapBeforeText,&orig).unwrap();
        let mut recovered = orig;
        for (r, x) in recovered.iter_mut().zip(&p) {
            let dx = f64::from(x.dx);
            let live = r.ink.shift(dx);
            r.ink = live.shift(-dx);
        }
        assert_eq!(plan(Order::CapBeforeText,&recovered),Some(p));
    }

    #[test]
    fn bad_input_rejects_entire_group() {
        let mut rows = radio_rows();
        rows[1].id = rows[0].id;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        rows = radio_rows();
        rows[1].cap_slot.right -= 0.21;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        rows = radio_rows();
        rows[1].text_slot.left += 1.;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        rows = radio_rows();
        rows[0].ink.left = f64::NAN;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        assert_eq!(plan(Order::CapBeforeText,&radio_rows()[..1]),None);
    }

    #[test]
    fn rejects_unsafe_text_or_huge_shift_without_partial_output() {
        let mut rows = radio_rows();
        rows[0].text_slot.right = 3145.;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        rows = radio_rows();
        rows[0].ink.right -= 10.;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
        rows = radio_rows();
        rows[0].ink.left = 2591.;
        assert_eq!(plan(Order::CapBeforeText,&rows),None);
    }

    #[test]
    fn rejects_unknown_transform_in_place_of_guessing_asset_scale() {
        let cap = s(0.,136.);
        assert_eq!(project(cap,s(80.,2320.),Metrics{pad:f64::NAN,..m(136.)}),None);
        assert_eq!(project(cap,s(80.,2320.),Metrics{desired:64.,..m(136.)}),None);
        assert_eq!(project(s(0.,119.),s(80.,2320.),m(136.)),None);
        assert_eq!(project(cap,s(-40.,2320.),m(136.)),None);
        assert_eq!(project(cap,s(80.,2725.),m(136.)),None);
    }
}
