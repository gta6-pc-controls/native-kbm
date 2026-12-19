//! Factual snapshots of a refused native layout negotiation.
//! No raw object pointers are emitted or saved after the current callback.
use super::*;
use std::collections::VecDeque;
use std::hash::BuildHasher;

#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Reject {
    kind:&'static str, detail:&'static str, depth:usize, ancestor:usize,
    sibling:usize, index:Option<usize>, visible:Option<bool>, ready:Option<bool>,
    outer:Option<Rect>, child:Option<Rect>, sr:Option<Rect>, boxes:Option<(Rect,Rect)>,
}
impl Reject {
    pub(super) fn new(kind:&'static str,detail:&'static str,depth:usize,ancestor:usize)->Self {
        Self{kind,detail,depth,ancestor,sibling:0,index:None,visible:None,ready:None,outer:None,child:None,sr:None,boxes:None}
    }
    pub(in super::super) fn synthetic(owner:usize)->Self {Self::new("SyntheticLayout","PlanRejected",0,owner)}
    pub(super) fn sibling(mut self,index:usize,node:usize,v:Option<bool>,r:Option<bool>)->Self {
        self.index=Some(index);self.sibling=node;self.visible=v;self.ready=r;self
    }
    pub(super) fn sib_box(mut self,r:Rect)->Self {self.sr=Some(r);self}
    pub(super) fn rects(mut self,outer:Option<Rect>,child:Option<Rect>)->Self {self.outer=outer;self.child=child;self}
    pub(super) fn plan(mut self,c:Rect,e:Rect)->Self {self.boxes=Some((c,e));self}
}
pub(in super::super) fn trace_group(group:usize)->u64 { PAINT_ROOT_IDS.hash_one(("layout-group",group)) }
pub(in super::super) fn trace_request(group:usize,revision:u64)->u64 { PAINT_ROOT_IDS.hash_one(("layout-request",group,revision)) }

#[derive(Default)]
struct History { entries:VecDeque<(u64,u64,VecDeque<u64>)> }
impl History {
    // Per active group+request, remember the most recent distinct refusals.
    // LRU eviction bounds memory; it never stops admission of a later group.
    fn admit(&mut self,group:u64,req:u64,reason:u64)->bool {
        let idx=self.entries.iter().position(|x|x.0==group);
        let mut entry=idx.and_then(|i|self.entries.remove(i)).unwrap_or((group,req,VecDeque::new()));
        if entry.1!=req { entry.1=req;entry.2.clear(); }
        let existed=entry.2.iter().position(|r|*r==reason);
        if let Some(i)=existed {entry.2.remove(i);} else if entry.2.len()>=16 {entry.2.pop_front();}
        entry.2.push_back(reason);
        if self.entries.len()>=128 {self.entries.pop_front();}
        self.entries.push_back(entry);
        existed.is_none()
    }
}
static HISTORY:std::sync::LazyLock<std::sync::Mutex<History>>=std::sync::LazyLock::new(Default::default);

unsafe fn node_rva(b:usize,n:usize)->Option<usize> {
    if n==0{return None;}
    unsafe {peek::<usize>(n)}.and_then(|vt|vt.checked_sub(b)).filter(|r|(0x05f4_1000..0x067e_2000).contains(r))
}
fn kind(r:Option<usize>)->&'static str {
    match r {
        Some(SAFE)=>"Safezone",Some(VIEWBOX)=>"Viewbox",Some(PANEL)=>"Panel",Some(STACK)=>"StackPanel",
        Some(0x0631_00a0)=>"Grid",Some(TEXT)=>"Text",Some(_)=>"Other",None=>"Unknown",
    }
}
pub(in super::super) unsafe fn log_reject(
    f:Reject,b:usize,group:usize,revision:u64,stage:Stage,safe_widget:usize,
    scale:[f64;2],fallback:Option<(Rect,Rect)>,natural:f64,required:f64,
) {
    let g=trace_group(group); let req=trace_request(group,revision);
    let signature=PAINT_ROOT_IDS.hash_one((stage,f.kind,f.detail,f.depth,f.ancestor,f.index,f.sibling));
    if !HISTORY.lock().unwrap_or_else(|e|e.into_inner()).admit(g,req,signature) {return;}
    let a=unsafe{node_rva(b,f.ancestor)};let s=unsafe{node_rva(b,f.sibling)};
    let boxes=f.boxes.or(fallback);
    // Inspect the single rejecting sibling only on a newly admitted log.
    let occupancy=if let Some((_,strip))=boxes
        && f.sibling!=0 && matches!(f.detail,"ProjectionInvalid"|"Overlap")
        && f.ready==Some(true) && f.visible==Some(true)
    { unsafe {sibling_evidence::occupancy_witness(f.sibling,b,safe_widget,scale,strip)} }
    else {"not_sampled"};
    let deltas=f.outer.zip(f.child).map(|(p,c)|[c.left-p.left,p.right-c.right]);
    tracing::info!(
        group=g,request=req,frame=larp_gpu::frame::current(),?stage,
        reason=f.kind,detail=f.detail,ancestor_depth=f.depth,ancestor_type=kind(a),ancestor_rva=?a,
        sibling_index=?f.index,sibling_type=kind(s),sibling_rva=?s,sibling_visible=?f.visible,
        sibling_chain_clean=?f.ready,sibling_rect=?f.sr,ancestor_rect=?f.outer,child_rect=?f.child,
        child_x_insets=?deltas,candidate_rect=?boxes.map(|x|x.0),expansion_rect=?boxes.map(|x|x.1),
        native_width=natural,requested_width=required,occupancy_evidence=occupancy,
        "SHARED_AUTO expansion rejected"
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proposal_rejects_dedup_per_group_request_component_not_global_quota() {
        let mut h=History::default();
        for n in 0..300 {assert!(h.admit(n,n,3));}
        assert!(h.admit(888,77,10));assert!(!h.admit(888,77,10));
        assert!(h.admit(888,77,11));assert!(!h.admit(888,77,10));
        assert!(h.admit(888,78,10));assert!(h.admit(889,77,10));
        assert!(h.entries.len()<=128);
    }
    #[test]
    fn reject_keys_never_disclose_widget_addresses_and_distinguish_group_and_request() {
        assert_eq!(trace_group(15),trace_group(15));
        assert_ne!(trace_group(15),trace_group(25));
        assert_ne!(trace_request(15,1),trace_request(15,2));
        assert_ne!(trace_request(15,1),trace_request(25,1));
    }
}
