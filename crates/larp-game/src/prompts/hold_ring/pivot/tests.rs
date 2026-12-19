use super::*;
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};

fn checked_helper_stack(code: &[u8], local_count: u32, max: i32, returns_value: bool) {
    let ins = decode(code).expect("generated helper decodes");
    let mut queue = VecDeque::from([(0, 0, 0)]);
    let mut visited = HashMap::new();
    while let Some((idx, stack, scope)) = queue.pop_front() {
        if let Some(old) = visited.insert(idx, (stack, scope)) {
            assert_eq!(old, (stack, scope), "divergent verification state");
            continue;
        }
        let i = ins[idx];
        let (pops, pushes) = match i.op {
            OP_GETLOCAL0..=OP_GETLOCAL3
            | OP_GETLOCAL
            | OP_PUSHNULL
            | OP_PUSHBYTE
            | OP_PUSHSTRING
            | OP_PUSHDOUBLE => (0, 1),
            OP_SETLOCAL | OP_PUSHSCOPE => (1, 0),
            OP_GETPROPERTY | OP_CONVERT_D | OP_TYPEOF => (1, 1),
            OP_SETPROPERTY => (2, 0),
            OP_ADD | OP_SUBTRACT | OP_IN => (2, 1),
            OP_IFEQ | OP_IFNE | OP_IFNLT | OP_IFNGT => (2, 0),
            OP_IFFALSE => (1, 0),
            OP_CALLPROPVOID => (i.b as i32 + 1, 0),
            OP_RETURNVOID | OP_RETURNVALUE => {
                assert_eq!(i.op == OP_RETURNVALUE, returns_value);
                assert_eq!(stack, i32::from(returns_value));
                assert_eq!(scope, 1);
                continue;
            }
            _ => panic!("unexpected helper opcode {:02x}", i.op),
        };
        if matches!(i.op, OP_GETLOCAL | OP_SETLOCAL) {
            assert!(i.a < local_count);
        } else if matches!(i.op, OP_GETLOCAL0..=OP_GETLOCAL3) {
            assert!(u32::from(i.op - OP_GETLOCAL0) < local_count);
        }
        assert!(stack >= pops, "stack underflow at {:x}", i.at);
        let next_stack = stack - pops + pushes;
        assert!(next_stack <= max);
        let next = (next_stack, scope + i32::from(i.op == OP_PUSHSCOPE));
        queue.push_back((idx + 1, next.0, next.1));
        if let Some(target) = i.target {
            let to = ins.binary_search_by_key(&target, |op| op.at).unwrap();
            queue.push_back((to, next.0, next.1));
        }
    }
    assert_eq!(visited.len(), ins.len());
}

#[test]
fn generated_scopes_operands_and_locals_are_balanced() {
    // A real small GFx fixture supplies syntactically usable pool data; the
    // stack check here does not pretend to execute Scaleform.
    let tiny = super::super::tests::input_icon_v2_movie();
    let mut abc = input_abc(&tiny).expect("tiny real-shaped ABC");
    let s = Symbols::new(&mut abc, 2);
    checked_helper_stack(&build_clear(&s), 2, 4, false);
    checked_helper_stack(&build_install(&s), 5, 4, false);
    checked_helper_stack(&build_wiggle(&s), 3, 4, true);
}

#[test]
fn original_branches_relocate_and_ambiguous_entries_are_refused() {
    // iffalse crosses an inserted null/pop; targeting the insertion itself is rejected.
    let old = [
        0x26,
        OP_IFFALSE,
        2,
        0,
        0,
        OP_PUSHNULL,
        OP_POP,
        OP_RETURNVOID,
    ];
    let ins = decode(&old).unwrap();
    let injected = [OP_PUSHNULL, OP_POP];
    let ok = splice(&old, &ins, vec![(5, injected.to_vec())]).unwrap();
    assert_eq!(decode(&ok).unwrap()[1].target, Some(9));
    assert!(splice(&old, &ins, vec![(7, injected.to_vec())]).is_none());
    assert!(splice(&old, &ins, vec![(2, injected.to_vec())]).is_none());
}

