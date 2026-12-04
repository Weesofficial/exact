//! The plan format: canonical bytes round-trip, loading is a validation pass,
//! and values conform to their shapes or are refused.

use exact_plan::asm::Asm;
use exact_plan::builder::{Face, PlanBuilder};
use exact_plan::bytes::Reader;
use exact_plan::{
    BindingKind, BindingsRow, Code, CodeError, EventKind, Opcode, Plan, PlanError, RegionKind,
    StackMemberKind, Stdlib, TypeKind, Value, FORMAT_DIGEST, HOST_FONT_STACK,
};

/// A small but complete plan: a counter slot, a derive, a resource, an
/// action with a write, a timer, a root node with a text binding, and a
/// `if` region with two arms.
fn sample() -> Plan {
    let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
    let number = b.primitive(TypeKind::Number);
    let string = b.primitive(TypeKind::String);
    let station = b.record("Station", &[("id", string), ("name", string)]);
    let stations = b.list(station);
    let zero = b.constant(&Value::Number(0.0));
    let count = b.slot("count", number, zero);
    let mut body = Asm::new();
    body.load_slot(count).number(2.0).simple(Opcode::Mul);
    let body = b.code(body);
    let doubled = b.derive("doubled", number, body);
    let arg = b.constant(&Value::str("mv"));
    let initial = Value::list(vec![Value::record(vec![
        Value::str("mv"),
        Value::str("Mountain View"),
    ])]);
    let res = b.resource("nearby", "stations_near", &[arg], stations, Some(&initial));
    b.set_resource_initial_args(res, &[Value::str("mv")]);
    let mut inc = Asm::new();
    inc.load_slot(count)
        .number(1.0)
        .simple(Opcode::Add)
        .store_slot(count);
    let inc = b.code(inc);
    let tick = b.action("tick", &[], &[count], inc);
    b.timer(1000, tick, false);
    let mut text = Asm::new();
    text.load_derive(doubled).call(Stdlib::ToString);
    let text = b.code(text);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let _label = b.node(
        1,
        Some(root),
        None,
        0,
        &[BindingsRow {
            kind: BindingKind::Prop,
            id: 0,
            expr: text,
            written: true,
        }],
        &[(EventKind::Press, tick, &[])],
        None,
    );
    let mut cond = Asm::new();
    cond.load_slot(count).number(3.0).simple(Opcode::Gt);
    let cond = b.code(cond);
    let unit = b.constant(&Value::Unit);
    let (_region, arms) = b.region(RegionKind::When, Some(root), None, 1, cond, unit, 2);
    b.node(1, None, Some(arms[0]), 0, &[], &[], None);
    b.finish().unwrap()
}

fn decode_with_body(
    plan: &Plan,
    body: &[u8],
    assign: impl FnOnce(&mut Plan, Code),
) -> Result<(), PlanError> {
    assert!(!body.is_empty());
    let mut builder = PlanBuilder::from_plan(plan.clone());
    let mut placeholder = Asm::new();
    for _ in 1..body.len() {
        placeholder.simple(Opcode::Unit);
    }
    let handle = builder.code(placeholder);
    let mut plan = builder.finish().unwrap();
    assign(&mut plan, handle);
    let mut bytes = plan.encode();
    let pool = plan.wire_code_pool();
    let mut locations = bytes
        .windows(pool.len())
        .enumerate()
        .filter_map(|(at, window)| (window == pool).then_some(at));
    let end = locations.next().unwrap() + pool.len();
    assert!(locations.next().is_none());
    bytes[end - body.len()..end].copy_from_slice(body);
    Plan::decode(&bytes).map(drop)
}

#[test]
fn a_plan_round_trips_and_its_bytes_are_canonical() {
    let plan = sample();
    let bytes = plan.encode();
    assert_eq!(&bytes[..4], b"EXPL");
    let decoded = Plan::decode(&bytes).unwrap();
    assert_eq!(decoded, plan);
    assert_eq!(decoded.encode(), bytes, "re-encoding is byte-identical");
    assert_eq!(sample().encode(), bytes, "building twice is byte-identical");
}

#[test]
fn plan_stacks_stop_before_the_host_font_stack() {
    let mut plan = sample();
    let stack = plan.stacks[0].clone();
    let limit = usize::from(HOST_FONT_STACK);
    plan.stacks.resize(limit, stack.clone());
    plan.validate().unwrap();
    plan.stacks.push(stack);
    assert_eq!(plan.validate(), Err(PlanError::TooManyStacks(limit + 1)));
}

#[test]
fn structure_remaps_table_and_bytecode_strings_independently_of_interning_order() {
    let plan = |words: [&str; 2], literal: &str| {
        let mut b = PlanBuilder::new(0, 0);
        for word in words {
            b.str(word);
        }
        let string = b.primitive(TypeKind::String);
        let mut body = Asm::new();
        body.str(b.str(literal));
        let body = b.code(body);
        b.derive("first", string, body);
        b.finish().unwrap()
    };
    let a = plan(["first", "second"], "second");
    let b = plan(["second", "first"], "second");
    assert_ne!(a.encode(), b.encode());
    assert_eq!(a.structure(), b.structure());
    let other = plan(["first", "second"], "first");
    assert_ne!(a.structure(), other.structure());
}

#[test]
fn resource_context_defaults_to_zero_and_decoding_refuses_an_oversized_tail() {
    let plan = sample();
    assert_eq!(plan.resources[0].context, 0);
    let mut b = PlanBuilder::from_plan(plan);
    let resource = exact_plan::ResourcesId(0);
    b.set_resource_context(resource, 1);
    let plan = b.finish().unwrap();
    assert_eq!(plan.resources[0].context, 1, "an empty identity is valid");
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);

    let mut bad = plan.clone();
    bad.resources[0].context = 2;
    assert!(matches!(
        Plan::decode(&bad.encode()),
        Err(PlanError::BadReference {
            table: "resources",
            row: 0,
            field: "context",
        })
    ));
    let mut b = PlanBuilder::from_plan(plan);
    let string = b.primitive(TypeKind::String);
    let empty = b.resource("empty", "empty", &[], string, None);
    b.set_resource_context(empty, 1);
    assert!(matches!(
        b.finish(),
        Err(PlanError::BadReference {
            table: "resources",
            row: 1,
            field: "context",
        })
    ));
}

