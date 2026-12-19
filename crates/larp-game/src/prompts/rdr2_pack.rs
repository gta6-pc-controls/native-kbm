//! Prebaked RDR2-style user art. No SVG parser, font rendering, or raster work in game.
use super::{Contour, Edge, Point, native};

type Paths = &'static [&'static [(i32, i32)]];
include!("rdr2_art.rs");
pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_KEYCAP_PACK").is_some_and(|v| v == "rdr2"))
}

/// Opt-in wide-keycap centering, independent of hold-ring style.
pub(super) fn center_pivot_wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| enabled() && std::env::var_os("LARP_KEYCAP_CENTER_PIVOT").is_some_and(|v| v == "1"))
}

fn name(param: u32) -> Option<String> {
    Some(match param {
        0x30..=0x39 => char::try_from(param).ok()?.to_string(),
        0x41..=0x5A => super::native_label(param)?.to_owned(),
        0x60..=0x69 => format!("NUM_{}",param-0x60),
        0x70..=0x7B => format!("F{}",param-0x6F),
        _ => match param {
            0x08=>"BACKSPACE",0x09=>"TAB",0x0D=>"ENTER",0x10|0xA0=>"L_SHIFT",0xA1=>"R_SHIFT",
            0x11|0xA2=>"L_CTRL",0xA3=>"R_CTRL",0x12|0xA4=>"L_ALT",0xA5=>"R_ALT",
            0x13=>"PAUSE",0x14=>"CAPS",0x1B|0xE8=>"ESC",0x20=>"SPACE",0x21=>"PAGE_UP",
            0x22=>"PAGE_DOWN",0x23=>"END",0x24=>"HOME",0x25=>"LEFT",0x26=>"UP",0x27=>"RIGHT",
            0x28=>"DOWN",0x2C=>"PRTSC",0x2D=>"INS",0x2E=>"DEL",0x5B|0x5C=>"WIN",0x5D=>"MENU",
            0x6A=>"NUM_MUL",0x6B=>"NUM_ADD",0x6D=>"NUM_SUB",0x6E=>"NUM_DOT",0x6F=>"NUM_DIV",
            0x90=>"NUM_LOCK",0x91=>"SCRLK",0xBA=>"SEMICOLON",0xBB=>"EQUAL",0xBC=>"COMMA",
            0xBD=>"MINUS",0xBE=>"PERIOD",0xBF=>"SLASH",0xC0=>"GRAVE",0xDB=>"LBRACKET",
            0xDC=>"BACKSLASH",0xDD=>"RBRACKET",0xDE=>"APOSTROPHE",0xFD=>"NUM_ENTER",
            0x1000=>"LMB",0x1001=>"RMB",0x1002=>"MMB",0x1003=>"MB4",0x1004=>"MB5",
            0x1008=>"SCROLL_UP",0x1009=>"SCROLL_DOWN",
            _=>return None,
        }.to_owned(),
    })
}

fn lookup(name: &str) -> Option<&'static (&'static str, i32, [Paths;4])> {
    let ix = ART.binary_search_by_key(&name, |art| art.0).ok()?;
    ART.get(ix)
}

fn cell_for(name: &str) -> Option<i32> {
    Some(lookup(name)?.1*20)
}

pub(super) fn key_cell(param: u32) -> Option<i32> {
    // Do not reuse the underlying keyboard art for an alias with no known target.
    cell_for(&name(super::key_alias(param).unwrap_or(param))?)
}

fn shapes(paths: Paths) -> Vec<Contour> {
    let point = |&(x,y)| Point { x,y };
    paths.iter().map(|p| Contour {
        start:point(&p[0]), edges:p[1..].iter().map(|v| Edge::Line(point(v))).collect(),
    }).collect()
}

