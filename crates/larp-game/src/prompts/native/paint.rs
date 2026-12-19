
//! The exact local ink outline of an emitted cap, excluding declared empty bounds.
use super::{NewIcon, Point};
use larp_formats::gfx::{Contour, Edge};

pub(super) fn placement(bytes: &[u8]) -> Option<([f64; 2], [f64; 2])> {
    struct Bits<'a> { bytes: &'a [u8], at: usize }
    impl Bits<'_> {
        fn unsigned(&mut self, n: u32) -> Option<u32> {
            let mut v = 0;
            for _ in 0..n {
                v = (v << 1) | u32::from((*self.bytes.get(self.at / 8)? >> (7 - self.at % 8)) & 1);
                self.at += 1;
            }
            Some(v)
        }
        fn signed(&mut self,n:u32)->Option<i32> {
            if n == 0 { return Some(0); }
            let shift = 32 - n;
            Some(((self.unsigned(n)? << shift) as i32) >> shift)
        }
    }
    let mut r = Bits { bytes, at: 0 };
    let scale = if r.unsigned(1)? == 1 {
        let n = r.unsigned(5)?;
        [f64::from(r.signed(n)?) / 65536., f64::from(r.signed(n)?) / 65536.]
    } else { [1.,1.] };
    if r.unsigned(1)? == 1 {
        let n = r.unsigned(5)?;
        if r.signed(n)? != 0 || r.signed(n)? != 0 { return None; }
    }
    let n = r.unsigned(5)?;
    let xy = [f64::from(r.signed(n)?), f64::from(r.signed(n)?)];
    (r.at.div_ceil(8) == bytes.len() && scale.into_iter().all(|s| (0.01..=16.).contains(&s)))
        .then_some((scale, xy))
}

pub(super) fn ink_rect(icon: &NewIcon, place: ([f64; 2], [f64; 2])) -> Option<[f64; 4]> {
    placed_rect(icon.cap.iter().chain(&icon.label).chain(icon.tones.iter().flat_map(|(_, paths)| paths)), place)
}

/// The cap alone, in generated Main_Button child coordinates. Width and
/// declared bounds are not its center, and painted labels/tones are irrelevant.
pub(super) fn cap_pivot_x(icon: &NewIcon, place: ([f64; 2], [f64; 2])) -> Option<f64> {
    if !icon.center_wide_cap {
        return None;
    }
    let [left, _, right, _] = placed_rect(&icon.cap, place)?;
    let x = (left + right) / (2.0 * 20.0);
    x.is_finite().then_some(x)
}

fn placed_rect<'a>(paths: impl IntoIterator<Item = &'a Contour>, place: ([f64; 2], [f64; 2])) -> Option<[f64; 4]> {
    let (scale, origin) = place;
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let axes = |p: Point| [f64::from(p.x),f64::from(p.y)];
    for path in paths {
        let mut from = path.start;
        for edge in &path.edges {
            let (control, to) = match *edge {
                Edge::Line(to) => (None, to),
                Edge::Curve { control, to } => (Some(control), to),
            };
            let (a,b) = (axes(from), axes(to));
            let c = control.map(axes);
            for i in 0..2 {
                low[i] = low[i].min(a[i].min(b[i]));
                high[i] = high[i].max(a[i].max(b[i]));
                if let Some(c) = c {
                    let d = a[i] - 2. * c[i] + b[i];
                    if d != 0. {
                        let t = (a[i] - c[i]) / d;
                        if (0. ..1.).contains(&t) {
                            let u = 1. - t;
                            let v = u*u*a[i] + 2.*u*t*c[i] + t*t*b[i];
                            low[i] = low[i].min(v);
                            high[i] = high[i].max(v);
                        }
                    }
                }
            }
            from = to;
        }
    }
    (0..2).all(|i| low[i].is_finite() && high[i].is_finite() && low[i] < high[i])
        .then(|| [scale[0]*low[0]+origin[0], scale[1]*low[1]+origin[1],
            scale[0]*high[0]+origin[0], scale[1]*high[1]+origin[1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_formats::gfx::Contour;
    #[test]
    fn ink_is_not_the_declared_slot_or_control_point_bounds() {
        let p = |x, y| Point { x, y };
        let mut icon = NewIcon { number: 42, cap: vec![Contour { start: p(80,80),
            edges: vec![Edge::Curve { control: p(800,560), to: p(80,1040) },
                 Edge::Line(p(80,80))] }], label: vec![],
            tones: Vec::new(), bounds: Some([0,0,2720,1280]), center_wide_cap: false };
        assert_eq!(ink_rect(&icon, placement(&[0]).unwrap()), Some([80.,80.,440.,1040.]));
        assert!(placement(&[]).is_none());
        assert_eq!(cap_pivot_x(&icon, ([2., 1.], [40., 0.])), None);
        icon.center_wide_cap = true;
        // The cap's center is (80 + 440) / 2 = 260 twips. An off-cap
        // label and the extra 16-unit layout padding may not move the pivot.
        icon.label = vec![Contour { start: p(2000,2000), edges: vec![Edge::Line(p(2100,2100))] }];
        assert_eq!(cap_pivot_x(&icon, ([2., 1.], [40., 0.])), Some(28.0));
        assert_eq!(ink_rect(&icon, ([2., 1.], [40., 0.])), Some([200., 80., 4240., 2100.]));
    }
}
