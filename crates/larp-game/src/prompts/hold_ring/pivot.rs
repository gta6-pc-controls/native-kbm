//! Animation-only re-pivoting for InputIconV2. Native scale, ring and layout
//! stay untouched. Move the container and its exact child in opposite directions:
//! (base + dx) + scale * (child - dx) == base + scale * child + (1 - scale) * dx.
//! The child carries optional baked metadata, so movie/atlas load ordering and
//! reused numeric IDs cannot identify the wrong visual.
use super::*;

const CAP_CENTER: &[u8] = b"_pcCapPivotX";
const CLEAR: &[u8] = b"_pcClearCapPivot";
const INSTALL: &[u8] = b"_pcInstallCapPivot";
const WIGGLE: &[u8] = b"_pcWiggleCapPivot";
const CHILD: &[u8] = b"_pcPivotChild";
const CHILD_BASE: &[u8] = b"_pcPivotChildBase";
const CONTAINER_BASE: &[u8] = b"_pcPivotBase";
const DELTA: &[u8] = b"_pcPivotDelta";
const OP_IFNE: u8 = 0x14;
const OP_IFNLT: u8 = 0x0c;
const OP_IFNGT: u8 = 0x0e;
const OP_RETURNVALUE: u8 = 0x48;
const OP_TYPEOF: u8 = 0x95;
const OP_IN: u8 = 0xb4;
// Safety bound on a displacement, not a check of the art width. Reject non-finite
// or clearly unexpected metadata while allowing both signs and fractional twips.
const MAX_SHIFT: f64 = 256.0;

#[derive(Clone, Copy)]
struct Insn {
    at: usize,
    op: u8,
    a: u32,
    b: u32,
    target: Option<usize>,
}

impl Insn {
    fn load(self, local: u32) -> bool {
        self.op == OP_GETLOCAL && self.a == local
            || local < 4 && self.op == OP_GETLOCAL0 + local as u8
    }

    fn store(self, local: u32) -> bool {
        self.op == OP_SETLOCAL && self.a == local || local < 4 && self.op == 0xd4 + local as u8
    }

    fn named(self, op: u8, abc: &Abc<'_>, name: &[u8]) -> bool {
        self.op == op && abc.trait_short_name(self.a) == Some(name)
    }

    fn property(self, op: u8, index: u32) -> bool {
        self.op == op && self.a == index
    }

    fn call(self, abc: &Abc<'_>, name: &[u8], argc: u32) -> bool {
        self.named(OP_CALLPROPVOID, abc, name) && self.b == argc
    }
}

/// The known init/reset/wiggle instruction set. Unknown encodings (including
/// switch tables), exception bodies and ambiguous control-flow fail closed.
fn decode(code: &[u8]) -> Option<Vec<Insn>> {
    let mut r = Reader { bytes: code, at: 0 };
    let mut out = Vec::new();
    while r.at < code.len() {
        let at = r.at;
        let op = r.u8()?;
        let (mut a, mut b, mut target) = (0, 0, None);
        match op {
            0x0c..=0x1a => {
                let lo = r.u8()?;
                let mid = r.u8()?;
                let hi = r.u8()?;
                let rel = i32::from_le_bytes([lo, mid, hi, if hi & 0x80 == 0 { 0 } else { 0xff }]);
                target = Some(r.at.checked_add_signed(rel as isize)?);
            }
            0x24 => a = u32::from(r.u8()?),
            0x08 | 0x25 | 0x2c..=0x2f | 0x42 | 0x5d..=0x60 | 0x61..=0x63 | 0x66 | 0x68 | 0x80 => {
                a = r.u30()?;
            }
            0x46 | 0x4a | 0x4f => {
                a = r.u30()?;
                b = r.u30()?;
            }
            0x20
            | 0x26..=0x27
            | 0x29..=0x2a
            | 0x30
            | 0x47..=0x48
            | 0x75..=0x76
            | 0x85
            | 0x87
            | 0x90
            | 0x95
            | 0xa0..=0xa1
            | 0xb0
            | 0xb4
            | 0xc0
            | 0xd0..=0xd7 => {}
            _ => return None,
        }
        out.push(Insn {
            at,
            op,
            a,
            b,
            target,
        });
    }
    if out
        .iter()
        .filter_map(|i| i.target)
        .any(|target| out.binary_search_by_key(&target, |i| i.at).is_err())
    {
        return None;
    }
    Some(out)
}