fn by_name(number: u32, name: &str, keyboard: bool) -> Option<native::NewIcon> {
    let (_,w,[cap,light,mid,ink]) = *lookup(name)?;
    let cell = w*20;
    let tones = [(220,light),(122,mid)].into_iter().filter(|(_,p)|!p.is_empty())
        .map(|(v,p)| ([v,v,v,255],shapes(p))).collect();
    Some(native::NewIcon {
        number, cap:shapes(cap), label:shapes(ink), tones,
        bounds:(cell!=super::CELL_TWIPS).then_some([0,0,cell+super::WIDE_CAP_GAP_TWIPS,super::CELL_TWIPS]),
        // Classification uses the source and artwork's cell, not the declared layout slot.
        // The offset itself is measured on the emitted actual outer contour.
        center_wide_cap: keyboard && cell > super::CELL_TWIPS,
    })
}

pub(super) fn key(number:u32,param:u32) -> Option<native::NewIcon> {
    let source = super::key_alias(param).unwrap_or(param);
    by_name(number, &name(source)?, source <= 0xFF)
}

pub(super) fn combo(number:u32, params:&[u32]) -> Option<native::NewIcon> {
    // Only combinations with a dedicated artwork and an unambiguous source set.
    let name = match params {
        [0x1008,0x1009] | [0x1009,0x1008] => "SCROLL_UP_DOWN",
        _=>return None,
    };
    by_name(number,name,false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_formats::gfx;
    #[test]
    fn entire_svg_pack_is_sorted_and_encodable_at_its_own_size() {
        assert_eq!(ART.len(),116);
        assert!(ART.windows(2).all(|p|p[0].0<p[1].0));
        for &(name,w,_) in ART {
            let art=by_name(0x141,name,false).unwrap();
            assert!(matches!(w,64|92));
            assert_eq!(art.bounds.map(|b|b[2]),(w==92).then_some((92+16)*20));
            assert!(gfx::shape(1,[255;4],&art.cap).is_some(), "{name}");
            assert!(gfx::shape(1,[0,0,0,255],&art.label).is_some(), "{name}");
            for (color, paths) in art.tones {
                assert!(gfx::shape(1,color,&paths).is_some(), "{name}");
            }
        }
    }
    #[test]
    fn space_uses_its_own_width_and_enter_no_longer_uses_a_wide_cell() {
        assert_eq!(key_cell(0x20),Some(92*20));
        assert_eq!(key_cell(0x0D),Some(64*20));
        assert_eq!(key_cell(0x41),Some(64*20));
        assert_eq!(key_cell(0xFFFF),None);
        let mouse = key(0x200,0x1000).unwrap();
        assert!(!mouse.tones.is_empty());
        assert!(!mouse.center_wide_cap);
        assert!(key(0x120,0x20).unwrap().center_wide_cap);
        assert!(key(0x108,0x08).unwrap().center_wide_cap);
        assert!(!key(0x10D,0x0D).unwrap().center_wide_cap);
        assert!(combo(0x300,&[0x1008,0x1009]).is_some());
        assert!(combo(0x300,&[0x41,0x44]).is_none());
    }
}

pub(super) fn ring_legend(art: &native::NewIcon) -> Option<Vec<Contour>> {
    let (mut x0,mut y0,mut x1,mut y1)=(i32::MAX,i32::MAX,i32::MIN,i32::MIN);
    let mut see=|p: Point| { x0=x0.min(p.x); y0=y0.min(p.y); x1=x1.max(p.x); y1=y1.max(p.y); };
    for path in &art.label {
        see(path.start);
        for edge in &path.edges {
            match *edge { Edge::Line(p)=>see(p), Edge::Curve{control,to}=>{see(control);see(to);} }
        }
    }
    if x1<=x0 || y1<=y0 { return None; }
    let limit=super::ROUND_LABEL_RADIUS_TWIPS*std::f64::consts::SQRT_2;
    let scale=(limit/f64::from((x1-x0).max(y1-y0))).min(1.0);
    let at=|p: Point| Point{
        x:(640.0+(f64::from(p.x)-f64::from(x1+x0)/2.0)*scale).round() as i32,
        y:(640.0+(f64::from(p.y)-f64::from(y1+y0)/2.0)*scale).round() as i32,
    };
    Some(art.label.iter().map(|p|p.map(at)).collect())
}