/// A plan linked into the program decodes to the same plan, its pools and
/// its lent tables left in the program's bytes until a row is edited.
#[test]
fn a_static_plan_lends_pools_and_rows_until_mutated() {
    let mut plan = sample();
    let mut binding = plan.binding(exact_plan::BindingsId(0));
    binding.id = 0x1234;
    binding.kind = BindingKind::Style;
    binding.written = false;
    plan.bindings.to_mut().push(binding);
    plan.nodes.to_mut()[1].bindings.len = 2;
    plan.nodes.to_mut()[1].order = 0x1234_5678;
    plan.nodes.to_mut()[1].node_type = 0xab;
    plan.validate().unwrap();
    let bytes: &'static [u8] = plan.encode().leak();
    let decoded = Plan::decode_static(bytes).unwrap();
    let owned = Plan::decode(bytes).unwrap();
    assert_eq!(decoded, plan);
    assert_eq!(decoded, owned);
    assert_eq!(decoded.encode(), bytes);
    assert_eq!(decoded.structure(), owned.structure());
    assert!(decoded.bindings.is_lent());
    assert!(decoded.nodes.is_lent());
    assert!(!owned.bindings.is_lent());
    assert!(!owned.nodes.is_lent());
    assert!(!plan.bindings.is_lent());
    assert!(!plan.nodes.is_lent());
    assert!(!decoded.data.is_empty());
    assert!(matches!(decoded.data, std::borrow::Cow::Borrowed(_)));
    assert!(bytes.as_ptr_range().contains(&decoded.data.as_ptr()));
    assert!(matches!(owned.data, std::borrow::Cow::Owned(_)));
    assert!(bytes
        .as_ptr_range()
        .contains(&decoded.wire_code_pool().as_ptr()));
    assert!(!decoded.bindings.is_empty());
    assert!(!decoded.nodes.is_empty());
    assert_eq!(decoded.bindings.iter().len(), owned.bindings.len());
    assert_eq!(decoded.nodes.iter().len(), owned.nodes.len());
    for (i, row) in owned.bindings.iter().enumerate() {
        assert_eq!(decoded.binding(exact_plan::BindingsId(i as u32)), row);
    }
    for (i, row) in owned.nodes.iter().enumerate() {
        assert_eq!(decoded.node(exact_plan::NodesId(i as u32)), row);
    }
    for i in [decoded.bindings.len(), usize::MAX] {
        assert_eq!(decoded.bindings.get(i), None);
    }
    for i in [decoded.nodes.len(), usize::MAX] {
        assert_eq!(decoded.nodes.get(i), None);
    }
    let mut edited = decoded.clone();
    assert!(edited.bindings.is_lent());
    assert!(edited.nodes.is_lent());
    edited.bindings.to_mut()[0].written = false;
    assert!(!edited.bindings.is_lent());
    assert!(edited.nodes.is_lent());
    edited.nodes.to_mut()[0].order = 7;
    assert!(!edited.nodes.is_lent());
    assert!(decoded.binding(exact_plan::BindingsId(0)).written);
    assert_eq!(decoded.node(exact_plan::NodesId(0)).order, 0);
    assert_ne!(edited, decoded);
    edited.validate().unwrap();
    assert_eq!(Plan::decode(&edited.encode()).unwrap(), edited);
    let pointer = edited.bindings.to_mut().as_ptr();
    assert_eq!(edited.bindings.to_mut().as_ptr(), pointer);
    let mut builder = PlanBuilder::from_plan(decoded.clone());
    builder.node(
        0,
        None,
        None,
        9,
        &[decoded.binding(exact_plan::BindingsId(0))],
        &[],
        None,
    );
    let built = builder.finish().unwrap();
    assert!(!built.bindings.is_lent());
    assert!(!built.nodes.is_lent());
    assert_eq!(built.nodes.len(), decoded.nodes.len() + 1);
    assert_eq!(built.bindings.len(), decoded.bindings.len() + 1);

    let empty = PlanBuilder::new(0, 0).finish().unwrap().encode().leak();
    let empty = Plan::decode_static(empty).unwrap();
    assert!(empty.bindings.is_lent() && empty.bindings.is_empty());
    assert!(empty.nodes.is_lent() && empty.nodes.is_empty());
    assert_eq!(empty.bindings.get(0), None);
    assert_eq!(empty.nodes.iter().next(), None);
}

#[test]
fn static_decode_refuses_truncation_corrupt_rows_and_bad_references() {
    let plan = sample();
    let bytes: &'static [u8] = plan.encode().leak();
    for end in 0..bytes.len() {
        let owned = Plan::decode(&bytes[..end]).unwrap_err();
        assert_eq!(
            Plan::decode_static(&bytes[..end]).unwrap_err(),
            owned,
            "end {end}"
        );
    }
    let mut other = plan.clone();
    other.bindings.to_mut()[0].kind = BindingKind::Style;
    other.bindings.to_mut()[0].written = false;
    other.nodes.to_mut()[0].parent = Some(exact_plan::NodesId(1));
    other.nodes.to_mut()[0].bindings.len = 1;
    let other = other.encode();
    for at in (0..bytes.len()).filter(|&i| bytes[i] != other[i]) {
        let mut bad = bytes.to_vec();
        bad[at] = 0xfe;
        let owned = Plan::decode(&bad).unwrap_err();
        assert_eq!(
            Plan::decode_static(bad.leak()).unwrap_err(),
            owned,
            "byte {at}"
        );
    }
    let mut cycle = plan;
    cycle.nodes.to_mut()[0].parent = Some(exact_plan::NodesId(1));
    assert!(matches!(
        Plan::decode_static(cycle.encode().leak()),
        Err(PlanError::SiteTooDeep { .. })
    ));
}

/// A face at `weight` (one weight, or a range) of normal width.
fn face(source: &str, weight: [u16; 2]) -> Face<'_> {
    Face {
        source,
        weight,
        stretch: [1000, 1000],
        italic: false,
    }
}