fn unique<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    let candidate = found.next()?;
    found.next().is_none().then_some(candidate)
}

fn constructor_call(
    abc: &Abc<'_>,
    ins: &[Insn],
    i: usize,
    container: u32,
    name: &[u8],
    argc: u32,
) -> bool {
    ins[i].load(0)
        && ins[i + 1].property(OP_GETPROPERTY, container)
        && ins[i + 2].call(abc, name, argc)
}

/// Locate only the native successful real DisplayObject branch. The fallback
/// white circle can coexist with the old child and must never be used as a pivot
/// target, nor can the cached numeric iconID identify the loaded device class.
fn init_site(abc: &Abc<'_>, ins: &[Insn], container: u32) -> Option<(usize, u32)> {
    let count = |name, argc| ins.iter().filter(|i| i.call(abc, name, argc)).count();
    if count(b"removeChildren", 0) != 1
        || count(b"addChild", 1) != 2
        || count(b"drawCircle", 3) != 1
    {
        return None;
    }
    unique(ins.windows(14).filter_map(|w| {
        let local = if w[2].op == OP_SETLOCAL {
            w[2].a
        } else {
            u32::from(w[2].op.checked_sub(0xd4)?)
        };
        (local >= 1
            && w[0].property(0x42, 0) // construct the resolved Class
            && w[1].named(0x80, abc, b"DisplayObject")
            && w[2].store(local)
            && w[3].load(local)
            && w[4].named(0x60, abc, b"ICON_OFFSET_X")
            && w[5].named(OP_SETPROPERTY, abc, b"x")
            && w[6].load(local)
            && w[7].named(0x60, abc, b"ICON_OFFSET_Y")
            && w[8].named(OP_SETPROPERTY, abc, b"y")
            && w[9].load(0)
            && w[10].property(OP_GETPROPERTY, container)
            && w[11].load(local)
            && w[12].call(abc, b"addChild", 1)
            && w[13].op == OP_JUMP)
            .then_some((w[13].at, local))
    }))
}

fn reset_writes_native_x(abc: &Abc<'_>, ins: &[Insn], container: u32) -> bool {
    let has_remove = (0..ins.len().saturating_sub(2))
        .any(|i| constructor_call(abc, ins, i, container, b"removeChildren", 0));
    has_remove
        && unique(ins.windows(5).filter(|w| {
            w[0].load(0)
                && w[1].property(OP_GETPROPERTY, container)
                && w[2].named(0x60, abc, b"ICON_OFFSET_X")
                && w[3].op == OP_NEGATE
                && w[4].named(OP_SETPROPERTY, abc, b"x")
        }))
        .is_some()
}

fn wiggle_sites(abc: &Abc<'_>, ins: &[Insn], nodes: [u32; 5]) -> Option<(usize, usize)> {
    if ins
        .iter()
        .filter(|i| i.named(OP_SETPROPERTY, abc, b"x"))
        .count()
        != 5
    {
        return None;
    }
    unique(ins.windows(20).filter_map(|w| {
        w.chunks_exact(4)
            .zip(nodes)
            .all(|(i, node)| {
                i[0].load(0)
                    && i[1].property(OP_GETPROPERTY, node)
                    && i[2].load(1) // all five siblings get the same native baseline in local 1
                    && i[3].named(OP_SETPROPERTY, abc, b"x")
            })
            .then_some((w[18].at, w[19].at))
    }))
}

