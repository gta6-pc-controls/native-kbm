//! Read-only diagnostics; no contribution to the placement decision.
use super::geometry;

#[derive(Clone, Copy)]
pub(super) struct Offers {
    pub parent: f64,
    pub max: Option<f64>,
    pub safe: f64,
}
impl Offers {
    // Equal offers may be caused by the same measurement. Do not choose a
    // winner in a tie. Bit 0 = direct parent, bit 1 = group max, bit 2 = safe.
    pub(super) fn limiting(self) -> u8 {
        let max = self.max.unwrap_or(f64::INFINITY);
        let min = self.parent.min(max).min(self.safe);
        (u8::from((self.parent - min).abs() <= 0.05))
            | (u8::from((max - min).abs() <= 0.05) << 1)
            | (u8::from((self.safe - min).abs() <= 0.05) << 2)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key(Option<geometry::Reason>, usize, u8, [i32; 4]);
impl Key {
    pub(super) fn new(
        reject: Option<geometry::Reason>, n: usize, offer: Offers, need: f64,
    ) -> Self {
        let quant = |x: f64| x.round() as i32;
        Self(reject, n, offer.limiting(), [
            quant(offer.parent), offer.max.map_or(i32::MIN, quant), quant(offer.safe), quant(need),
        ])
    }
}

pub(super) fn new_sample(last: &mut Vec<(usize, Key)>, group: usize, key: Key) -> bool {
    if let Some(entry) = last.iter_mut().find(|x| x.0 == group) {
        if entry.1 == key { return false; }
        entry.1 = key;
        return true;
    }
    if last.len() >= 64 { last.remove(0); }
    last.push((group, key));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differentiates_parent_group_max_safe_and_ties() {
        assert_eq!(Offers { parent: 327.7, max: None, safe: 1000. }.limiting(), 1);
        assert_eq!(Offers { parent: 600., max: Some(327.7), safe: 1000. }.limiting(), 2);
        assert_eq!(Offers { parent: 600., max: None, safe: 327.7 }.limiting(), 4);
        assert_eq!(Offers { parent: 327.7, max: Some(327.72), safe: 327.71 }.limiting(), 7);
        assert_eq!(Offers { parent: 327.7, max: Some(328.0), safe: 900. }.limiting(), 1);
    }

    #[test]
    fn deduplicates_roundoff_but_keeps_shape_and_reject_changes() {
        let mut last = Vec::new();
        let offer = Offers { parent: 327.7, max: None, safe: 1000. };
        let reject = Some(geometry::Reason::InsufficientWidth);
        let key = Key::new(reject, 4, offer, 371.7);
        assert!(new_sample(&mut last, 12, key));
        assert!(!new_sample(&mut last, 12, Key::new(reject, 4, offer, 371.71)));
        assert!(new_sample(&mut last, 12, Key::new(reject, 2, offer, 371.7)));
        assert!(new_sample(&mut last, 12, Key::new(None, 2, offer, 371.7)));
        assert!(new_sample(&mut last, 13, key));
        for group in 14..95 { assert!(new_sample(&mut last, group, key)); }
        assert_eq!(last.len(), 64);
    }
}