#[test]
fn font_tables_round_trip_and_validate_their_identity_graph() {
    let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
    let family = b.font_family(
        "Fixture Sans",
        &[
            face("assets/FixtureSans.ttf", [400, 400]),
            face("assets/FixtureSans-Bold.ttf", [700, 700]),
        ],
    );
    let stack = b.font_stack(&[(StackMemberKind::Family, Some(family))]);
    let plan = b.finish().unwrap();
    assert_eq!(stack.0, 8, "the eight generic stacks keep their low ids");
    assert_eq!(plan.families.len(), 1);
    assert_eq!(plan.faces.len(), 2);
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);

    let mut duplicate_coordinate = plan.clone();
    duplicate_coordinate.faces[1].weight = 400;
    duplicate_coordinate.faces[1].weight_max = 400;
    assert_eq!(
        duplicate_coordinate.validate(),
        Err(PlanError::DuplicateFace {
            family: 0,
            face: 1,
            weight: 400,
            italic: false,
        })
    );

    // A variable face's ranges: one face beside the static ones is not a
    // duplicate, and a range that runs backwards is refused.
    let mut ranged = plan.clone();
    ranged.faces[1].weight = 100;
    ranged.faces[1].weight_max = 900;
    ranged.faces[1].stretch_min = 750;
    ranged.faces[1].stretch_max = 1250;
    assert_eq!(ranged.validate(), Ok(()));
    let mut backwards = ranged.clone();
    backwards.faces[1].weight_max = 99;
    assert_eq!(
        backwards.validate(),
        Err(PlanError::FaceWeight {
            face: 1,
            weight: 100
        })
    );
    let mut narrow = ranged;
    narrow.faces[1].stretch_max = 700;
    assert_eq!(narrow.validate(), Err(PlanError::FaceStretch { face: 1 }));

    let mut dangling = plan.clone();
    dangling.stack_members[8].family = Some(exact_plan::FamiliesId(99));
    assert_eq!(
        dangling.validate(),
        Err(PlanError::BadReference {
            table: "stack_members",
            row: 8,
            field: "family",
        })
    );

    for generic in [StackMemberKind::Serif, StackMemberKind::AppleSystem] {
        let mut not_a_family = plan.clone();
        not_a_family.stack_members[8].kind = generic;
        assert_eq!(
            not_a_family.validate(),
            Err(PlanError::StackMember { member: 8 })
        );
    }
}

#[test]
fn font_sources_are_portable_local_relative_paths() {
    let build = |source: &str| {
        let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
        let family = b.font_family("Fixture Sans", &[face(source, [400, 400])]);
        b.font_stack(&[(StackMemberKind::Family, Some(family))]);
        b.finish()
    };
    assert!(build("assets/Fixture Sans.ttf").is_ok());
    for source in [
        "",
        "/font.ttf",
        "//host/font.ttf",
        "https://example.invalid/font.ttf",
        "data:font/ttf,bytes",
        "../font.ttf",
        "assets/../font.ttf",
        "./font.ttf",
        "assets/font.ttf?version=1",
        "assets/font.ttf#face",
        "assets\\font.ttf",
        "assets/%2e%2e/font.ttf",
        "assets//font.ttf",
    ] {
        assert_eq!(
            build(source),
            Err(PlanError::FaceSource { face: 0 }),
            "accepted {source:?}"
        );
    }
}

/// A bool is 0 or 1. Any other byte is refused, not read as `true`: a
/// binding's `written` is a claim about its author (LLP 1115.000 D2).
#[test]
fn a_bool_is_zero_or_one_and_nothing_else() {
    let written = sample();
    let mut implied = sample();
    implied.bindings.to_mut()[0].written = false;
    let (a, b) = (written.encode(), implied.encode());
    let differing: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!(differing.len(), 1, "the bit is one byte of the plan");
    let at = differing[0];
    assert_eq!((a[at], b[at]), (1, 0));
    let mut corrupt = a.clone();
    corrupt[at] = 2;
    assert_eq!(
        Plan::decode(&corrupt),
        Err(PlanError::UnknownEnum {
            table: "bindings",
            field: "written",
            value: 2
        })
    );
}

#[test]
fn host_event_kinds_round_trip_through_the_enum_codec() {
    for event in [
        EventKind::Load,
        EventKind::Message,
        EventKind::Contextmenu,
        EventKind::Dblclick,
        EventKind::Swiperight,
        EventKind::Swipeleft,
        EventKind::Scrolldragstart,
        EventKind::Scrolldragend,
    ] {
        let mut plan = sample();
        plan.handlers[0].event = event;
        let decoded = Plan::decode(&plan.encode()).unwrap();
        assert_eq!(decoded.handlers[0].event, event);
    }
}

#[test]
fn loading_is_a_validation_pass() {
    let plan = sample();
    let good = plan.encode();

    // A different format digest is refused before any table is read.
    let mut bad = good.clone();
    bad[8..16].copy_from_slice(&(FORMAT_DIGEST ^ 1).to_le_bytes());
    assert!(matches!(
        Plan::decode(&bad),
        Err(PlanError::FormatDigestMismatch { .. })
    ));

    // Truncation anywhere is a typed refusal, never a partial plan.
    for cut in [0, 3, 20, good.len() / 2, good.len() - 1] {
        assert!(Plan::decode(&good[..cut]).is_err(), "cut at {cut}");
    }

    // Trailing bytes are refused.
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Plan::decode(&long), Err(PlanError::TrailingBytes(1)));

    // A dangling row reference is named by table, row, and field.
    let mut dangling = plan.clone();
    dangling.derives[0].ty = exact_plan::TypesId(999);
    assert_eq!(
        dangling.validate(),
        Err(PlanError::BadReference {
            table: "derives",
            row: 0,
            field: "ty"
        })
    );
    let bytes = dangling.encode();
    assert!(
        Plan::decode(&bytes).is_err(),
        "encoded dangling reference is refused on load"
    );

    let with_body = |body: &[u8]| decode_with_body(&plan, body, |p, c| p.derives[0].body = c);
    // A code body that indexes a missing slot is refused by pc and table.
    assert_eq!(
        with_body(&[Opcode::LoadSlot as u8, 7, 0, 0, 0, Opcode::Return as u8]),
        Err(PlanError::BadCode {
            table: "derives",
            row: 0,
            field: "body",
            error: CodeError::BadIndex {
                pc: 0,
                table: "slots",
                index: 7
            }
        })
    );

    // A body without a terminating Return is refused.
    assert!(matches!(
        with_body(&[Opcode::Unit as u8]),
        Err(PlanError::BadCode {
            error: CodeError::NoReturn,
            ..
        })
    ));

    // An unknown opcode byte is refused.
    assert!(matches!(
        with_body(&[250, Opcode::Return as u8]),
        Err(PlanError::BadCode {
            error: CodeError::UnknownOpcode { pc: 0, byte: 250 },
            ..
        })
    ));
}