#[test]
fn basic_model_has_equal_edges_and_follows_absolute_wiggle() {
    for (center, expected) in [
        (32.0, 0.0),
        (46.0, 14.0),
        (40.0, 8.0),
        (60.0, 28.0),
        (27.25, -4.75),
    ] {
        let dx = -32.0 + center;
        assert_eq!(dx, expected);
        for base in [32.0, 27.0, 39.5, 32.0] {
            for scale in [1.0, 0.8, 0.92, 1.16] {
                let projected_center: f64 = (base + dx) + scale * (-32.0 - dx + center);
                assert!((projected_center - (base + dx)).abs() <= 1.0e-9);
                let movement = (base + dx + scale * (-32.0 - dx)) - (base + scale * -32.0);
                assert!((movement - (1.0 - scale) * dx).abs() <= 1.0e-9);
            }
        }
    }
}

fn input_abc(movie: &[u8]) -> Option<Abc<'_>> {
    let first = read_rect_end(movie, 8)? + 4;
    for tag in read_tags(movie, first..movie.len())? {
        if tag.code == DO_ABC {
            let b = &movie[tag.body];
            let offset = b[4..].iter().position(|&v| v == 0)? + 5;
            let abc = Abc::parse(&b[offset..])?;
            if abc
                .instances
                .iter()
                .any(|i| abc.trait_short_name(i.name) == Some(INPUT_ICON_CLS))
            {
                return Some(abc);
            }
        }
    }
    None
}

fn body<'a>(abc: &'a Abc<'_>, name: &[u8], kind: u8) -> &'a BodyInfo {
    let i = abc
        .instances
        .iter()
        .find(|i| abc.trait_short_name(i.name) == Some(INPUT_ICON_CLS))
        .unwrap();
    let id = i
        .traits
        .iter()
        .find(|t| t.kind == kind && abc.trait_short_name(t.name) == Some(name))
        .unwrap()
        .method
        .unwrap();
    abc.bodies.iter().find(|b| b.method == id).unwrap()
}

fn same_native_flow(old: &[Insn], new: &[Insn], added_mask: &[bool]) {
    assert_eq!(added_mask.len(), new.len());
    let filtered: Vec<_> = new
        .iter()
        .zip(added_mask)
        .filter_map(|(i, &ours)| (!ours).then_some(i))
        .collect();
    assert_eq!(old.len(), filtered.len());
    for (old_ins, new_ins) in old.iter().zip(&filtered) {
        assert_eq!(
            (old_ins.op, old_ins.a, old_ins.b),
            (new_ins.op, new_ins.a, new_ins.b)
        );
        match (old_ins.target, new_ins.target) {
            (Some(orig), Some(reloc)) => {
                let i = old.iter().position(|i| i.at == orig).unwrap();
                assert_eq!(filtered[i].at, reloc);
            }
            (a, b) => assert_eq!(a, b),
        }
    }
}

