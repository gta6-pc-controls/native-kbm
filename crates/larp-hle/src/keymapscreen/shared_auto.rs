//! Pure same-pass planner for native single-line key-prompt columns.
//!
//! No hook in this module. In particular, none of the raw projected-position
//! caches from a previous UI pass are accepted as bounds or as row positions.
//! The eventual adapter must finish preflight before committing any placement.

pub(super) mod visible_replay;

const MAX_ROWS: usize = 12;
const LIMIT: f64 = 16_384.0;
// Only tolerate arithmetic roundoff; not one extra layout unit of overflow.
const EPS: f64 = 0.0005;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    fn valid(self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(|v| v.is_finite() && v.abs() <= LIMIT)
            && self.right > self.left
            && self.bottom > self.top
    }

    fn intersection(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn supports(self, r: Self) -> bool {
        r.left >= self.left - EPS
            && r.top >= self.top - EPS
            && r.right <= self.right + EPS
            && r.bottom <= self.bottom + EPS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    IconThenText,
    TextThenIcon,
}

#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Left(f64),
    Right(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Keyboard,
    Controller,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Visible,
    #[cfg_attr(not(test), allow(dead_code))]
    DisabledVisible,
    #[cfg_attr(not(test), allow(dead_code))]
    Hidden,
}

impl Presence {
    fn occupies_space(self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occupied {
    /// Natural native advance WITH native margins/insets, not artwork width.
    pub width: f64,
    /// Native placed widget's vertical footprint, including its margins.
    pub top: f64,
    pub bottom: f64,
}

impl Occupied {
    fn valid(self, row: Rect) -> bool {
        positive(self.width)
            && self.top.is_finite()
            && self.bottom.is_finite()
            && self.bottom > self.top
            && self.top >= row.top - EPS
            && self.bottom <= row.bottom + EPS
    }

    fn at(self, left: f64) -> Rect {
        Rect {
            left,
            top: self.top,
            right: left + self.width,
            bottom: self.bottom,
        }
    }

    fn ending(self, right: f64) -> Rect {
        // Preserve the shared edge even when width addition rounds off.
        Rect {
            left: right - self.width,
            top: self.top,
            right,
            bottom: self.bottom,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub id: u64,
    /// An identity for the current complete native measure/arrange pass.
    /// A video render frame is not enough; it may contain multiple passes.
    pub epoch: u64,
    pub presence: Presence,
    pub order: Order,
    pub native: Rect,
    pub icon: Occupied,
    pub text: Occupied,
    pub gap: f64,
    /// Reject rows where word-wrapping/reflow changes measurement semantics.
    pub no_wrap: bool,
}

pub struct Input<'a> {
    pub epoch: u64,
    pub mode: Mode,
    pub anchor: Anchor,
    /// Native bounded parent rectangle and ancestor safe zone, preconverted
    /// by the caller into the SAME current-pass coordinate space as the row.
    pub parent: Option<Rect>,
    pub safe_zone: Option<Rect>,
    pub rows: &'a [Row],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFits {
    Yes,
    No,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Controller,
    BoundsUnknown,
    UnusableBounds,
    MixedOrStaleSnapshot,
    NotSingleLine,
    NotAColumn,
    InsufficientWidth,
    OutOfBounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub id: u64,
    pub icon: Rect,
    pub text: Rect,
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Native {
        reason: Reason,
        fits: NativeFits,
    },
    Aligned {
        epoch: u64,
        /// The gap starts between the two occupied boxes, with actual
        /// layout padding kept as part of their native advances.
        gap_start: f64,
        gap_end: f64,
        width: f64,
        placements: Vec<Placement>,
    },
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0 && v <= LIMIT
}

fn stock_fit(bounds: Rect, rows: &[Row]) -> NativeFits {
    let mut saw_a_row = false;
    for row in rows.iter().filter(|r| r.presence.occupies_space()) {
        if !row.native.valid() {
            return NativeFits::Unknown;
        }
        saw_a_row = true;
    }
    if !saw_a_row {
        NativeFits::Unknown
    } else if rows
        .iter()
        .filter(|r| r.presence.occupies_space())
        .all(|r| bounds.supports(r.native))
    {
        NativeFits::Yes
    } else {
        NativeFits::No
    }
}

pub fn decide(input: Input<'_>) -> Decision {
    let (Some(parent), Some(safe_zone)) = (input.parent, input.safe_zone) else {
        return Decision::Native {
            reason: Reason::BoundsUnknown,
            fits: NativeFits::Unknown,
        };
    };
    if !parent.valid() || !safe_zone.valid() {
        return Decision::Native {
            reason: Reason::UnusableBounds,
            fits: NativeFits::Unknown,
        };
    }
    let bounds = parent.intersection(safe_zone);
    if !bounds.valid() {
        return Decision::Native {
            reason: Reason::UnusableBounds,
            fits: NativeFits::No,
        };
    }
    if input.rows.is_empty() || input.rows.len() > MAX_ROWS {
        return Decision::Native {
            reason: Reason::NotAColumn,
            fits: NativeFits::Unknown,
        };
    }
    // Reject an incomplete/recycled row graph before using even its native
    // geometry as a fallback-size verdict.
    if input.epoch == 0
        || input.rows.iter().enumerate().any(|(n, r)| {
            r.epoch != input.epoch || r.id == 0 || input.rows[..n].iter().any(|s| s.id == r.id)
        })
    {
        return Decision::Native {
            reason: Reason::MixedOrStaleSnapshot,
            fits: NativeFits::Unknown,
        };
    }
    let native = |reason| Decision::Native {
        reason,
        fits: stock_fit(bounds, input.rows),
    };
    if input.mode == Mode::Controller {
        return native(Reason::Controller);
    }
    let mut visible = input
        .rows
        .iter()
        .filter(|r| r.presence.occupies_space())
        .peekable();
    let Some(first) = visible.peek() else {
        return native(Reason::NotAColumn);
    };
    let (order, gap) = (first.order, first.gap);
    if !gap.is_finite() || gap < 0.0 || gap > LIMIT {
        return native(Reason::NotAColumn);
    }
    let mut max_icon = 0.0_f64;
    let mut max_text = 0.0_f64;
    let mut count = 0;
    for r in visible {
        if !r.no_wrap {
            return native(Reason::NotSingleLine);
        }
        if r.order != order
            || !r.gap.is_finite()
            || (r.gap - gap).abs() > EPS
            || !r.native.valid()
            || !r.icon.valid(r.native)
            || !r.text.valid(r.native)
        {
            return native(Reason::NotAColumn);
        }
        max_icon = max_icon.max(r.icon.width);
        max_text = max_text.max(r.text.width);
        count += 1;
    }
    if count < 2 {
        return native(Reason::NotAColumn);
    }

    let width = max_icon + gap + max_text;
    let (available, left) = match input.anchor {
        Anchor::Left(pin) if pin >= bounds.left && pin <= bounds.right => (bounds.right - pin, pin),
        Anchor::Right(pin) if pin >= bounds.left && pin <= bounds.right => {
            (pin - bounds.left, pin - width)
        }
        _ => return native(Reason::OutOfBounds),
    };
    if !positive(width) || width - available > EPS {
        return native(Reason::InsufficientWidth);
    }
    let gap_start = left
        + if order == Order::IconThenText {
            max_icon
        } else {
            max_text
        };
    let gap_end = gap_start + gap;
    let mut placements = Vec::with_capacity(count);
    for r in input.rows.iter().filter(|r| r.presence.occupies_space()) {
        let (icon, text) = if order == Order::IconThenText {
            (r.icon.ending(gap_start), r.text.at(gap_end))
        } else {
            (r.icon.at(gap_end), r.text.ending(gap_start))
        };
        if !bounds.supports(icon) || !bounds.supports(text) || !icon.valid() || !text.valid() {
            // No placements escape for either row in a rejected group.
            return native(Reason::OutOfBounds);
        }
        placements.push(Placement {
            id: r.id,
            icon,
            text,
        });
    }
    Decision::Aligned {
        epoch: input.epoch,
        gap_start,
        gap_end,
        width,
        placements,
    }
}

/// Horizontal-only adapter for a native row which can move as a whole.
/// For the common case (icon at the pinned side) the axis uses only the
/// measured key column. When text is pinned, reserve the same native
/// column width across label changes; expand only if it is needed to fit.
pub(super) fn native_axis(input: Input<'_>, previous_width: Option<f64>) -> Decision {
    let mut result = decide(Input { ..input });
    let Decision::Aligned { gap_start, gap_end, width, placements, .. } = &mut result else {
        return result;
    };
    let reject = |reason| Decision::Native {
        reason,
        fits: match (input.parent, input.safe_zone) {
            (Some(a), Some(b)) => stock_fit(a.intersection(b), input.rows),
            _ => NativeFits::Unknown,
        },
    };
    let first = input.rows.iter().find(|r| r.presence.occupies_space()).unwrap();
    let icon_pinned = matches!((input.anchor, first.order),
        (Anchor::Left(_), Order::IconThenText) | (Anchor::Right(_), Order::TextThenIcon));
    if icon_pinned {
        return result;
    }
    let bounds = input.parent.unwrap().intersection(input.safe_zone.unwrap());
    let room = match input.anchor {
        Anchor::Left(pin) => bounds.right - pin,
        Anchor::Right(pin) => pin - bounds.left,
    };
    let reserved = previous_width.filter(|v| positive(*v))
        .map_or(*width, |v| v.max(*width).min(room));
    let slack = (reserved - *width).max(0.0);
    let dx = if matches!(input.anchor, Anchor::Left(_)) { slack } else { -slack };
    *gap_start += dx;
    *gap_end += dx;
    *width += slack;
    for p in placements {
        for x in [&mut p.icon, &mut p.text] {
            x.left += dx;
            x.right += dx;
            if !bounds.supports(*x) {
                return reject(Reason::OutOfBounds);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    const EPOCH: u64 = 4;

    fn rect(l: f64, t: f64, r: f64, b: f64) -> Rect {
        Rect {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    fn row(id: u64, order: Order, x: f64, y: f64, h: f64, icon: f64, text: f64, gap: f64) -> Row {
        // Native placement occupies the sum for this row, not the separate
        // maxima across rows. Match the recorded sampler geometry.
        Row {
            id,
            epoch: EPOCH,
            order,
            presence: Presence::Visible,
            no_wrap: true,
            gap,
            native: rect(x, y, x + icon + text + gap, y + h),
            icon: Occupied {
                width: icon,
                top: y + 4.0,
                bottom: y + h - 4.0,
            },
            text: Occupied {
                width: text,
                top: y + 3.0,
                bottom: y + h - 3.0,
            },
        }
    }

    fn evaluate(rows: &[Row], anchor: Anchor, bounds: Rect) -> Decision {
        decide(Input {
            epoch: EPOCH,
            mode: Mode::Keyboard,
            anchor,
            parent: Some(bounds),
            safe_zone: Some(rect(0.0, 0.0, 3840.0, 2160.0)),
            rows,
        })
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < EPS, "{a} != {b}");
    }

    #[test]
    fn native_axis_stays_put_as_labels_change_in_both_orders_and_anchors() {
        let bounds = rect(50., 0., 550., 400.);
        for (anchor, pin) in [(Anchor::Left(50.), 50.), (Anchor::Right(550.), 550.)] {
            for order in [Order::IconThenText, Order::TextThenIcon] {
                let run = |short, long, previous| {
                    let rows = [
                        row(1, order, 80., 30., 36., 72., short, 16.),
                        row(2, order, 80., 66., 36., 136., long, 16.),
                    ];
                    native_axis(Input { epoch: EPOCH, mode: Mode::Keyboard, anchor,
                        parent: Some(bounds), safe_zone: Some(bounds), rows: &rows }, previous)
                };
                let Decision::Aligned { gap_start, gap_end, placements, width, .. } = run(95., 187., None)
                    else { panic!("expected native-axis placement") };
                let Decision::Aligned { gap_start: next_start, gap_end: next_end, .. } =
                    run(180., 115., Some(width)) else { panic!("expected identical axis") };
                close(gap_start, next_start);
                close(gap_end, next_end);
                close(gap_end - gap_start, 16.);
                for p in placements {
                    assert!(bounds.supports(p.icon) && bounds.supports(p.text));
                    match order {
                        Order::IconThenText => { close(p.icon.right, gap_start); close(p.text.left, gap_end); }
                        Order::TextThenIcon => { close(p.text.right, gap_start); close(p.icon.left, gap_end); }
                    }
                }
                let edge = match anchor {
                    Anchor::Left(_) if order == Order::IconThenText => gap_start - 136.,
                    Anchor::Right(_) if order == Order::TextThenIcon => gap_end + 136.,
                    Anchor::Left(_) => gap_end + 136. - width,
                    Anchor::Right(_) => gap_start - 136. + width,
                };
                close(edge, pin);
            }
        }
    }

    #[test]
    fn native_axis_never_exceeds_offer_or_forces_wrap() {
        let bounds = rect(0., 0., 260., 300.);
        let o = Order::TextThenIcon;
        let mut rows = [row(1, o, 0., 30., 30., 72., 85., 16.),
                        row(2, o, 0., 60., 30., 120., 90., 16.)];
        let run = |rows: &[Row]| native_axis(Input { epoch: EPOCH, mode: Mode::Keyboard,
            anchor: Anchor::Left(0.), parent: Some(bounds), safe_zone: Some(bounds), rows }, Some(1000.));
        assert!(matches!(run(&rows), Decision::Aligned { width, .. } if width == 260.));
        rows[1].text.width = 140.;
        assert!(matches!(run(&rows), Decision::Native { reason: Reason::InsufficientWidth, .. }));
        rows[1].no_wrap = false;
        assert!(matches!(run(&rows), Decision::Native { reason: Reason::NotSingleLine, .. }));
    }


    #[test]
    fn right_anchored_four_row_resize_replans_once_from_native_boxes() {
        // Reconstruct the observed same-order, 104-unit-pitch cluster with
        // representative native advances and text widths, not final pixels
        // or a claim to have observed its live row identities.
        let bounds = rect(2980., 1520., 3776., 2126.);
        let order = Order::TextThenIcon;
        let cap_width = [87., 87., 155., 87.];
        let label_width = [100., 195., 95., 100.];
        let rows = std::array::from_fn::<_, 4, _>(|i| {
            row(i as u64 + 1, order, 3776. - cap_width[i] - label_width[i],
                1618. + i as f64 * 104., 104., cap_width[i], label_width[i], 0.)
        });
        let run = || native_axis(Input { epoch: EPOCH, mode: Mode::Keyboard,
            anchor: Anchor::Right(3776.), parent: Some(bounds), safe_zone: Some(bounds), rows: &rows }, None);
        let answer = run();
        let Decision::Aligned { gap_start, gap_end, placements, .. } = &answer else {
            panic!("model rows should align");
        };
        close(*gap_start, 3621.);
        close(*gap_end, 3621.);
        for (i, place) in placements.iter().enumerate() {
            close(place.icon.left, *gap_end);
            close(place.text.right, *gap_start);
            close(place.icon.top, rows[i].icon.top);
            close(3776. - place.icon.right, 155. - cap_width[i]);
            close(place.icon.right - place.icon.left, cap_width[i]);
        }
        assert_eq!(run(), answer, "do not accumulate margin from any old revision");
    }
    #[test]
    fn water_replay_moves_narrow_cap_inward_and_leaves_vertical_placement() {
        let o = Order::TextThenIcon;
        let rows = [
            row(1, o, 3561.7, 2022., 104., 117., 135.3, 0.),
            row(2, o, 3485.7, 1918., 104., 155., 135.3, 0.),
        ];
        let res = evaluate(&rows, Anchor::Right(3776.), rect(320., 182., 3776., 2126.));
        let Decision::Aligned {
            gap_start,
            gap_end,
            width,
            placements,
            ..
        } = res
        else {
            panic!("{res:?}")
        };
        close(width, 290.3);
        close(gap_start, 3621.);
        close(gap_end, 3621.);
        close(placements[0].icon.right, 3738.);
        close(placements[1].icon.right, 3776.);
        close(placements[0].text.right, placements[1].text.right);
        close(placements[0].icon.top, rows[0].icon.top);
        close(placements[1].text.bottom, rows[1].text.bottom);
    }

    #[test]
    fn map_replay_keeps_the_disabled_visible_row_and_aligns_all_five() {
        let o = Order::TextThenIcon;
        let mut rows = [
            row(1, o, 3380.3, 1814., 104., 155., 240.7, 0.),
            row(2, o, 3553.7, 2022., 104., 87., 135.3, 0.),
            row(3, o, 3327.6, 1918., 104., 155., 293.4, 0.),
            row(4, o, 3418.3, 1606., 104., 117., 240.7, 0.),
            row(5, o, 3454.4, 1710., 104., 117., 204.6, 0.),
        ];
        rows[4].presence = Presence::DisabledVisible;
        let res = evaluate(&rows, Anchor::Right(3776.), rect(320., 182., 3776., 2126.));
        let Decision::Aligned {
            gap_start,
            width,
            placements,
            ..
        } = res
        else {
            panic!("{res:?}")
        };
        close(width, 448.4);
        close(gap_start, 3621.);
        assert_eq!(placements.len(), 5);
        for p in &placements {
            close(p.text.right, 3621.);
            close(p.icon.left, 3621.);
        }
        close(placements[1].icon.right, 3708.);
    }

    #[test]
    fn radio_replay_uses_both_maxima_not_current_longest_row() {
        let o = Order::IconThenText;
        let rows = [
            row(1, o, 2592., 92., 88., 136., 115.3, 16.),
            row(2, o, 2592., 180., 88., 64., 273.4, 16.),
        ];
        let res = evaluate(&rows, Anchor::Left(2592.), rect(2592., 64., 3144., 296.));
        let Decision::Aligned {
            gap_start,
            gap_end,
            width,
            placements,
            ..
        } = res
        else {
            panic!("{res:?}")
        };
        close(width, 425.4);
        close(gap_start, 2728.);
        close(gap_end, 2744.);
        close(placements[0].icon.left, 2592.);
        close(placements[1].icon.left, 2664.);
        close(placements[1].text.right, 3017.4);
    }

    #[test]
    fn width_boundary_distinguishes_native_fit_from_native_overflow() {
        let o = Order::IconThenText;
        // Exact independent maxima are 320 + 16 + 120 = 456; native
        // rows individually use only 386 and 216.
        let rows = [
            row(1, o, 1., 10., 40., 320., 50., 16.),
            row(2, o, 1., 50., 40., 80., 120., 16.),
        ];
        for w in [456., 457.] {
            assert!(matches!(
                evaluate(&rows, Anchor::Left(1.), rect(1., 0., 1. + w, 100.)),
                Decision::Aligned { .. }
            ));
        }
        for w in [455., 455.99] {
            assert_eq!(
                evaluate(&rows, Anchor::Left(1.), rect(1., 0., 1. + w, 100.)),
                Decision::Native {
                    reason: Reason::InsufficientWidth,
                    fits: NativeFits::Yes
                }
            );
        }
        assert_eq!(
            evaluate(&rows, Anchor::Left(1.), rect(1., 0., 380., 100.)),
            Decision::Native {
                reason: Reason::InsufficientWidth,
                fits: NativeFits::No
            }
        );
    }

    #[test]
    fn hidden_or_controller_restores_native_then_key_rebind_recalculates() {
        let o = Order::TextThenIcon;
        let bounds = rect(100., 0., 600., 200.);
        let mut rows = [
            row(1, o, 340., 10., 40., 140., 120., 0.),
            row(2, o, 400., 50., 40., 80., 120., 0.),
        ];
        let before = evaluate(&rows, Anchor::Right(600.), bounds);
        rows[0].presence = Presence::Hidden;
        assert_eq!(
            evaluate(&rows, Anchor::Right(600.), bounds),
            Decision::Native {
                reason: Reason::NotAColumn,
                fits: NativeFits::Yes
            }
        );
        rows[0].presence = Presence::Visible;
        assert_eq!(
            decide(Input {
                epoch: EPOCH,
                mode: Mode::Controller,
                anchor: Anchor::Right(600.),
                parent: Some(bounds),
                safe_zone: Some(bounds),
                rows: &rows
            }),
            Decision::Native {
                reason: Reason::Controller,
                fits: NativeFits::Yes
            }
        );
        rows[0].icon.width = 200.;
        rows[0].native.left = 280.;
        let after = evaluate(&rows, Anchor::Right(600.), bounds);
        assert_ne!(before, after);
        let Decision::Aligned { gap_start, .. } = after else {
            panic!("{after:?}")
        };
        close(gap_start, 400.);
    }

    #[test]
    fn safe_zone_intersection_and_vertical_overflow_do_not_apply_partially() {
        let o = Order::IconThenText;
        let rows = [
            row(1, o, 100., 25., 40., 130., 90., 16.),
            row(2, o, 100., 75., 40., 60., 130., 16.),
        ];
        let bounds = rect(100., 0., 1000., 200.);
        let make = |safe_zone| {
            decide(Input {
                epoch: EPOCH,
                mode: Mode::Keyboard,
                anchor: Anchor::Left(100.),
                parent: Some(bounds),
                safe_zone,
                rows: &rows,
            })
        };
        assert_eq!(
            make(None),
            Decision::Native {
                reason: Reason::BoundsUnknown,
                fits: NativeFits::Unknown
            }
        );
        assert_eq!(
            make(Some(rect(80., 0., 350., 200.))),
            Decision::Native {
                reason: Reason::InsufficientWidth,
                fits: NativeFits::Yes
            }
        );
        assert_eq!(
            make(Some(rect(80., 0., 800., 110.))),
            Decision::Native {
                reason: Reason::OutOfBounds,
                fits: NativeFits::No
            }
        );
        assert_eq!(
            make(Some(rect(109., 0., 800., 200.))),
            Decision::Native {
                reason: Reason::OutOfBounds,
                fits: NativeFits::No
            }
        );
        assert!(matches!(
            make(Some(rect(80., 0., 800., 130.))),
            Decision::Aligned { .. }
        ));
    }

    #[test]
    fn refuses_mixed_epoch_and_paragraph_wrap_or_duplicate_row() {
        let o = Order::IconThenText;
        let mut rows = [
            row(1, o, 100., 25., 40., 130., 90., 16.),
            row(2, o, 100., 75., 40., 60., 130., 16.),
        ];
        let bounds = rect(100., 0., 1000., 200.);
        rows[1].epoch = EPOCH + 1;
        assert_eq!(
            evaluate(&rows, Anchor::Left(100.), bounds),
            Decision::Native {
                reason: Reason::MixedOrStaleSnapshot,
                fits: NativeFits::Unknown
            }
        );
        rows[1].epoch = EPOCH;
        rows[1].id = 1;
        assert_eq!(
            evaluate(&rows, Anchor::Left(100.), bounds),
            Decision::Native {
                reason: Reason::MixedOrStaleSnapshot,
                fits: NativeFits::Unknown
            }
        );
        rows[1].id = 2;
        rows[1].no_wrap = false;
        assert_eq!(
            evaluate(&rows, Anchor::Left(100.), bounds),
            Decision::Native {
                reason: Reason::NotSingleLine,
                fits: NativeFits::Yes
            }
        );
    }
}