#[test]
fn mutations_require_an_option_slot_of_their_result_type_owned_as_they_are() {
    let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
    let number = b.primitive(TypeKind::Number);
    let string = b.primitive(TypeKind::String);
    let optional_number = b.option(number);
    let none = b.constant(&Value::NONE);
    let slot = b.slot("result", optional_number, none);
    let unit = b.constant(&Value::Unit);
    let (_, arms) = b.region(RegionKind::Each, None, None, 0, unit, unit, 1);
    let owner = arms[0];
    b.mutation("save", slot, number);
    let valid = b.finish().unwrap();

    let assert_refused = |plan: Plan, error: PlanError| {
        assert_eq!(plan.validate(), Err(error.clone()));
        assert_eq!(
            PlanBuilder::from_plan(plan.clone()).finish(),
            Err(error.clone()),
            "the builder gate must enforce the semantic relation"
        );
        assert_eq!(
            Plan::decode(&plan.encode()),
            Err(error),
            "the decoder gate must enforce the semantic relation"
        );
    };

    let mut wrong_inner = valid.clone();
    wrong_inner.mutations[0].ty = string;
    assert_refused(
        wrong_inner,
        PlanError::MutationSlotType {
            mutation: 0,
            slot: 0,
        },
    );

    let mut non_option = valid.clone();
    non_option.slots[0].ty = number;
    assert_refused(
        non_option,
        PlanError::MutationSlotType {
            mutation: 0,
            slot: 0,
        },
    );

    let mut row_owned = valid.clone();
    row_owned.slots[0].owner = Some(owner);
    assert_refused(
        row_owned.clone(),
        PlanError::MutationSlotOwned {
            mutation: 0,
            slot: 0,
        },
    );
    // A child's mutation owns its slot with the same arm (LLP 1035.005.004 D6).
    let mut owned = row_owned;
    owned.mutations[0].owner = Some(owner);
    assert!(owned
        .validate_mutation_slot(exact_plan::MutationsId(0))
        .is_ok());
    let mut stray = valid;
    stray.mutations[0].owner = Some(owner);
    assert_refused(
        stray,
        PlanError::MutationSlotOwned {
            mutation: 0,
            slot: 0,
        },
    );
}

#[test]
fn values_round_trip_and_conform_to_shapes() {
    let plan = sample();
    let station = exact_plan::TypesId(2);
    let stations = exact_plan::TypesId(3);
    let v = Value::list(vec![
        Value::record(vec![Value::str("a"), Value::str("A")]),
        Value::record(vec![Value::str("b"), Value::str("B")]),
    ]);
    let bytes = v.to_bytes();
    assert_eq!(Value::from_bytes(&bytes).unwrap(), v);
    assert!(v.conforms(&plan, stations));
    assert!(!v.conforms(&plan, station), "a list is not a record");
    let wrong = Value::list(vec![Value::record(vec![
        Value::Number(1.0),
        Value::str("A"),
    ])]);
    assert!(
        !wrong.conforms(&plan, stations),
        "a number where a string field is declared"
    );
    assert!(!Value::some(Value::Number(1.0)).conforms(&plan, exact_plan::TypesId(0)));

    // The resource's compiled initial value decodes from the data pool and conforms.
    let res = plan.resource(exact_plan::ResourcesId(0));
    let initial = Value::from_bytes(plan.bytes(res.initial)).unwrap();
    assert!(initial.conforms(&plan, res.ty));

    // Hostile value bytes are refused, never trusted.
    assert_eq!(Value::from_bytes(&[9]), Err(PlanError::UnknownValueTag(9)));
    assert!(
        Value::from_bytes(&[0, 0, 0, 0, 0, 0, 0, 0xf8, 0x7f]).is_err(),
        "NaN is refused"
    );
    let mut deep = Vec::new();
    deep.resize(100, 5);
    deep.push(3);
    assert_eq!(Value::from_bytes(&deep), Err(PlanError::ValueTooDeep));
    let deepest = (0..64).fold(Value::Unit, |v, _| Value::some(v));
    assert!(deepest.fits_codec());
    assert!(Value::from_bytes(&deepest.to_bytes()).is_ok());
    let too_deep = Value::some(deepest);
    assert!(!too_deep.fits_codec());
    assert_eq!(
        Value::from_bytes(&too_deep.to_bytes()),
        Err(PlanError::ValueTooDeep)
    );
    let mut r = Reader::new(&[6, 0xff, 0xff, 0xff, 0x7f]);
    assert!(
        matches!(Value::decode(&mut r), Err(PlanError::BadCount(_))),
        "a huge count is refused before allocation"
    );
}

#[test]
fn the_assembler_resolves_forward_jumps() {
    let mut asm = Asm::new();
    let else_ = asm.label();
    let end = asm.label();
    asm.bool(false)
        .jump_if_false(else_)
        .number(1.0)
        .jump(end)
        .place(else_)
        .number(2.0)
        .place(end);
    let bytes = asm.finish();
    // Bool(0) = 2 bytes; JumpIfFalse = 5; Number = 9; Jump = 5; -> else_ at 21, end at 30.
    assert_eq!(bytes[2], Opcode::JumpIfFalse as u8);
    assert_eq!(u32::from_le_bytes(bytes[3..7].try_into().unwrap()), 21);
    assert_eq!(bytes[16], Opcode::Jump as u8);
    assert_eq!(u32::from_le_bytes(bytes[17..21].try_into().unwrap()), 30);
    assert_eq!(*bytes.last().unwrap(), Opcode::Return as u8);
}

#[test]
fn control_flow_is_forward_only_and_instruction_aligned() {
    let plan = sample();
    let with_body = |body: &[u8]| decode_with_body(&plan, body, |p, c| p.slots[0].init = c);
    // A backward jump (`Jump 0; Return`) would loop forever at boot.
    assert!(matches!(
        with_body(&[Opcode::Jump as u8, 0, 0, 0, 0, Opcode::Return as u8]),
        Err(PlanError::BadCode {
            error: CodeError::BadJump { pc: 0, target: 0 },
            ..
        })
    ));
    // Jump 7 lands inside the Number operand (Number is at 5, 9 bytes long).
    let mut body = vec![Opcode::Jump as u8, 7, 0, 0, 0, Opcode::Number as u8];
    body.extend_from_slice(&1.0f64.to_le_bytes());
    body.push(Opcode::Return as u8);
    assert!(matches!(
        with_body(&body),
        Err(PlanError::BadCode {
            error: CodeError::BadJump { pc: 0, target: 7 },
            ..
        })
    ));
    // A forward jump to the Return is fine.
    assert_eq!(
        with_body(&[Opcode::Jump as u8, 5, 0, 0, 0, Opcode::Return as u8]),
        Ok(())
    );
}

