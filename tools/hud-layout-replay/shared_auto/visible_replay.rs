//! Visible-boundary planner and final-draw acceptance in output pixels.
use super::{EPS, MAX_ROWS, Order, Rect};

#[derive(Clone, Copy)]
pub(in crate::keymapscreen) struct Visible {
    pub(in crate::keymapscreen) id: u64,
    /// A common capture/native measure generation, not a retained box ID.
    pub(in crate::keymapscreen) epoch: u64,
    pub(in crate::keymapscreen) order: Order,
    pub(in crate::keymapscreen) cap: Rect,
    pub(in crate::keymapscreen) text: Rect,
    pub(in crate::keymapscreen) clip: Rect,
}

#[derive(Clone, Copy)]
pub(in crate::keymapscreen) struct Move {
    pub(in crate::keymapscreen) id: u64,
    pub(in crate::keymapscreen) cap_dx: f64,
    pub(in crate::keymapscreen) text_dx: f64,
}

#[derive(Debug, PartialEq)]
pub(in crate::keymapscreen) struct Residual {
    pub(in crate::keymapscreen) cap: f64,
    pub(in crate::keymapscreen) text: f64,
    pub(in crate::keymapscreen) gap: f64,
}

fn translated(r: Rect, dx: f64) -> Rect {
    Rect {
        left: r.left + dx,
        right: r.right + dx,
        ..r
    }
}

fn edges(v: Visible) -> (f64, f64) {
    match v.order {
        Order::IconThenText => (v.cap.right, v.text.left),
        Order::TextThenIcon => (v.cap.left, v.text.right),
    }
}

fn targets(text_axis: f64, gap: f64, order: Order) -> (f64, f64) {
    let cap_axis = match order {
        Order::IconThenText => text_axis - gap,
        Order::TextThenIcon => text_axis + gap,
    };
    (cap_axis, text_axis)
}

fn sample_valid(row: Visible, epoch: u64, order: Order) -> bool {
    row.epoch == epoch
        && row.order == order
        && row.cap.valid()
        && row.text.valid()
        && row.clip.valid()
}

pub(in crate::keymapscreen) fn plan(
    rows: &[Visible],
    epoch: u64,
    text_axis: f64,
    gap: f64,
) -> Option<Vec<Move>> {
    let order = rows.first()?.order;
    if !(2..=MAX_ROWS).contains(&rows.len())
        || !text_axis.is_finite()
        || !gap.is_finite()
        || gap < 0.0
    {
        return None;
    }
    let (cap_axis, text_axis) = targets(text_axis, gap, order);
    let mut out = Vec::with_capacity(rows.len());
    for &row in rows {
        if !sample_valid(row, epoch, order) || out.iter().any(|m: &Move| m.id == row.id) {
            return None;
        }
        let (cap, text) = edges(row);
        let cap_dx = cap_axis - cap;
        let text_dx = text_axis - text;
        let corrected_cap = translated(row.cap, cap_dx);
        let corrected_text = translated(row.text, text_dx);
        if !corrected_cap.valid()
            || !corrected_text.valid()
            || !row.clip.supports(corrected_cap)
            || !row.clip.supports(corrected_text)
        {
            return None;
        }
        out.push(Move {
            id: row.id,
            cap_dx,
            text_dx,
        });
    }
    Some(out)
}

/// Re-run on the observed post-render geometry, not the planner's targets or
/// the widgets' layout boxes. Report the three residuals in the same units.
pub(in crate::keymapscreen) fn check(
    row: Visible,
    epoch: u64,
    text_axis: f64,
    gap: f64,
) -> Option<Residual> {
    if !sample_valid(row, epoch, row.order)
        || !text_axis.is_finite()
        || !gap.is_finite()
        || gap < 0.0
        || !row.clip.supports(row.cap)
        || !row.clip.supports(row.text)
    {
        return None;
    }
    let (want_cap, want_text) = targets(text_axis, gap, row.order);
    let (cap, text) = edges(row);
    let actual_gap = match row.order {
        Order::IconThenText => text - cap,
        Order::TextThenIcon => cap - text,
    };
    Some(Residual {
        cap: cap - want_cap,
        text: text - want_text,
        gap: actual_gap - gap,
    })
}