fn changed_native_paths(before: &Abc<'_>, after: &Abc<'_>) {
    let init = body(before, b"init", TRAIT_METHOD);
    let reset = body(before, b"reset", TRAIT_METHOD);
    let wiggle = body(before, b"updateWiggleAnimation", TRAIT_METHOD);
    let edited = [init.method, reset.method, wiggle.method];

    // The direct press setter, all easing/scale paths, rotator, ring and glow
    // bodies (even from the optional ring patch) must remain byte-for-byte.
    for original in &before.bodies {
        if !edited.contains(&original.method) {
            let unchanged = after
                .bodies
                .iter()
                .find(|b| b.method == original.method)
                .unwrap();
            assert_eq!(
                &before.bytes[original.full.clone()],
                &after.bytes[unchanged.full.clone()]
            );
        }
    }
    assert_eq!(
        &before.bytes[before.classes_raw.clone()],
        &after.bytes[after.classes_raw.clone()]
    );
    assert_eq!(
        &before.bytes[before.scripts_raw.clone()],
        &after.bytes[after.scripts_raw.clone()]
    );
    for (old, name) in [
        (init, b"init".as_slice()),
        (reset, b"reset"),
        (wiggle, b"updateWiggleAnimation"),
    ] {
        let new = body(after, name, TRAIT_METHOD);
        assert_eq!(old.locals, new.locals);
        assert_eq!(
            (old.scope_low, old.scope_high),
            (new.scope_low, new.scope_high)
        );
        assert!(new.stack >= old.stack + 2);
        let input = decode(&before.bytes[old.code.clone()]).unwrap();
        let output = decode(&after.bytes[new.code.clone()]).unwrap();
        let mut owned = vec![false; output.len()];
        for (index, i) in output.iter().enumerate() {
            if i.call(after, CLEAR, 0) {
                assert_eq!(index, 3);
                assert!(output[index - 1].load(0));
                owned[index - 1..=index].fill(true);
            }
            if i.call(after, INSTALL, 1) {
                assert_eq!(name, b"init");
                assert!(output[index - 3].call(after, b"addChild", 1));
                assert!(output[index - 2].load(0));
                assert!(output[index - 1].load(8));
                assert_eq!(output[index + 1].op, OP_JUMP);
                owned[index - 2..=index].fill(true);
            }
            if i.named(OP_CALLPROPERTY, after, WIGGLE) {
                assert_eq!(name, b"updateWiggleAnimation");
                assert_eq!(i.b, 1);
                assert!(output[index - 1].load(1));
                assert!(output[index - 2].load(0));
                assert!(output[index - 3].named(OP_GETPROPERTY, after, b"iconContainer"));
                assert!(output[index + 1].named(OP_SETPROPERTY, after, b"x"));
                owned[index - 2] = true;
                owned[index] = true;
            }
        }
        assert_eq!(
            owned.iter().filter(|&&on| on).count(),
            if name == b"init" { 5 } else { 2 }
        );
        same_native_flow(&input, &output, &owned);
    }
    for (name, args, returns) in [(CLEAR, 2, false), (INSTALL, 5, false), (WIGGLE, 3, true)] {
        let new = body(after, name, TRAIT_METHOD);
        assert_eq!(
            (new.scope_low, new.scope_high),
            (init.scope_low, init.scope_high)
        );
        assert!(new.scope_high > new.scope_low);
        assert_eq!(new.locals, args);
        checked_helper_stack(
            &after.bytes[new.code.clone()],
            new.locals,
            new.stack as i32,
            returns,
        );
    }
}

fn known_movie(
    file: &mut std::fs::File,
    offset: u64,
    packed: usize,
    expanded: usize,
    blocks: usize,
) -> Vec<u8> {
    file.seek(SeekFrom::Start(offset)).unwrap();
    let mut zip = vec![0; packed];
    file.read_exact(&mut zip).unwrap();
    let mut out = Vec::with_capacity(expanded);
    let mut from = 0;
    for index in 0..blocks {
        let mut d = zlib_rs::Inflate::new(true, 15);
        let mut block = vec![0; 65537];
        let status = d
            .decompress(&zip[from..], &mut block, zlib_rs::InflateFlush::NoFlush)
            .unwrap();
        assert_eq!(status, zlib_rs::Status::StreamEnd);
        out.extend_from_slice(&block[..d.total_out() as usize]);
        from += d.total_in() as usize;
        if index + 1 < blocks {
            from += zip[from..]
                .windows(2)
                .take(4097)
                .position(|sig| sig == b"\x78\xda")
                .unwrap();
        }
    }
    assert_eq!(from, packed);
    assert_eq!(out.len(), expanded);
    assert_eq!(&out[..3], b"GFX");
    assert_eq!(
        u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize,
        expanded
    );
    out
}