#[test]
fn a_source_place_can_only_cross_preceding_component_or_fill_steps() {
    use exact_plan::{PlaceKind, RegionKind};
    let mut b = PlanBuilder::new(1, 2);
    let component = b.place_step(None, PlaceKind::Component, "App", 0, false);
    let tag = b.place_step(Some(component), PlaceKind::Element, "input", 0, false);
    let node = b.node(0, None, None, 0, &[], &[], None);
    b.set_node_place(node, tag);
    let unit = b.constant(&Value::Unit);
    let (region, _) = b.region(RegionKind::Each, None, None, 1, unit, unit, 1);
    let each = b.place_step(None, PlaceKind::Each, "row-key", 0, false);
    b.set_region_place(region, each);
    let plan = b.finish().unwrap();
    let mut invalid = plan.clone();
    invalid.place_steps[component.0 as usize].outer = Some(component);
    assert!(Plan::decode(&invalid.encode()).is_err());
    let mut invalid = plan.clone();
    invalid.place_steps[each.0 as usize].outer = Some(tag);
    assert!(Plan::decode(&invalid.encode()).is_err());
    let mut invalid = plan.clone();
    invalid.nodes.to_mut()[0].place = Some(each);
    assert!(Plan::decode(&invalid.encode()).is_err());
    let mut invalid = plan;
    invalid.regions[0].place = Some(component);
    assert!(Plan::decode(&invalid.encode()).is_err());
}

#[test]
fn region_topology_and_timer_progress_are_validated() {
    let plan = sample();
    let mut no_arms = plan.clone();
    no_arms.regions[0].arms.len = 0;
    assert!(matches!(
        no_arms.validate(),
        Err(PlanError::RegionArms {
            region: 0,
            kind: RegionKind::When,
            arms: 0
        })
    ));
    let mut stolen = plan.clone();
    stolen.arms[0].region = exact_plan::RegionsId(0);
    stolen.regions.push(exact_plan::RegionsRow {
        place: None,
        kind: RegionKind::Each,
        parent: None,
        arm: None,
        order: 9,
        subject: plan.regions[0].subject,
        key: plan.regions[0].key,
        arms: exact_plan::ArmsRange { start: 0, len: 1 },
    });
    assert!(matches!(
        stolen.validate(),
        Err(PlanError::ArmOwner { arm: 0 })
    ));
    let mut stuck = plan.clone();
    stuck.timers[0].interval_ms = 0;
    assert_eq!(stuck.validate(), Err(PlanError::ZeroInterval { timer: 0 }));
    // A one-shot timer is refused the same way: `after(0, x)` would fire at boot.
    stuck.timers[0].once = true;
    assert_eq!(stuck.validate(), Err(PlanError::ZeroInterval { timer: 0 }));
    // A frame timer (LLP 1073) carries no interval and repeats.
    stuck.timers[0].once = false;
    stuck.timers[0].frame = true;
    assert!(stuck.validate().is_ok());
    stuck.timers[0].interval_ms = 16;
    assert_eq!(stuck.validate(), Err(PlanError::FrameTimer { timer: 0 }));
    stuck.timers[0].interval_ms = 0;
    stuck.timers[0].once = true;
    assert_eq!(stuck.validate(), Err(PlanError::FrameTimer { timer: 0 }));
}

#[test]
fn a_huge_announced_count_reserves_little_before_it_is_refused() {
    // A header announcing 16M strings over a few bytes: refused by count
    // (count > remaining), and never reserved 16M entries first.
    let plan = sample();
    let mut bytes = plan.encode();
    // The strings count sits right after the 60-byte header.
    bytes[60..64].copy_from_slice(&(1u32 << 24).to_le_bytes());
    assert!(matches!(Plan::decode(&bytes), Err(PlanError::BadCount(_))));
}

#[test]
fn a_count_is_bounded_by_max_count_and_the_bytes_left() {
    use exact_plan::bytes::MAX_COUNT;
    // A pool over 16 MiB, as a large app's code pool is, reads; a count over
    // `MAX_COUNT` is refused even when the bytes are there.
    let at = |n: usize| {
        let mut bytes = (n as u32).to_le_bytes().to_vec();
        bytes.resize(4 + MAX_COUNT + 1, 0);
        Reader::new(&bytes).count()
    };
    assert_eq!(at((1 << 24) + 1908), Ok((1 << 24) + 1908));
    assert_eq!(at(MAX_COUNT), Ok(MAX_COUNT));
    assert_eq!(
        at(MAX_COUNT + 1),
        Err(PlanError::BadCount(MAX_COUNT as u32 + 1))
    );
}

// @ref LLP 1038 D2/D3/D5 — new rows, header link, cache key, and typed roster.
#[test]
fn a_placeholder_is_another_row_of_the_same_type_without_its_own() {
    // @ref LLP 1048.003 D6
    let mut b = PlanBuilder::from_plan(sample());
    let nearby = exact_plan::ResourcesId(0);
    let ty = b.plan().resources[0].ty;
    let other = b.resource("nearby#else", "no_stations", &[], ty, None);
    b.set_resource_placeholder(nearby, other);
    let plan = b.finish().unwrap();
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    assert_eq!(plan.resources[0].placeholder, Some(other));
    let refused = |bad: &Plan| {
        matches!(
            bad.validate(),
            Err(PlanError::BadReference {
                table: "resources",
                field: "placeholder",
                ..
            })
        )
    };
    let mut own = plan.clone();
    own.resources[0].placeholder = Some(nearby);
    assert!(refused(&own));
    let mut chained = plan.clone();
    chained.resources[1].placeholder = Some(nearby);
    assert!(refused(&chained));
    let mut typed = plan.clone();
    typed.resources[1].ty = plan.slots[0].ty;
    assert!(refused(&typed));
}

