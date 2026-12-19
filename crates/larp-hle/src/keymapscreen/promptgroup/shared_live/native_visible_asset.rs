//! P6 local asset binding for horizontal X. This module is intended to sit
//! beside shared_live::paint_write and visible_asset. No render-tree or GPU
//! reads. The existing icon builder yields the class actually selected.
use super::{Id, LiveRow, Order, Rect, Revision, UI_ICON_VTABLE, binding_bytes,
    clean, paint_write, peek, projected, visible_asset};
use std::sync::{Mutex, atomic::{AtomicUsize, Ordering}};

const CHECK: &[(usize, &[u8])] = &[
    // Ordinary UIIcon builder/draw: reads the optional fit (+248), base fit
    // (+244) and pad (+254) used by the stored generated shape.
    (0x058c_9700, &[0xc5,0xfa,0x10,0x86,0x48,0x02,0,0]),
    (0x058c_9710, &[0x83,0xfb,0x01,0x0f,0x85,0xca,0,0,0,
        0xc5,0xfa,0x10,0x9e,0x44,0x02,0,0]),
    (0x058c_9720, &[0x00,0xc5,0xc0,0x57,0xff,0xc5,0x72,0x59,
        0x86,0x54,0x02,0,0,0xc5,0x72,0x59]),
    // Opaque equality identifier only; unlike native_paint, never follow it.
    (0x058c_977f, &[0x4a,0x8b,0x8c,0x36,0x70,0x01,0,0,
        0x48,0x89,0xfa,0xe8,0xf1,0xb1,0xcc,0xfa]),
];
// In the ordinary branch the hint-selected format is overwritten by
// Main_Button_%d. Only accept this equivalence on the checked builder.
// An unknown version loses this extra proof, not normal asset handling.
const HINT_CHECK: &[(usize, &[u8])] = &[
    (0x02a5_2df0, &[0x8a,0x9c,0x24,0x58,1,0,0,0x8a,0x8c,0x24,0x50,1,0,0]),
    (0x02a5_2e12, &[0x4c,0x8b,0x62,0x20]),
    (0x02a5_2eb3, &[0x4d,0x85,0xe4]),
    (0x02a5_2ecd, &[0x40,0x8a,0xac,0x24,0x50,1,0,0]),
    (0x02a5_2ee3, &[0x0f,0x95,0xc2,0x80,0xbc,0x24,0x70,1,0,0,0,0x4d,0x0f,0x45,0xc8]),
    (0x02a5_2f05, &[0x40,8,0xdd,0x49,0xc1,0xe6,2,0x31,0xdb,0x40,8,0xd5]),
    (0x02a5_2f61, &[0x4c,0x8b,0x44,0x24,0x70,0x40,0x84,0xed,0x75,0x1f]),
    (0x02a5_2f6b, &[0x48,0x8d,0x8c,0x24,0x90,0,0,0,0x48,0x8d,0x15,0x75,0x21,
        0xd3,3,0x45,0x89,0xe8,0xe8,0xbe,0x48,0x16,0xfe]),
    (0x02a5_2f82, &[0x4c,0x8d,0x84,0x24,0x90,0,0,0]),
    (0x0678_50ef, b"platform_xbsx.input_icons.Main_Button_%d\0"),
];
static HINT_MAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const CAPACITY: usize = 256;
static BASE: AtomicUsize = AtomicUsize::new(0);
static BOOK: Mutex<Vec<Resolved>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq, Eq)]
struct Resolved {
    icon: usize,
    slot_id: usize,
    token: Vec<u8>,
    art: u32,
    hint: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Evidence {
    resolved: Resolved,
    ink_x_twips: visible_asset::Span,
    metric: visible_asset::Metrics,
}

/// Call inside shared_live::configure only for the P6 opt-in; no new hooks.
pub(super) fn configure(b: usize) -> bool {
    let ok = b != 0
        && unsafe {
            peek::<usize>(b+UI_ICON_VTABLE+0xf8) == Some(b+0x058c_9570)
        }
        && CHECK.iter().all(|&(rva,sig)| {
            let mut bytes=[0u8; 24];
            (unsafe { crate::memcheck::read_bytes(b+rva,&mut bytes[..sig.len()]) })
                && bytes[..sig.len()] == *sig
        })
        && paint_write::configure(b);
    let hint_main = ok && HINT_CHECK.iter().all(|&(rva,sig)| {
        let mut bytes = [0u8; 48];
        (unsafe { crate::memcheck::read_bytes(b+rva, &mut bytes[..sig.len()]) })
            && bytes[..sig.len()] == *sig
    });
    HINT_MAIN.store(hint_main, Ordering::Release);
    tracing::info!(hint_main, "SHARED_AUTO checked plain hint class");
    BASE.store(if ok { b } else { 0 },Ordering::Release);
    ok
}

pub(super) fn enabled() -> bool {
    BASE.load(Ordering::Acquire) != 0
}

fn ordinary(style: [u8;5], flags: Option<u8>, verified_hint: bool) -> bool {
    match style {
        [0,0,0,0,0] => true,
        [0,0,0,0,1] => verified_hint && flags == Some(0x08),
        _ => false,
    }
}

#[cfg(test)]
#[test]
fn only_proven_plain_hint_emissions_share_the_main_class() {
    assert!(ordinary([0;5], None, false));
    for bits in 1..32 {
        let style = std::array::from_fn(|i| ((bits >> i) & 1) as u8);
        assert_eq!(ordinary(style, Some(8), true), bits == 16);
        assert!(!ordinary(style, Some(8), false));
        assert!(!ordinary(style, Some(9), true));
        assert!(!ordinary(style, None, true));
    }
    assert!(!ordinary([0,0,0,0,2], Some(8), true));
}

/// Called from the existing builder finish. A new non-main emission
/// invalidates any old slot proof even if it reused the same UIIcon.
pub(super) unsafe fn note_draw(k: usize, list: usize, b: usize, style: [u8;5]) {
    if b == 0 || BASE.load(Ordering::Acquire) != b {
        return;
    }
    let Some(icon)=k.checked_sub(0x168) else {return;};
    if unsafe { peek::<usize>(icon) } != Some(b+UI_ICON_VTABLE) {
        return;
    }
    let next = || -> Option<Resolved> {
        if list == 0
            || !ordinary(style, unsafe { peek::<u8>(list+0x2c) }, HINT_MAIN.load(Ordering::Acquire))
            || unsafe { peek::<u32>(k+0x60) } != Some(1)
            || unsafe { peek::<u32>(list+0x18) } != Some(1)
            || unsafe { peek::<usize>(list+0x20) } != Some(0)
        {
            return None;
        }
        let slot_id=unsafe { peek::<usize>(k+8) }.filter(|&p|p!=0)?;
        let token=unsafe { binding_bytes(peek::<usize>(icon+0x160)?) }?;
        let art=unsafe { peek::<u32>(list) }?;
        // Reject stock or conflicting variants. The registry is populated
        // only by classes this process emitted under the same symbol.
        larp_game::prompts::native_icon_ink_twips(art)?;
        Some(Resolved{icon,slot_id,token,art,hint:style[4]==1})
    }();
    // No game calls or pointer reads while holding the registry lock.
    let mut book=BOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    book.retain(|r|r.icon!=icon);
    if let Some(r)=next {
        if book.len()>=CAPACITY {book.remove(0);}
        book.push(r);
    }
}

unsafe fn snapshot(icon:usize,b:usize)->Option<Evidence> {
    if !enabled() {
        return None;
    }
    let recorded={
        let book=BOOK.try_lock().ok()?;
        book.iter().find(|r|r.icon==icon)?.clone()
    };
    unsafe {
        // The caller's current guarded layout traversal proves 'icon' live.
        // Do not dereference the cached slot id or token at any time.
        if peek::<usize>(icon)?!=b+UI_ICON_VTABLE
            || peek::<u8>(icon+0x155)?!=1 || !clean(icon)
            || peek::<u32>(icon+0x1c8)?!=1 || peek::<u32>(icon+0x200)?!=1
            || peek::<usize>(icon+0x170)?!=recorded.slot_id
            || binding_bytes(peek::<usize>(icon+0x160)?)?!=recorded.token
            || peek::<f32>(icon+0x1d4)?!=64.
        {
            return None;
        }
        let art=f64::from(larp_game::prompts::wide_icon_width(recorded.art).unwrap_or(64.));
        if f64::from(peek::<f32>(icon+0x1d0)?)!=art {
            return None;
        }
        let [left,_,right,_]=larp_game::prompts::native_icon_ink_twips(recorded.art)?;
        let f=|off|peek::<f32>(icon+off).map(f64::from);
        let metric=visible_asset::Metrics{art_advance:art,desired:f(0x24c)?,
            fit:f(0x244)?,instance:f(0x248)?,pad:f(0x254)?};
        (peek::<usize>(icon+0x170)?==recorded.slot_id).then_some(Evidence {
            resolved: recorded, ink_x_twips: visible_asset::Span{left,right}, metric,
        })
    }
}

fn x(r:Rect)->visible_asset::Span { visible_asset::Span{left:r.left,right:r.right} }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Stage {
    #[default]
    Clip,
    WaitDraw,
    Identity,
    Projection,
    Plan,
    Recheck,
    Write,
}

#[derive(Default)]
pub(super) struct Report {
    pub stage: Stage,
    pub row: usize,
    pub dx: Vec<f32>,
    pub hints: usize,
}

/// Called only after P5 confirms all rows' projected layout boxes on a clean
/// pass, with known parent/safe clipping. paint_write is the existing guarded
/// reversible transaction. The scalar deltas here are from original margins.
pub(super) unsafe fn apply(
    group:usize,b:usize,state:&mut paint_write::State,revision:&Revision,
    rows:&[LiveRow],order:Order,clip:Rect,still_current:impl Fn()->bool,
    report: &mut Report,
)->Option<paint_write::Outcome> {
    if !enabled() {return None;}
    unsafe {
        let mut geometry=Vec::with_capacity(rows.len());
        let mut proofs=Vec::with_capacity(rows.len());
        for (index, r) in rows.iter().enumerate() {
            report.row = index;
            let id=r.id;
            report.stage = Stage::WaitDraw;
            let info=snapshot(id.icon,b)?;
            report.hints += usize::from(info.resolved.hint);
            report.stage = Stage::Identity;
            let [icon_dx,label_dx]=paint_write::current_delta(state,id)?;
            if label_dx!=0. {return None;}
            report.stage = Stage::Projection;
            let cap_slot=x(projected(id.icon,b)?).shift(-f64::from(icon_dx));
            let text_slot=x(projected(id.label,b)?);
            let row=x(projected(id.row,b)?);
            let clip=visible_asset::Span{left:clip.left.max(row.left),right:clip.right.min(row.right)};
            let ink=visible_asset::project(cap_slot,info.ink_x_twips,info.metric)?;
            geometry.push(visible_asset::Row{id:id.row as u64,cap_slot,text_slot,clip,ink});
            proofs.push((id,info));
        }
        let order=match order {
            Order::IconThenText=>visible_asset::Order::CapBeforeText,
            Order::TextThenIcon=>visible_asset::Order::TextBeforeCap,
        };
        report.stage = Stage::Plan;
        let moves=visible_asset::plan(order,&geometry)?;
        report.dx.extend(moves.iter().map(|m| m.dx));
        report.stage = Stage::Recheck;
        let proposals=rows.iter().zip(moves).map(|(r,m)| {
            (r.id.row as u64==m.id).then_some(paint_write::Proposal{id:r.id,icon_dx:m.dx,label_dx:0.})
        }).collect::<Option<Vec<_>>>()?;
        // During the reversible margin write, compare immutable native
        // fingerprints only. Do not require already-replaced margin bits
        // or make any draw-node affiliation guess.
        let valid=||still_current() && proofs.iter().all(|&(Id{icon,..},ref old)| {
            snapshot(icon,b).as_ref()==Some(old)
        });
        if !valid() {return None;}
        report.stage = Stage::Write;
        Some(paint_write::apply(group,b,state,revision,&proposals,valid))
    }
}