fn head_site(ins: &[Insn]) -> Option<usize> {
    let head = ins.get(..3)?;
    (head[0].load(0) && head[1].op == OP_PUSHSCOPE).then_some(head[2].at)
}

/// Insert whole instructions and relocate original S24 edges. No native branch
/// is allowed to enter one of our splice sites: execution there must be the
/// proven fallthrough with the original typed stack/locals.
fn splice(code: &[u8], ins: &[Insn], mut edits: Vec<(usize, Vec<u8>)>) -> Option<Vec<u8>> {
    edits.sort_unstable_by_key(|e| e.0);
    if edits.windows(2).any(|w| w[0].0 == w[1].0)
        || edits.iter().any(|(at, _)| {
            ins.binary_search_by_key(at, |i| i.at).is_err()
                || ins.iter().any(|i| i.target == Some(*at))
        })
    {
        return None;
    }
    let relocate = |at| {
        at + edits
            .iter()
            .filter(|e| e.0 <= at)
            .map(|e| e.1.len())
            .sum::<usize>()
    };
    let mut out = Vec::with_capacity(relocate(code.len()));
    let mut prev = 0;
    for (at, bytes) in &edits {
        out.extend_from_slice(&code[prev..*at]);
        out.extend_from_slice(bytes);
        prev = *at;
    }
    out.extend_from_slice(&code[prev..]);
    for i in ins {
        if let Some(dst) = i.target {
            let from = relocate(i.at);
            let dst = relocate(dst);
            let rel =
                i32::try_from(i64::try_from(dst).ok()? - i64::try_from(from + 4).ok()?).ok()?;
            if !(-(1 << 23)..(1 << 23)).contains(&rel) {
                return None;
            }
            out[from + 1..from + 4].copy_from_slice(&rel.to_le_bytes()[..3]);
        }
    }
    decode(&out)?;
    Some(out)
}

struct Symbols {
    icon_container: u32,
    t_display: u32,
    t_number: u32,
    t_void: u32,
    clear: u32,
    install: u32,
    wiggle: u32,
    child: u32,
    child_base: u32,
    container_base: u32,
    delta: u32,
    cap_center: u32,
    cap_center_string: u32,
    number_string: u32,
    x: u32,
    parent: u32,
    num_children: u32,
    scale_x: u32,
    rotation: u32,
    shift_min: u32,
    shift_max: u32,
}

impl Symbols {
    fn new(abc: &mut Abc<'_>, icon_container: u32) -> Self {
        Self {
            icon_container,
            t_display: abc.intern_qname(b"flash.display", b"DisplayObject"),
            t_number: abc.intern_qname(b"", b"Number"),
            t_void: abc.intern_qname(b"", b"void"),
            clear: abc.intern_qname(b"", CLEAR),
            install: abc.intern_qname(b"", INSTALL),
            wiggle: abc.intern_qname(b"", WIGGLE),
            child: abc.intern_qname(b"", CHILD),
            child_base: abc.intern_qname(b"", CHILD_BASE),
            container_base: abc.intern_qname(b"", CONTAINER_BASE),
            delta: abc.intern_qname(b"", DELTA),
            cap_center: abc.intern_qname(b"", CAP_CENTER),
            cap_center_string: abc.intern_string(CAP_CENTER),
            number_string: abc.intern_string(b"number"),
            x: abc.intern_qname(b"", b"x"),
            parent: abc.intern_qname(b"", b"parent"),
            num_children: abc.intern_qname(b"", b"numChildren"),
            scale_x: abc.intern_qname(b"", b"scaleX"),
            rotation: abc.intern_qname(b"", b"rotation"),
            shift_min: abc.intern_double(-MAX_SHIFT),
            shift_max: abc.intern_double(MAX_SHIFT),
        }
    }
}

fn fetch(a: &mut Asm, local: u32, field: u32) {
    a.local(local);
    a.op_u30(OP_GETPROPERTY, field);
}