#[test]
fn router_format_round_trips_and_checks_semantic_links() {
    let mut b = PlanBuilder::from_plan(sample());
    let string = b.primitive(TypeKind::String);
    let ty = b.record("Router", &[("tab", string)]);
    let init = b.constant(&Value::Unit);
    let nav = b.slot("nav", ty, init);
    b.set_router(nav);
    let root = b.route("home", "/", None, true, false);
    b.route("thread", "/t/:thread", Some(root), false, false);
    b.route("notfound", "", None, false, true);
    let plan = b.finish().unwrap();
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    assert_eq!(plan.router, Some(nav));
    assert_eq!(
        Value::from_bytes(plan.bytes(plan.resources[0].initial_args)).unwrap(),
        Value::list(vec![Value::str("mv")])
    );
    for (parent, field) in [
        (Some(exact_plan::RoutesId(1)), "parent"),
        (Some(exact_plan::RoutesId(2)), "parent"),
    ] {
        let mut bad = plan.clone();
        bad.routes[1].parent = parent;
        assert!(
            matches!(Plan::decode(&bad.encode()), Err(PlanError::BadReference {table:"routes", row:1, field:f}) if f == field)
        );
    }
    let mut bad = plan.clone();
    bad.routes[1].notfound = true;
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "routes",
            field: "notfound",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.router = Some(exact_plan::SlotsId(999));
    assert!(matches!(
        Plan::decode(&bad.encode()),
        Err(PlanError::BadReference {
            table: "header",
            field: "router",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.router = Some(exact_plan::SlotsId(0));
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "header",
            field: "router",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.resources[0].initial_args.len = 0;
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "resources",
            field: "initial_args",
            ..
        })
    ));
    for (name, params, result) in [
        ("open", vec!["Router", "string"], "Router"),
        ("push", vec!["Router", "string"], "Router"),
        ("replace", vec!["Router", "string"], "Router"),
        ("back", vec!["Router"], "Router"),
        ("select", vec!["Router", "string"], "Router"),
        ("go", vec!["Router", "string"], "Router"),
        ("stack", vec!["Router"], "list<Entry>"),
        ("top", vec!["Router"], "Entry"),
        ("depth", vec!["Router"], "number"),
        ("params", vec!["Router", "string"], "list<string>"),
        ("searchParam", vec!["Entry", "string"], "string"),
        ("sharedFiles", vec!["Entry", "string"], "SharedFiles"),
        ("shareId", vec!["Entry"], "string"),
        ("fragment", vec!["Entry"], "string"),
        ("encodeURIComponent", vec!["string"], "string"),
        ("includes", vec!["any", "any"], "bool"),
        ("slice", vec!["any", "number", "number"], "any"),
        ("concat", vec!["any", "any"], "any"),
        ("indexOf", vec!["any", "any"], "number"),
        ("split", vec!["string", "string"], "list<string>"),
        ("startsWith", vec!["string", "string"], "bool"),
        ("endsWith", vec!["string", "string"], "bool"),
    ] {
        let f = Stdlib::from_name(name).unwrap();
        assert_eq!(f.params(), params);
        assert_eq!(f.returns(), result);
        assert_eq!(Stdlib::from_wire(f as u8), Some(f));
    }
    assert_eq!(Stdlib::PerformanceNow as u8, 0);
    assert_eq!(Stdlib::Min as u8, 7);
}

#[test]
fn sites_nest_at_most_max_site_depth_and_types_never_contain_themselves() {
    use exact_plan::MAX_SITE_DEPTH;
    let deep = |levels: usize| {
        let mut b = PlanBuilder::new(0, 1);
        let mut parent = None;
        for _ in 0..levels {
            parent = Some(b.node(0, parent, None, 0, &[], &[], None));
        }
        b.finish()
    };
    assert!(deep(MAX_SITE_DEPTH).is_ok());
    assert!(matches!(
        deep(MAX_SITE_DEPTH + 1),
        Err(PlanError::SiteTooDeep { table: "nodes", .. })
    ));
    let mut cycle = deep(2).unwrap();
    cycle.nodes.to_mut()[0].parent = Some(exact_plan::NodesId(1));
    assert!(matches!(
        cycle.validate(),
        Err(PlanError::SiteTooDeep { .. })
    ));

    let mut b = PlanBuilder::new(0, 1);
    let number = b.primitive(TypeKind::Number);
    let list = b.list(number);
    let row = b.record("Row", &[("n", number), ("items", list)]);
    let mut plan = b.finish().unwrap();
    plan.types[list.0 as usize].elem = Some(row);
    assert!(matches!(plan.validate(), Err(PlanError::TypeCycle { .. })));
}

/// A site with a parent sits in its parent's arm, so the arms around a site
/// (`frame_cut`'s walk outward) end: a region inside its own arm is refused
/// at load, not looped on by the first reader of its frames.
#[test]
fn a_site_is_in_its_parents_arm() {
    let arm = exact_plan::ArmsId(0);
    assert_eq!(sample().frame_cut(Some(arm), None), Some(1));
    let mut own = sample();
    own.regions[0].arm = Some(arm);
    assert_eq!(
        Plan::decode(&own.encode()).err(),
        Some(PlanError::BadReference {
            table: "regions",
            row: 0,
            field: "arm"
        })
    );
    let mut stray = sample();
    stray.nodes.to_mut()[1].arm = Some(arm);
    assert_eq!(
        stray.validate().err(),
        Some(PlanError::BadReference {
            table: "nodes",
            row: 1,
            field: "arm"
        })
    );
}

/// LLP 1017.003 D5: a `Map`/`Filter` callback body is a region no jump
/// leaves or enters, though a branch around it may land on its end.
#[test]
fn a_callback_body_is_entered_and_left_only_at_its_ends() {
    let plan = sample();
    let with_body = |body: &[u8]| decode_with_body(&plan, body, |p, c| p.slots[0].init = c);
    let u32le = |v: u32| v.to_le_bytes();
    let bad = |pc: usize, target: u32| {
        Err(PlanError::BadCode {
            table: "slots",
            row: 0,
            field: "init",
            error: CodeError::BadJump { pc, target },
        })
    };
    // Unit@0; Map@1 end 12 [Unit@6; Jump@7 12 (its end, from inside)]; Return@12.
    let mut fine = vec![Opcode::Unit as u8, Opcode::Map as u8];
    fine.extend(u32le(12));
    fine.push(Opcode::Unit as u8);
    fine.push(Opcode::Jump as u8);
    fine.extend(u32le(12));
    fine.push(Opcode::Return as u8);
    assert_eq!(with_body(&fine), Ok(()));
    // The same jump past the end leaves the body.
    let mut leaves = fine.clone();
    leaves[8..12].copy_from_slice(&u32le(13));
    leaves.push(Opcode::Return as u8);
    assert_eq!(with_body(&leaves), bad(7, 13));
    // Jump@0 11 into Filter@6's body [Unit@11], which ends at 12.
    let mut enters = vec![Opcode::Jump as u8];
    enters.extend(u32le(11));
    enters.push(Opcode::Unit as u8);
    enters.push(Opcode::Filter as u8);
    enters.extend(u32le(12));
    enters.push(Opcode::Unit as u8);
    enters.push(Opcode::Return as u8);
    assert_eq!(with_body(&enters), bad(0, 11));
    // A branch around the whole body lands on its end: fine.
    let mut around = vec![Opcode::Jump as u8];
    around.extend(u32le(12));
    around.push(Opcode::Unit as u8);
    around.push(Opcode::Filter as u8);
    around.extend(u32le(12));
    around.push(Opcode::Unit as u8);
    around.push(Opcode::Return as u8);
    assert_eq!(with_body(&around), Ok(()));
    // Bodies nest: an inner one may not end past its outer one.
    // Map@1 ends at 13, Map@7 inside it at 14.
    let mut crossed = vec![Opcode::Unit as u8, Opcode::Map as u8];
    crossed.extend(u32le(13));
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Map as u8);
    crossed.extend(u32le(14));
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Return as u8);
    assert_eq!(with_body(&crossed), bad(7, 14));
}