/// Explicit opt-in. Never make source tests require a copy of the game's assets.
/// LARP_TEST_CAP_PIVOT_RPF=D:\GTA6\data.rpf cargo test ... actual_input_icon_v2_three_movies -- --ignored
#[test]
#[ignore = "requires locally installed unencrypted UI fixtures via LARP_TEST_CAP_PIVOT_RPF"]
fn actual_input_icon_v2_three_movies() {
    let path =
        std::env::var_os("LARP_TEST_CAP_PIVOT_RPF").expect("explicit real-asset path required");
    let mut file = std::fs::File::open(path).unwrap();
    for (name, offset, packed, expanded, blocks) in [
        ("generic", 0x1176_F000, 0x160ce, 314641, 5),
        ("hud", 0x1178_6000, 0x5097e, 824949, 13),
        ("map", 0x117D_A000, 0x35f1b, 777092, 12),
    ] {
        let original = known_movie(&mut file, offset, packed, expanded, blocks);
        #[cfg(windows)]
        {
            use super::super::super::hook::patch_animated_prompt;
            // Change an exact signature without touching the ring's target methods.
            let signature = b"updateWiggleAnimation";
            let mismatches: Vec<_> = original
                .windows(signature.len())
                .enumerate()
                .filter_map(|(i, bytes)| (bytes == signature).then_some(i))
                .collect();
            assert!(!mismatches.is_empty(), "{name} requires a native wiggle signature");
            let mut unsupported = original.clone();
            for i in mismatches {
                unsupported[i] = b'X';
            }
            assert_eq!(
                patch_pivot_movie(&unsupported),
                Err("missing animation method"),
                "{name} refused signature"
            );
            assert_eq!(
                patch_animated_prompt(&unsupported, name, false, true),
                (None, false, false),
                "{name} must leave the native movie untouched on pivot refusal"
            );
            let ring_only = super::super::patch_movie(&unsupported)
                .expect("valid hold-ring fixture")
                .expect("hold-ring rewrite applies independently");
            assert_eq!(
                patch_animated_prompt(&unsupported, name, true, true),
                (Some(ring_only), true, false),
                "{name} must keep the exact ring-only result on pivot refusal"
            );
            assert_eq!(
                patch_animated_prompt(&original, name, false, false),
                (None, false, false),
                "{name} both patches disabled"
            );
            eprintln!("{name}: refused pivot preserves native or ring-only movie byte for byte");
        }
        let ring = patch_movie_style(&original, true)
            .unwrap_or_else(|e| panic!("{name} ring: {e}"))
            .expect("real ring target");
        for (kind, fixture) in [("standalone", original), ("after-ring", ring)] {
            let patched = patch_pivot_movie(&fixture)
                .unwrap_or_else(|e| panic!("{name} {kind} pivot: {e}"))
                .expect("real pivot target");
            changed_native_paths(&input_abc(&fixture).unwrap(), &input_abc(&patched).unwrap());
            assert!(patch_pivot_movie(&patched).unwrap().is_none());
            eprintln!(
                "{name} {kind}: all native paths verified except the three narrow, branch-safe insertion sites"
            );
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Null,
    Num(f64),
    Bool(bool),
    Text(u32),
    Object(u32),
}

impl Value {
    fn num(self) -> f64 {
        let Self::Num(n) = self else {
            panic!("not numeric: {self:?}")
        };
        n
    }

    fn obj(self) -> u32 {
        let Self::Object(n) = self else {
            panic!("not a display object: {self:?}")
        };
        n
    }
}

/// Executes just the generated helper instructions, not native engine timing.
/// The real-movie test independently checks actual call sites and stack usage.
#[derive(Default)]
struct DisplayModel {
    fields: HashMap<(u32, u32), Value>,
}

impl DisplayModel {
    fn set(&mut self, receiver: u32, field: u32, value: Value) {
        self.fields.insert((receiver, field), value);
    }

    fn get(&self, receiver: u32, field: u32) -> Value {
        self.fields
            .get(&(receiver, field))
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn execute(&mut self, pool: &Abc<'_>, s: &Symbols, code: &[u8], arg: Value) -> Value {
        let ins = decode(code).unwrap();
        let mut locals = [Value::Object(0), arg, Value::Null, Value::Null, Value::Null];
        let mut stack = Vec::new();
        let mut ip = 0;
        for _ in 0..ins.len() {
            let i = ins[ip];
            ip += 1;
            let pop = |stack: &mut Vec<Value>| stack.pop().expect("underflow");
            let mut branch = false;
            match i.op {
                OP_GETLOCAL0..=OP_GETLOCAL3 => {
                    stack.push(locals[(i.op - OP_GETLOCAL0) as usize].clone())
                }
                OP_GETLOCAL => stack.push(locals[i.a as usize].clone()),
                OP_SETLOCAL => locals[i.a as usize] = pop(&mut stack),
                OP_PUSHSCOPE => {
                    assert_eq!(pop(&mut stack), Value::Object(0));
                }
                OP_PUSHNULL => stack.push(Value::Null),
                OP_PUSHBYTE => stack.push(Value::Num(i.a as i8 as f64)),
                OP_PUSHDOUBLE => {
                    let j = i.a as usize - 1;
                    let n = pool
                        .doubles
                        .iter()
                        .chain(&pool.extra_doubles)
                        .nth(j)
                        .unwrap();
                    stack.push(Value::Num(*n));
                }
                OP_PUSHSTRING => stack.push(Value::Text(i.a)),
                OP_GETPROPERTY => {
                    let recv = pop(&mut stack).obj();
                    stack.push(self.get(recv, i.a));
                }
                OP_SETPROPERTY => {
                    let value = pop(&mut stack);
                    let recv = pop(&mut stack).obj();
                    self.set(recv, i.a, value);
                }
                OP_CONVERT_D => assert!(matches!(stack.last(), Some(Value::Num(_)))),
                OP_IN => {
                    let recv = pop(&mut stack).obj();
                    assert_eq!(pop(&mut stack), Value::Text(s.cap_center_string));
                    stack.push(Value::Bool(self.fields.contains_key(&(recv, s.cap_center))));
                }
                OP_TYPEOF => {
                    let ty = if matches!(pop(&mut stack), Value::Num(_)) {
                        s.number_string
                    } else {
                        0
                    };
                    stack.push(Value::Text(ty));
                }
                OP_ADD | OP_SUBTRACT => {
                    let rhs = pop(&mut stack).num();
                    let lhs = pop(&mut stack).num();
                    stack.push(Value::Num(if i.op == OP_ADD {
                        lhs + rhs
                    } else {
                        lhs - rhs
                    }));
                }
                OP_IFEQ | OP_IFNE | OP_IFNLT | OP_IFNGT => {
                    let rhs = pop(&mut stack);
                    let lhs = pop(&mut stack);
                    branch = match i.op {
                        OP_IFEQ => lhs == rhs,
                        OP_IFNE => lhs != rhs,
                        OP_IFNLT => {
                            lhs.num().partial_cmp(&rhs.num()) != Some(std::cmp::Ordering::Less)
                        }
                        _ => lhs.num().partial_cmp(&rhs.num()) != Some(std::cmp::Ordering::Greater),
                    };
                }
                OP_IFFALSE => branch = pop(&mut stack) == Value::Bool(false),
                OP_CALLPROPVOID => {
                    assert_eq!((i.a, i.b), (s.clear, 0));
                    assert_eq!(pop(&mut stack), Value::Object(0));
                    self.execute(pool, s, &build_clear(s), Value::Null);
                }
                OP_RETURNVOID => {
                    assert!(stack.is_empty());
                    return Value::Null;
                }
                OP_RETURNVALUE => {
                    assert_eq!(stack.len(), 1);
                    return pop(&mut stack);
                }
                _ => panic!("model lacks {:02x}", i.op),
            }
            if branch {
                ip = ins
                    .binary_search_by_key(&i.target.unwrap(), |i| i.at)
                    .unwrap();
            }
        }
        panic!("helper fell through / contains a loop");
    }
}

#[test]
fn emitted_helpers_preserve_wiggle_and_clear_reused_or_unknown_children() {
    let tiny = super::super::tests::input_icon_v2_movie();
    let mut abc = input_abc(&tiny).unwrap();
    let s = Symbols::new(&mut abc, 2);
    let install = build_install(&s);
    let clear = build_clear(&s);
    let wiggle = build_wiggle(&s);
    let mut state = DisplayModel::default();
    state.set(0, s.icon_container, Value::Object(1));
    state.set(1, s.num_children, Value::Num(1.0));
    state.set(1, s.x, Value::Num(32.0));
    for child in 2..=8 {
        state.set(child, s.parent, Value::Object(1));
        state.set(child, s.x, Value::Num(-32.0));
        state.set(child, s.scale_x, Value::Num(1.0));
        state.set(child, s.rotation, Value::Num(0.0));
    }
    state.set(2, s.cap_center, Value::Num(46.0));
    state.execute(&abc, &s, &install, Value::Object(2));
    // Simulate a duplicate helper call and repeated/absolute native wiggle.
    state.execute(&abc, &s, &install, Value::Object(2));
    assert_eq!(state.get(1, s.x), Value::Num(46.0));
    assert_eq!(state.get(2, s.x), Value::Num(-46.0));
    for raw in [35.0, 30.0, 26.5, 32.0, 36.25] {
        let final_x = state.execute(&abc, &s, &wiggle, Value::Num(raw));
        assert_eq!(final_x, Value::Num(raw + 14.0));
        state.set(1, s.x, final_x);
    }
    // Native init calls our cleanup before deciding whether it loads a new
    // icon or appends its fallback while leaving the old child in the slot.
    state.execute(&abc, &s, &clear, Value::Null);
    assert_eq!(state.get(1, s.x), Value::Num(36.25));
    assert_eq!(state.get(2, s.x), Value::Num(-32.0));
    assert_eq!(state.get(0, s.child), Value::Null);
    state.set(4, s.cap_center, Value::Num(32.0));
    state.set(5, s.cap_center, Value::Text(s.number_string));
    state.set(6, s.cap_center, Value::Num(f64::NAN));
    state.set(7, s.cap_center, Value::Num(f64::INFINITY));
    state.set(8, s.cap_center, Value::Num(60.0));
    state.set(8, s.scale_x, Value::Num(0.75));
    for child in 3..=8 {
        state.execute(&abc, &s, &install, Value::Object(child));
        assert_eq!(
            state.get(1, s.x),
            Value::Num(36.25),
            "non-target child {child}"
        );
        assert_eq!(state.get(child, s.x), Value::Num(-32.0));
        assert_eq!(state.get(0, s.child), Value::Null);
    }
    state.set(3, s.cap_center, Value::Num(60.0));
    state.execute(&abc, &s, &install, Value::Object(3));
    assert_eq!(state.get(1, s.x), Value::Num(64.25));
    assert_eq!(state.get(3, s.x), Value::Num(-60.0));
    state.execute(&abc, &s, &clear, Value::Null);
    state.execute(&abc, &s, &clear, Value::Null);
    // Native reset restores design baseline; reinstalling the same old cap
    // after reuse computes its own offset instead of inheriting the previous.
    state.set(1, s.x, Value::Num(32.0));
    state.execute(&abc, &s, &install, Value::Object(2));
    assert_eq!(state.get(1, s.x), Value::Num(46.0));
    assert_eq!(state.get(2, s.x), Value::Num(-46.0));
}