// A retained widget rectangle is not a paint transform. These values must be
// read from the live draw instance; fitting and declared advance are separate.
#[derive(Clone, Copy, Debug)]
pub(in crate::keymapscreen) struct PaintTransform {
    pub(in crate::keymapscreen) origin: [f64; 2],
    pub(in crate::keymapscreen) scale: [f64; 2],
}
impl PaintTransform {
    pub(in crate::keymapscreen) fn map(self, local: Rect) -> Option<Rect> {
        if !local.valid()
            || !self.origin.into_iter().all(f64::is_finite)
            || !self.scale.into_iter().all(|s| s.is_finite() && s > 0.)
        {
            return None;
        }
        let projected = Rect {
            left: self.origin[0] + self.scale[0] * local.left,
            top: self.origin[1] + self.scale[1] * local.top,
            right: self.origin[0] + self.scale[0] * local.right,
            bottom: self.origin[1] + self.scale[1] * local.bottom,
        };
        projected.valid().then_some(projected)
    }

    pub(in crate::keymapscreen) fn then(self, destination: Self) -> Self {
        Self {
            origin: [0, 1].map(|i| destination.origin[i] + destination.scale[i] * self.origin[i]),
            scale: [0, 1].map(|i| destination.scale[i] * self.scale[i]),
        }
    }

    // Coordinates are native UI-plane pixels at entry, output pixels at exit.
    // The use site must resolve the plane to the exact compositor draw and
    // take the post-letterbox viewport, not the requested mode or window size.
    pub(in crate::keymapscreen) fn plane_to_output(
        plane: [u32; 2],
        viewport: Rect,
        output: [u32; 2],
    ) -> Option<Self> {
        if plane.contains(&0)
            || output.contains(&0)
            || !viewport.valid()
            || viewport.left < 0.
            || viewport.top < 0.
            || viewport.right > f64::from(output[0])
            || viewport.bottom > f64::from(output[1])
        {
            return None;
        }
        Some(Self {
            origin: [viewport.left, viewport.top],
            scale: [
                (viewport.right - viewport.left) / f64::from(plane[0]),
                (viewport.bottom - viewport.top) / f64::from(plane[1]),
            ],
        })
    }

    // Native fit and centering are independent of the art's visible outline.
    pub(in crate::keymapscreen) fn icon_child(fit: f64, base: f64, pad: [f64; 2]) -> Option<Self> {
        let scale = fit * base;
        (fit > 0.0 && base > 0.0 && scale.is_finite() && pad.into_iter().all(f64::is_finite))
            .then_some(Self {
                origin: pad.map(|p| p * 0.5 * fit),
                scale: [scale; 2],
            })
    }
}

#[cfg(test)]
fn projected_axis(origin: f64, to_viewport: f64, fit: f64, base: f64, pad: f64, art: f64) -> f64 {
    origin + to_viewport * (0.5 * fit * pad + fit * base * art)
}

#[cfg(test)]
fn rect(l: f64, t: f64, r: f64, b: f64) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}
#[cfg(test)]
fn radio() -> [Visible; 2] {
    let clip = rect(1600., 48., 2010., 195.);
    [
        Visible {
            id: 1,
            epoch: 4651,
            order: Order::IconThenText,
            cap: rect(1731., 72., 1804., 108.),
            text: rect(1833., 77., 1897., 107.),
            clip,
        },
        Visible {
            id: 2,
            epoch: 4651,
            order: Order::IconThenText,
            cap: rect(1778., 130., 1816., 168.),
            text: rect(1833., 135., 1981., 166.),
            clip,
        },
    ]
}
#[cfg(test)]
fn apply(row: Visible, m: Move, epoch: u64) -> Visible {
    assert_eq!(row.id, m.id);
    Visible {
        epoch,
        cap: translated(row.cap, m.cap_dx),
        text: translated(row.text, m.text_dx),
        ..row
    }
}