#[test]
fn a_plan_without_compiled_values_keeps_every_other_data_range() {
    let mut b = PlanBuilder::from_plan(sample());
    let ty = b.plan().resources[0].ty;
    let other = b.resource("nearby#else", "no_stations", &[], ty, None);
    b.set_resource_placeholder(exact_plan::ResourcesId(0), other);
    let empty = Value::list(Vec::new());
    b.set_resource_placeholder_value(other, &empty);
    let plan = b.finish().unwrap();
    let bare = plan.without_compiled_values();
    // Decoding is the validation pass, so the rewritten plan is a valid one.
    assert_eq!(Plan::decode(&bare.encode()).unwrap(), bare);
    for row in &bare.resources {
        assert_eq!((row.initial.len, row.initial_args.len), (0, 0));
    }
    assert!(bare.data.len() < plan.data.len());
    let kept = &bare.resources[other.0 as usize];
    assert_eq!(
        Value::from_bytes(bare.bytes(kept.placeholder_value)).unwrap(),
        empty
    );
    // Nothing else changes.
    let mut same = bare.clone();
    same.resources = plan.resources.clone();
    same.data = plan.data.clone();
    assert_eq!(same, plan);
}

#[test]
fn for_data_bind_keeps_source_signatures_without_ui_tables_or_strings() {
    let mut b = PlanBuilder::new(0x1111, 0x2222);
    let num = b.primitive(TypeKind::Number);
    let str_ty = b.primitive(TypeKind::String);
    // UI-only enum and record that no data source references.
    let ui_enum_pad = "u".repeat(256 * 1024);
    let ui_enum = b.string_enum(&["Ready".into(), ui_enum_pad.clone()]);
    let _ui_record = b.record("UiOnly", &[("state", ui_enum)]);
    // Data-source record and list types, including a nested record.
    let item = b.record("Item", &[("id", num), ("title", str_ty)]);
    let items = b.list(item);
    let _src = b.source("items", &[str_ty], items);
    let mut plan = b.finish().unwrap();
    plan.app_id = "example.bind".into();
    let pad = "x".repeat(256 * 1024);
    plan.strings.push(pad.clone());

    let bound = plan.for_data_bind();
    let encoded = bound.encode();
    let decoded = Plan::decode(&encoded).unwrap();
    assert_eq!(decoded, bound);
    assert_eq!(decoded.app_id, "example.bind");
    assert_eq!(decoded.sources.len(), 1);
    assert_eq!(decoded.str(decoded.sources[0].name), "items");
    assert_eq!(decoded.sources[0].params.len, 1);
    let param_ty =
        decoded.type_(decoded.source_params[decoded.sources[0].params.start as usize].ty);
    assert_eq!(param_ty.kind, TypeKind::String);
    let list_ty = decoded.type_(decoded.sources[0].ty);
    assert_eq!(list_ty.kind, TypeKind::List);
    let item_ty = decoded.type_(list_ty.elem.unwrap());
    assert_eq!(decoded.str(item_ty.name), "Item");
    let field_names: Vec<_> = item_ty
        .fields
        .iter()
        .map(|f| decoded.str(decoded.field(f).name))
        .collect();
    assert_eq!(field_names, vec!["id", "title"]);
    assert!(decoded.nodes.is_empty());
    assert!(decoded.resources.is_empty());
    assert!(decoded.data.is_empty());
    assert!(decoded.wire_code_pool().is_empty());
    assert!(!decoded
        .strings
        .iter()
        .any(|s| s == pad || s == ui_enum_pad || s == "UiOnly"));
    assert!(
        encoded.len() < 4096,
        "unexpected bind size: {}",
        encoded.len()
    );
}

/// Version 6 adds the header's `surface` (LLP 1101.003 D9), which every host
/// checks before it boots a plan; declared sources add the `fetches` and
/// `fetch_parts` tables (LLP 1162.001); the format slot, each strings table's
/// format data and the format locale a localized roster entry takes last come
/// with formatting by locale (LLP 1054.000.003 D6). `formatDate` also admits
/// day keys alongside epoch milliseconds. Every plan-reading host
/// needs a new binary, including Apple, web, Linux, Windows, Android and
/// terminal (LLP 1030 D3a). Executable instance expressions add `owner` and
/// `unsettled` to derives; those hosts must also rebuild for the new rows.
/// `formatDay` takes `"section"` (LLP 1168.000 D5), which a runner before it
/// does not print: every host rebuilds for it. `formatTime` takes
/// `"2-digit"`, `formatDate` `"month-day"` and `formatNumber` a `decimal`
/// digit count (expo/exact#491), and a table's format data gains their
/// fields: every host rebuilds for them. A child's requests add `owner` and
/// `late` to resources (LLP 1035.005.004 D1, D2), and its mutations add
/// `owner` and `then_args` to mutations (D6): every host rebuilds for them.
/// Child tasks add `owner` and captured `args` to timers (D6); every
/// plan-reading host needs a new binary for those rows.
/// Component member names share their qualifier in the string pool. Elements and
/// keyed loops carry local source steps. Every plan-reading host must rebuild
/// for these records (LLP 1029.000.002 D1).
/// A surface argument carries its declared type (`surface_args.ty`, LLP
/// 1056 D1), by which a TypeScript `draw` receives records by field name:
/// every plan-reading host rebuilds for it.
/// `EventKind::Swipe`, the platform's discrete swipe (LLP 1057.001 §8.2):
/// every plan-reading host rebuilds for it.
/// The `formatShortcut` roster entry also gates `Mod` on every reader (LLP 1021 §5.3).
/// `surface_args.color` names a Forma colour token on a GPU canvas (LLP 1009 D2a):
/// every plan-reading host rebuilds for it.
/// `EventKind::Pinch` and `EventKind::Pinchrelease` report a simultaneous touch
/// pinch alongside scrolling (LLP 1057.001 §4.1): every plan-reading host rebuilds for them.
/// `EventKind::Dragstart` and `EventKind::Dragend` are a drag's start and end at its
/// source (LLP 1094.000 D16): every plan-reading host rebuilds for them.
/// `Stdlib::ShareId` reads an acknowledged inbox share's identifier (LLP 1133.024 D3):
/// every plan-reading host rebuilds for it.
/// The `escapeHtml` and `cssValue` roster entries write data into a drag's
/// `html=` (LLP 1094.000 D19): every plan-reading host rebuilds for them.
/// `formatTime` takes `"iso"` (expo/exact#2289), printing locale-free 24-hour
/// ASCII `HH:MM:SS`: every plan-reading host rebuilds for it.
/// Route external-entry policy (`ExternalPolicy`, `routes.external`,
/// `routes.external_fallback`, header `routes_external` and
/// `routes_external_fallback`; LLP 1038 D2/D8, expo/exact#2250): every
/// plan-reading host rebuilds for it.
/// Width media rules (`media` table; LLP 1048.003 D3, expo/exact#2256):
/// every plan-reading host rebuilds for it.
/// The `-apple-system` stack member kind (`StackMemberKind`, last;
/// expo/exact#2626): every plan-reading host rebuilds for it.
/// `EventKind::Keyboardgeometrychange`, a change in the keyboard's resting overlap
/// (LLP 1039 D11, expo/exact#3279): every plan-reading host rebuilds for it.
/// Manifest document language (header `lang`; LLP 1069.000 D2, LLP 1115.000
/// D4.6, expo/exact#2794): every plan-reading host rebuilds for it.
/// The digest covers all of `tables/format.json`, including comments.
#[test]
fn the_format_digest_is_pinned() {
    assert_eq!(
        FORMAT_DIGEST, 0x0710_03d4_d5f6_a742,
        "the plan format digest moved: if intended, name the break and the hosts that move"
    );
}