/// Restore only our transforms. Native reset/init continue to own child removal
/// and replacement. A tracked child that was reparented is not ours to move.
fn build_clear(s: &Symbols) -> Vec<u8> {
    let mut a = Asm::new();
    fetch(&mut a, 0, s.child);
    a.set_local(1);
    a.local(1);
    a.op(OP_PUSHNULL);
    let done = a.branch(OP_IFEQ);
    fetch(&mut a, 1, s.parent);
    fetch(&mut a, 0, s.icon_container);
    let detached = a.branch(OP_IFNE);
    a.local(1);
    fetch(&mut a, 0, s.child_base);
    a.op_u30(OP_SETPROPERTY, s.x);
    a.patch_here(detached);
    fetch(&mut a, 0, s.icon_container);
    fetch(&mut a, 0, s.container_base);
    a.op_u30(OP_SETPROPERTY, s.x);
    a.local(0);
    a.op(OP_PUSHNULL);
    a.op_u30(OP_SETPROPERTY, s.child);
    a.patch_here(done);
    a.op(OP_RETURNVOID);
    a.finish()
}

/// Called with the exact native constructed child, and only on successful add.
/// Guard sealed native classes before reading the optional generated trait.
fn build_install(s: &Symbols) -> Vec<u8> {
    let mut a = Asm::new();
    let mut unchanged = Vec::with_capacity(10);
    fetch(&mut a, 0, s.child);
    a.op(OP_PUSHNULL);
    unchanged.push(a.branch(OP_IFNE));
    fetch(&mut a, 1, s.parent);
    fetch(&mut a, 0, s.icon_container);
    unchanged.push(a.branch(OP_IFNE));
    fetch(&mut a, 0, s.icon_container);
    a.op_u30(OP_GETPROPERTY, s.num_children);
    a.push_byte(1);
    unchanged.push(a.branch(OP_IFNE));
    for (field, expected) in [(s.scale_x, 1), (s.rotation, 0)] {
        fetch(&mut a, 1, field);
        a.push_byte(expected);
        unchanged.push(a.branch(OP_IFNE));
    }
    a.op_u30(OP_PUSHSTRING, s.cap_center_string);
    a.local(1);
    a.op(OP_IN);
    unchanged.push(a.branch(OP_IFFALSE));
    fetch(&mut a, 1, s.cap_center);
    a.set_local(2);
    a.local(2);
    a.op(OP_TYPEOF);
    a.op_u30(OP_PUSHSTRING, s.number_string);
    unchanged.push(a.branch(OP_IFNE));

    // Metadata is in the actual Main_Button child's local design units. Child X
    // is the native artwork offset (currently -32), not the layout width.
    fetch(&mut a, 1, s.x);
    a.op(OP_CONVERT_D);
    a.set_local(3);
    a.local(3);
    a.local(2);
    a.op(OP_CONVERT_D);
    a.op(OP_ADD);
    a.set_local(4);
    for (op, limit) in [(OP_IFNGT, s.shift_min), (OP_IFNLT, s.shift_max)] {
        a.local(4);
        a.push_double(limit);
        unchanged.push(a.branch(op)); // the negated comparison rejects NaN too
    }
    a.local(4);
    a.push_byte(0);
    unchanged.push(a.branch(OP_IFEQ));

    for (slot, local) in [(s.child_base, 3), (s.delta, 4)] {
        a.local(0);
        a.local(local);
        a.op_u30(OP_SETPROPERTY, slot);
    }
    a.local(0);
    fetch(&mut a, 0, s.icon_container);
    a.op_u30(OP_GETPROPERTY, s.x);
    a.op_u30(OP_SETPROPERTY, s.container_base);
    fetch(&mut a, 0, s.icon_container);
    fetch(&mut a, 0, s.container_base);
    a.local(4);
    a.op(OP_ADD);
    a.op_u30(OP_SETPROPERTY, s.x);
    a.local(1);
    a.local(3);
    a.local(4);
    a.op(OP_SUBTRACT);
    a.op_u30(OP_SETPROPERTY, s.x);
    a.local(0);
    a.local(1);
    a.op_u30(OP_SETPROPERTY, s.child);

    for exit in unchanged {
        a.patch_here(exit);
    }
    a.op(OP_RETURNVOID);
    a.finish()
}