#[test]
fn native_projection_reconciles_radio_padding_with_captured_ink_not_row_width() {
    let viewport = 2.0 / 3.0;
    // A 136-unit declared Space slot paints to 116; 64-unit E paints to
    // 61.5. The source contours reproduce the observed 12px differential.
    let projected_space_padding = projected_axis(0., viewport, 1., 1., 0., 136. - 116.);
    let projected_e_padding = projected_axis(0., viewport, 1., 1., 0., 64. - 61.5);
    assert!((projected_space_padding - projected_e_padding - 12.).abs() < 0.5);
    let [space, e] = radio();
    assert_eq!(
        check(space, 4651, 1833., 17.),
        Some(Residual {
            cap: -12.,
            text: 0.,
            gap: 12.
        })
    );
    assert_eq!(
        check(e, 4651, 1833., 17.),
        Some(Residual {
            cap: 0.,
            text: 0.,
            gap: 0.
        })
    );
}

#[test]
fn plan_and_verifier_share_both_actual_edges_and_preserve_y_in_both_orders() {
    for mirrored in [false, true] {
        let mut rows = radio();
        let axis = if mirrored {
            let mirror = |r: Rect| rect(3840. - r.right, r.top, 3840. - r.left, r.bottom);
            for row in &mut rows {
                row.order = Order::TextThenIcon;
                row.cap = mirror(row.cap);
                row.text = mirror(row.text);
                row.clip = mirror(row.clip);
            }
            3840. - 1833.
        } else {
            1833.
        };
        let moves = plan(&rows, 4651, axis, 17.).unwrap();
        assert!((moves[0].cap_dx - if mirrored { -12. } else { 12. }).abs() <= EPS);
        for (r, m) in rows.into_iter().zip(moves) {
            assert_eq!(m.text_dx, 0.);
            let seen = apply(r, m, 4652);
            assert_eq!([seen.cap.top, seen.cap.bottom], [r.cap.top, r.cap.bottom]);
            assert_eq!(
                [seen.text.top, seen.text.bottom],
                [r.text.top, r.text.bottom]
            );
            assert_eq!(
                check(seen, 4652, axis, 17.),
                Some(Residual {
                    cap: 0.,
                    text: 0.,
                    gap: 0.
                })
            );
            assert!(check(seen, 4651, axis, 17.).is_none());
        }
    }
}

#[test]
fn rejects_mixed_passes_or_any_clip_overflow_as_a_whole_group() {
    let mut rows = radio();
    rows[1].epoch += 1;
    assert!(plan(&rows, 4651, 1833., 17.).is_none());
    rows[1].epoch = 4651;
    rows[0].clip.right = 1815.;
    assert!(plan(&rows, 4651, 1833., 17.).is_none());
    assert!(plan(&radio(), 4651, 1833., -1.).is_none());
    assert!(plan(&radio(), 4651, f64::NAN, 17.).is_none());
}

#[test]
fn maps_art_transform_fit_padding_and_output_scaling_in_draw_order() {
    let art = PaintTransform {
        origin: [1., 3.],
        scale: [2., 2.],
    };
    let widget = PaintTransform {
        origin: [800., 80.],
        scale: [1., 1.],
    };
    let output = PaintTransform {
        origin: [12., 16.],
        scale: [1.25, 2.],
    };
    let drawn = art
        .then(PaintTransform::icon_child(0.5, 2., [8., 4.]).unwrap())
        .then(widget)
        .then(output)
        .map(rect(4., 2., 116., 62.))
        .unwrap();
    assert_eq!(drawn, rect(1025.75, 192., 1305.75, 432.));
    assert!(PaintTransform::icon_child(0., 1., [0., 0.]).is_none());
    assert!(
        PaintTransform {
            origin: [0., 0.],
            scale: [-1., 1.]
        }
        .map(drawn)
        .is_none()
    );
}
#[test]
fn uses_resolved_ui_plane_and_letterbox_not_scene_resolution() {
    // A 4K UI plane blended into a centered 16:9 subviewport on an
    // ultrawide 2560x1080 output. The scene buffer need not share either size.
    let output =
        PaintTransform::plane_to_output([3840, 2160], rect(320., 0., 2240., 1080.), [2560, 1080])
            .unwrap();
    assert_eq!(
        output.map(rect(800., 200., 1200., 400.)),
        Some(rect(720., 100., 920., 200.))
    );
    assert!(
        PaintTransform::plane_to_output([3840, 2160], rect(320., 0., 2561., 1080.), [2560, 1080])
            .is_none()
    );
}