#[test]
fn header_lang_round_trips_and_refuses_invalid_tags() {
    let mut b = PlanBuilder::new(0, 0);
    b.set_lang("pt-BR");
    let plan = b.finish().unwrap();
    let decoded = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(decoded.manifest_lang(), "pt-BR");

    let empty = PlanBuilder::new(0, 0).finish().unwrap();
    let decoded_empty = Plan::decode(&empty.encode()).unwrap();
    assert_eq!(decoded_empty.manifest_lang(), "en");

    let mut mutated = decoded;
    mutated.set_lang("");
    assert_eq!(
        Plan::decode(&mutated.encode()).unwrap().manifest_lang(),
        "en"
    );

    let mut bad = PlanBuilder::new(0, 0);
    bad.set_lang("en_US");
    assert!(matches!(
        bad.finish(),
        Err(PlanError::BadReference {
            table: "header",
            field: "lang",
            ..
        })
    ));
}

/// Only `-apple-system` is drawn as another kind. It follows the kinds an
/// encoded plan already numbers.
#[test]
fn a_native_host_draws_apple_system_as_system_ui() {
    let apple = StackMemberKind::AppleSystem;
    assert_eq!(apple.native(), StackMemberKind::SystemUi);
    for kind in StackMemberKind::ALL {
        assert_eq!(kind.native() == kind, kind != apple, "{kind:?}");
    }
    assert_eq!(
        StackMemberKind::from_wire(8),
        Some(StackMemberKind::UiRounded)
    );
    assert_eq!(StackMemberKind::from_wire(9), Some(apple));
    assert_eq!(apple.name(), "-apple-system");
    assert_eq!(StackMemberKind::generic("-Apple-System"), Some(apple));
    assert_eq!(StackMemberKind::generic("family"), None);
    assert_eq!(exact_plan::css_family_name("Fira \t Sans"), "Fira Sans");
}

#[test]
fn invalid_timer_wait_rows_are_refused_by_the_decoder() {
    for (wait, maximum, frame, tolerance) in [
        (5, 0, false, 0),
        (255, 0, false, 0),
        (0, 1, false, 0),
        (1, 1, false, 0),
        (2, 1, false, 0),
        (1, 0, true, 0),
        (2, 0, true, 0),
        (3, 0, true, 0),
        (4, 0, true, 0),
        (0, 0, true, 1),
        (1, 0, false, 1),
        (2, 0, false, 1),
        (3, 0, false, 1),
        (4, 0, false, 1),
    ] {
        let mut plan = sample();
        let row = &mut plan.timers[0];
        row.wait = wait;
        row.max_ms = maximum;
        row.frame = frame;
        row.tolerance_ms = tolerance;
        if frame {
            row.interval_ms = 0;
            row.once = false;
        }
        assert!(
            matches!(
                Plan::decode(&plan.encode()),
                Err(PlanError::TimerWait { timer: 0 })
            ),
            "wait={wait} max={maximum} frame={frame} tolerance={tolerance}"
        );
    }
}

#[test]
fn resumed_type_interning_keeps_the_first_equal_row_and_retyped_enums() {
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    let empty_record = b.record("enum", &[]);
    assert_eq!(b.string_enum(&[]), empty_record);
    assert_eq!(
        b.plan().types[empty_record.0 as usize].kind,
        TypeKind::String
    );
    let next_record = b.record("enum", &[]);
    assert_ne!(next_record, empty_record);
    let mut plan = b.finish().unwrap();
    plan.types.push(plan.types[string.0 as usize].clone());
    let mut resumed = PlanBuilder::from_plan(plan);
    assert_eq!(resumed.primitive(TypeKind::String), string);
    assert_eq!(resumed.record("enum", &[]), next_record);
    assert_eq!(resumed.string_enum(&[]), next_record);
    assert_ne!(resumed.record("enum", &[]), next_record);
}

/// LLP 1101.003 D9: the header names the plan's surface, and each decoder
/// refuses the other's by name before reading a table. A plan no compiler
/// wrote (an empty surface) is a GUI plan.
#[test]
fn each_decoder_takes_only_its_own_surface() {
    let mut terminal = sample();
    terminal.surface = "terminal".into();
    let bytes = terminal.encode();
    let refused = PlanError::WrongSurface {
        plan: "terminal".into(),
        host: "gui",
    };
    assert_eq!(Plan::decode(&bytes).unwrap_err(), refused);
    assert_eq!(
        Plan::decode_static(bytes.clone().leak()).unwrap_err(),
        refused
    );
    assert_eq!(Plan::decode_terminal(&bytes).unwrap(), terminal);
    assert_eq!(terminal.redecode().unwrap(), terminal);
    for surface in ["gui", ""] {
        let mut gui = sample();
        gui.surface = surface.into();
        let bytes = gui.encode();
        assert_eq!(Plan::decode(&bytes).unwrap(), gui);
        assert_eq!(gui.redecode().unwrap(), gui);
        assert_eq!(
            Plan::decode_terminal(&bytes).unwrap_err(),
            PlanError::WrongSurface {
                plan: "gui".into(),
                host: "terminal",
            }
        );
    }
}