/// Native wiggle computes a single absolute X and applies it to the siblings.
/// Only the icon container's copy gets this offset. Preserve the absolute X as
/// the restoration baseline, never read the already-shifted X back as a base.
fn build_wiggle(s: &Symbols) -> Vec<u8> {
    let mut a = Asm::new();
    fetch(&mut a, 0, s.child);
    a.set_local(2);
    a.local(2);
    a.op(OP_PUSHNULL);
    let no_child = a.branch(OP_IFEQ);
    fetch(&mut a, 2, s.parent);
    fetch(&mut a, 0, s.icon_container);
    let detached = a.branch(OP_IFNE);
    a.local(0);
    a.local(1);
    a.op_u30(OP_SETPROPERTY, s.container_base);
    a.local(1);
    fetch(&mut a, 0, s.delta);
    a.op(OP_ADD);
    a.op(OP_RETURNVALUE);
    a.patch_here(detached);
    a.local(0);
    a.op_uu(OP_CALLPROPVOID, s.clear, 0);
    a.patch_here(no_child);
    a.local(1);
    a.op(OP_RETURNVALUE);
    a.finish()
}

fn add_slot(out: &mut Vec<u8>, name: u32, ty: u32) {
    put_u30(out, name);
    out.push(TRAIT_SLOT);
    put_u30(out, 0);
    put_u30(out, ty);
    put_u30(out, 0);
}

fn call_bytes(name: u32, local: Option<u32>) -> Vec<u8> {
    let mut a = Asm {
        code: vec![OP_GETLOCAL0],
    };
    if let Some(local) = local {
        a.local(local);
    }
    a.op_uu(OP_CALLPROPVOID, name, u32::from(local.is_some()));
    a.finish()
}

fn with_code(body: &BodyInfo, code: &[u8], extra_stack: u32) -> Vec<u8> {
    Abc::encode_patched_body(
        body.method,
        body.stack + extra_stack,
        body.locals,
        body.scope_low,
        body.scope_high,
        code,
    )
}

