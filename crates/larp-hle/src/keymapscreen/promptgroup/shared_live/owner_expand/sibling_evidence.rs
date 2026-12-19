//! Read-only evidence for a sibling already rejected by the ordinary collision gate.
//! A layout rectangle, including a leaf rectangle, is not proof of painted pixels.
//! The caller may log the label but must never use it to allow a layout transaction.
use super::*;

const GRID_VT: usize = 0x0631_00a0; // same exact Grid class/slots verified by preview::configure
const MAX_VISITS: usize = 24;
const MAX_LEVEL: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind { Wrapper, Leaf, Unknown }
#[derive(Clone, Copy)]
struct Node {
    kind: Kind,
    bounds: Option<Rect>,
    zero_measure: bool,
    behavior: Option<u16>,
}
#[derive(Clone, Copy)]
enum Outcome { Empty, Clear, LeafOverlap, UnverifiedOverlap, MissingProjection, ZeroUnknown, Unknown, Limit, Behavior }

impl Outcome {
    fn label(self) -> &'static str {
        match self {
            Self::Empty => "NoEffectiveChildren_OwnPaintUnverified",
            Self::Clear => "VisibleChildBoxesDisjoint_OwnPaintUnverified",
            Self::LeafOverlap => "VisibleLeafBoxOverlaps_NotPixelEvidence",
            Self::UnverifiedOverlap => "UnknownWidgetBoxOverlaps_NotPixelEvidence",
            Self::MissingProjection => "VisibleWidgetProjectionUnavailable",
            Self::ZeroUnknown => "ZeroNativeExtent_ContentUnverified",
            Self::Unknown => "SiblingWitnessUnverified",
            Self::Limit => "SiblingWitnessBudgetExhausted",
            Self::Behavior => "WrapperBehaviorPresent_OwnDrawingUnknown",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Present { slots: [usize; LIMIT], count: usize }

struct Budget { visited: [usize; MAX_VISITS], n: usize }
impl Default for Budget {
    fn default() -> Self { Self { visited: [0; MAX_VISITS], n: 0 } }
}

trait Graph {
    fn measure(&mut self, id: usize) -> Option<Node>;
    /// Return only effectively visible direct children, after validating every backlink.
    fn published_children(&mut self, id: usize) -> Option<Present>;
}

fn witness(graph: &mut impl Graph, id: usize, strip: Rect, level: usize, budget: &mut Budget) -> Outcome {
    if level > MAX_LEVEL || budget.n >= MAX_VISITS { return Outcome::Limit; }
    if id == 0 || budget.visited[..budget.n].contains(&id) { return Outcome::Unknown; }
    budget.visited[budget.n] = id;
    budget.n += 1;
    let Some(node) = graph.measure(id) else { return Outcome::Unknown };
    if level == 0 && node.bounds.is_some_and(|r| clear(r, strip)) { return Outcome::Unknown; }
    // A disjoint child box is *evidence about that box only*. We do not
    // infer clipped descendants or prove the containing panel has no ink.
    if level > 0 && node.bounds.is_some_and(|r| clear(r, strip)) { return Outcome::Clear; }
    match node.kind {
        Kind::Wrapper => {}
        Kind::Leaf | Kind::Unknown => {
            return match (node.kind, node.bounds, node.zero_measure) {
                (Kind::Leaf, Some(_), _) => Outcome::LeafOverlap,
                (_, Some(_), _) => Outcome::UnverifiedOverlap,
                (_, None, true) => Outcome::ZeroUnknown,
                _ => Outcome::MissingProjection,
            };
        }
    }
    match node.behavior {
        Some(0) => {}
        Some(_) => return Outcome::Behavior,
        None => return Outcome::Unknown,
    }
    let Some(children) = graph.published_children(id) else { return Outcome::Unknown };
    if children.count == 0 { return Outcome::Empty; }
    let mut seen_clear = false;
    let mut partial = None;
    for &child in &children.slots[..children.count] {
        match witness(graph, child, strip, level + 1, budget) {
            confirmed @ Outcome::LeafOverlap => return confirmed,
            Outcome::Empty => {}
            Outcome::Clear => seen_clear = true,
            other => if partial.is_none() { partial = Some(other); },
        }
    }
    partial.unwrap_or(if seen_clear { Outcome::Clear } else { Outcome::Empty })
}

struct Live { b: usize, safe: usize, scale: [f64; 2] }
impl Graph for Live {
    fn measure(&mut self, p: usize) -> Option<Node> {
        // SAFETY: only a current sibling or just-enumerated current child; no cached pointer.
        unsafe {
            let (safe, _, _, ready) = guarded_chain(p, self.b)?;
            if !ready || safe != self.safe || visible(p)? != true { return None; }
            let vt = peek::<usize>(p)?;
            let abi = match vt.checked_sub(self.b)? {
                GRID_VT => peek::<u32>(self.b + 0x0697_4998) == Some(joaat_exact("rage__fwuiGrid"))
                    && peek::<usize>(vt + 0x2e0) == Some(self.b + 0x007b_d800)
                    && peek::<usize>(vt + 0x138) == Some(self.b + 0x00b4_5820)
                    && peek::<usize>(vt + 0x180) == Some(self.b + 0x0066_a4d0),
                PANEL => peek::<usize>(vt + 0x18) == Some(self.b + 0x02a2_c600),
                STACK => stack(p, self.b).is_some(),
                VIEWBOX => peek::<usize>(vt + 0x110) == Some(self.b + 0x0059_1830)
                    && peek::<usize>(vt + 0x118) == Some(self.b + 0x0059_1860)
                    && peek::<usize>(vt + 0x2e8) == Some(self.b + VIEWBOX_CHILD_ACCESS),
                _ => false,
            };
            let kind = if abi { Kind::Wrapper } else if vt == self.b + TEXT || vt == self.b + UI_ICON_VTABLE {
                Kind::Leaf
            } else { Kind::Unknown };
            // GET_RECT is the same verified read-only getter used by the ordinary gate.
            let bounds = projected(p, self.b).map(|r| Rect {
                left:r.left / self.scale[0], right:r.right / self.scale[0],
                top:r.top / self.scale[1], bottom:r.bottom / self.scale[1],
            });
            let zero_measure = peek::<[f32;2]>(p + 0x98)
                .is_some_and(|[w,h]| w.is_finite() && h.is_finite() && w>=0. && h>=0. && (w==0. || h==0.));
            Some(Node { kind, bounds, zero_measure, behavior: if abi { peek::<u16>(p + 0xc0) } else { None } })
        }
    }

    fn published_children(&mut self, p: usize) -> Option<Present> {
        // SAFETY: witness only calls for exact, currently verified container ABI.
        // Reject duplicates, foreign parents, unvalidated counts, visibility and unstable lists.
        unsafe {
            let advertised = peek::<u32>(p + 0x16c)? as usize;
            if advertised > LIMIT { return None; }
            if advertised == 0 { return Some(Present::default()); }
            let (ptr, n) = children(p)?;
            if n != advertised { return None; }
            let mut result = Present::default();
            let mut all = [0; LIMIT];
            for i in 0..n {
                let entry = ptr.checked_add(i.checked_mul(8)?)?;
                let child = peek::<usize>(entry)?;
                if child == 0 || all[..i].contains(&child) || parent(child) != Some(p) { return None; }
                all[i] = child;
                if visible(child)? {
                    result.slots[result.count] = child;
                    result.count += 1;
                }
            }
            (children(p)? == (ptr,n)).then_some(result)
        }
    }
}

/// Observational only: called from a deduplicated refusal in a live UI callback.
pub(super) unsafe fn occupancy_witness(p:usize, b:usize, safe_widget:usize, scale:[f64;2], expansion:Rect) -> &'static str {
    if p == 0 || b == 0 || safe_widget == 0 || !scale.into_iter().all(|v| v.is_finite() && v>0.) {
        return Outcome::Unknown.label();
    }
    let mut graph = Live { b, safe: safe_widget, scale };
    witness(&mut graph, p, expansion, 0, &mut Budget::default()).label()
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mock(Vec<(Node,Option<Vec<usize>>)>);
    impl Graph for Mock {
        fn measure(&mut self, id:usize) -> Option<Node> { self.0.get(id-1).map(|n| n.0) }
        fn published_children(&mut self,id:usize)->Option<Present>{
            let children=self.0.get(id-1)?.1.as_ref()?;
            if children.len()>LIMIT { return None; }
            let mut set=Present::default();
            set.count=children.len();
            set.slots[..set.count].copy_from_slice(children);
            Some(set)
        }
    }
    fn r(l:f64,t:f64,rr:f64,b:f64)->Rect {Rect{left:l,top:t,right:rr,bottom:b}}
    fn shell()->Node { Node {kind:Kind::Wrapper,bounds:Some(r(0.,0.,3840.,2160.)),zero_measure:false,behavior:Some(0)} }
    fn leaf(r:Rect)->Node {Node{kind:Kind::Leaf,bounds:Some(r),zero_measure:false,behavior:None}}
    fn run(m:&mut Mock)->Outcome {
        witness(m,1,r(3406.3,1688.,3448.3,2104.),0,&mut Budget::default())
    }
    #[test]
    fn full_layout_box_with_center_child_records_disjoint_boxes_not_a_permission() {
        let mut g=Mock(vec![(shell(),Some(vec![2])),(leaf(r(1500.,900.,2350.,1150.)),None)]);
        assert!(matches!(run(&mut g),Outcome::Clear));
        g.0[1].0.bounds=Some(r(3410.,1690.,3435.,1730.));
        assert!(matches!(run(&mut g),Outcome::LeafOverlap));
    }
    #[test]
    fn nested_empty_and_zero_measure_do_not_masquerade_as_clear_visible_ink() {
        let mut g=Mock(vec![(shell(),Some(vec![2])),(Node{bounds:None,zero_measure:true,..shell()},Some(vec![]))]);
        assert!(matches!(run(&mut g),Outcome::Empty));
        g.0[1].0.kind=Kind::Unknown;
        assert!(matches!(run(&mut g),Outcome::ZeroUnknown));
        g.0[1].0.zero_measure=false;
        assert!(matches!(run(&mut g),Outcome::MissingProjection));
    }
    #[test]
    fn unknown_class_dynamic_drawing_and_malformed_topology_remain_unverified() {
        let mut g=Mock(vec![(Node{kind:Kind::Unknown,..shell()},Some(vec![]))]);
        assert!(matches!(run(&mut g),Outcome::UnverifiedOverlap));
        g.0[0].0=Node{behavior:Some(1),..shell()};
        assert!(matches!(run(&mut g),Outcome::Behavior));
        g.0[0]=(shell(),None);
        assert!(matches!(run(&mut g),Outcome::Unknown));
        g.0[0]=(shell(),Some(vec![1]));
        assert!(matches!(run(&mut g),Outcome::Unknown));
    }
    #[test]
    fn recursion_is_bounded_without_ever_turning_truncation_into_clear() {
        let mut g=Mock(vec![(shell(),Some(vec![2])),(shell(),Some(vec![3])),
            (shell(),Some(vec![4])),(shell(),Some(vec![5])),(shell(),Some(vec![]))]);
        assert!(matches!(run(&mut g),Outcome::Limit));
    }
}