pub(super) fn patch_abc(bytes: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    let mut abc = Abc::parse(bytes).ok_or("cannot parse DoABC for animation pivot")?;
    let Some(class_index) = abc.instances.iter().position(|instance| {
        let Some((kind, ns, name)) = abc.multiname_parts(instance.name) else {
            return false;
        };
        let Some((_, pkg)) = abc.namespace_parts(ns) else {
            return false;
        };
        matches!(kind, 0x07 | 0x0d)
            && abc.string_bytes(name) == Some(INPUT_ICON_CLS)
            && abc.string_bytes(pkg) == Some(INPUT_ICON_PKG)
    }) else {
        return Ok(None);
    };
    let inst = &abc.instances[class_index];
    let trait_by = |name, kind| {
        unique(
            inst.traits
                .iter()
                .filter(|t| t.kind == kind && abc.trait_short_name(t.name) == Some(name)),
        )
    };
    if [
        CHILD,
        CHILD_BASE,
        CONTAINER_BASE,
        DELTA,
        CLEAR,
        INSTALL,
        WIGGLE,
    ]
    .into_iter()
    .any(|name| {
        inst.traits
            .iter()
            .any(|t| abc.trait_short_name(t.name) == Some(name))
    }) {
        // Preserve input on a repeated or conflicting patch.
        return Ok(None);
    }
    let slot = |name| {
        trait_by(name, TRAIT_SLOT)
            .map(|t| t.name)
            .ok_or("missing animation slot")
    };
    let target = |method| -> Result<_, &'static str> {
        let id = trait_by(method, TRAIT_METHOD)
            .and_then(|t| t.method)
            .ok_or("missing animation method")?;
        let b = unique(abc.bodies.iter().filter(|b| b.method == id))
            .ok_or("missing animation method body")?;
        if b.exceptions != 0 || b.traits != 0 {
            return Err("unknown animation method exception or trait data");
        }
        let code = &bytes[b.code.clone()];
        let ins = decode(code).ok_or("unknown animation method instructions")?;
        Ok((b, code, ins))
    };

    let container = slot(b"iconContainer")?;
    let nodes = [
        slot(b"urgent")?,
        slot(b"rotate")?,
        slot(b"gutter")?,
        slot(b"gutterBackground")?,
        container,
    ];
    let (b_init, code_init, init) = target(b"init")?;
    let (b_reset, code_reset, reset) = target(b"reset")?;
    let (b_wiggle, code_wiggle, wiggle) = target(b"updateWiggleAnimation")?;
    let init_head = head_site(&init).ok_or("unsupported icon init entry")?;
    let reset_head = head_site(&reset).ok_or("unsupported icon reset entry")?;
    let (install_at, icon_local) =
        init_site(&abc, &init, container).ok_or("unverified cap child install site")?;
    if !reset_writes_native_x(&abc, &reset, container) || icon_local >= b_init.locals {
        return Err("unverified icon reset or child local");
    }
    let (before_x, apply_x) =
        wiggle_sites(&abc, &wiggle, nodes).ok_or("unverified native wiggle writes")?;
    let scope = (b_init.scope_low, b_init.scope_high);
    // Snapshot headers before interning constants and new method traits.
    let headers = [b_init, b_reset, b_wiggle].map(|b| BodyInfo {
        full: b.full.clone(),
        method: b.method,
        stack: b.stack,
        locals: b.locals,
        scope_low: b.scope_low,
        scope_high: b.scope_high,
        code: b.code.clone(),
        exceptions: b.exceptions,
        traits: b.traits,
    });
    let s = Symbols::new(&mut abc, container);
    let mut apply_wiggle = vec![OP_CALLPROPERTY];
    put_u30(&mut apply_wiggle, s.wiggle);
    put_u30(&mut apply_wiggle, 1);
    let changes = [
        splice(
            code_init,
            &init,
            vec![
                (init_head, call_bytes(s.clear, None)),
                (install_at, call_bytes(s.install, Some(icon_local))),
            ],
        ),
        splice(
            code_reset,
            &reset,
            vec![(reset_head, call_bytes(s.clear, None))],
        ),
        splice(
            code_wiggle,
            &wiggle,
            vec![(before_x, vec![OP_GETLOCAL0]), (apply_x, apply_wiggle)],
        ),
    ];
    let mut replaced = HashMap::new();
    for (head, code) in headers.iter().zip(changes) {
        let code = code.ok_or("unsafe animation branch relocation")?;
        replaced.insert(head.method, with_code(head, &code, 2));
    }

    let mut traits = Vec::new();
    for (name, ty) in [
        (s.child, s.t_display),
        (s.child_base, s.t_number),
        (s.container_base, s.t_number),
        (s.delta, s.t_number),
    ] {
        add_slot(&mut traits, name, ty);
    }
    let none = &[][..];
    for (name, args, ret, locals, code) in [
        (s.clear, none, s.t_void, 2, build_clear(&s)),
        (
            s.install,
            &[s.t_display][..],
            s.t_void,
            5,
            build_install(&s),
        ),
        (s.wiggle, &[s.t_number][..], s.t_number, 3, build_wiggle(&s)),
    ] {
        let id = abc.add_method(args, ret);
        abc.add_body(id, 4, locals, scope.0, scope.1, &code);
        put_u30(&mut traits, name);
        traits.push(TRAIT_METHOD);
        put_u30(&mut traits, 0);
        put_u30(&mut traits, id);
    }
    abc.emit(class_index, &traits, &replaced)
        .map(Some)
        .ok_or("failed to emit animation pivot ABC")
}

#[cfg(test)]
mod tests;
