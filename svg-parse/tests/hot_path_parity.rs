//! Parity and edge-case tests for SVG path parsing and transform parsing/CSS
//! serialization hot paths.

use exact_svg_parse::{
    parse_d, parse_d_authored, parse_d_commands, parse_d_whole, parse_view_box, Seg, TransformFn,
    TransformList,
};

#[test]
fn path_storage_is_bounded_before_any_commands_are_read() {
    let padding = " ".repeat(65_536);
    assert_eq!(parse_d(&padding).0.capacity(), 0);
    let path = format!("M0 0{padding}Z");
    let (segments, ends) = parse_d_commands(&path);
    assert_eq!(segments.0, [Seg::Move(0.0, 0.0), Seg::Close]);
    assert!(segments.0.capacity() <= 64);
    assert!(ends.capacity() <= 64);
    assert!(parse_d_authored(&path).unwrap().capacity() <= 64);
}

#[test]
fn svg_path_variants_agree_across_commands_arcs_and_truncation() {
    let complex = "M 10 20 L 30 40 50 60 H 80 V 90 \
                   C 90 95, 100 105, 110 110 S 130 120 140 130 \
                   Q 150 110 160 130 T 180 130 \
                   A 25 15 30 1 0 220 150 a 20 20 -45 0 1 -40 40 Z";
    let p_plain = parse_d(complex);
    let p_whole = parse_d_whole(complex).expect("valid whole path");
    let (p_cmds, ends) = parse_d_commands(complex);
    let authored = parse_d_authored(complex).expect("valid authored commands");

    assert_eq!(p_plain, p_whole);
    assert_eq!(p_plain, p_cmds);
    assert_eq!(ends.len(), authored.len());
    assert_eq!(*ends.last().unwrap(), p_plain.0.len());
    assert!(p_plain.0.iter().any(|s| matches!(s, Seg::Cubic(..))));

    // Truncated command drops only the incomplete command cleanly across all entry points.
    let partial = "M0 0 L10 0 L20";
    let p_partial = parse_d(partial);
    let (p_partial_cmds, partial_ends) = parse_d_commands(partial);
    assert_eq!(p_partial, p_partial_cmds);
    assert_eq!(p_partial.0, vec![Seg::Move(0.0, 0.0), Seg::Line(10.0, 0.0)]);
    assert_eq!(partial_ends, vec![1, 2]);
    assert!(parse_d_whole(partial).is_none());
    assert!(parse_d_authored(partial).is_none());
}

#[test]
fn one_comma_separates_arguments_and_none_precedes_them() {
    // SVG 2 §9.3.9 allows at most one comma between arguments.
    for (d, kept) in [
        ("M0 0 L10 10,,20 20", "M0 0 L10 10"),
        ("M0 0 L10 10 , , 20 20", "M0 0 L10 10"),
        ("M0 0 L10 10 L,20 20", "M0 0 L10 10"),
        ("M0 0 L10 10 h , 5", "M0 0 L10 10"),
        ("M,0 0", ""),
        (" ,M0 0", ""),
        ("M0 0 L10 10 Z,L5 5", "M0 0 L10 10 Z"),
    ] {
        assert_eq!(parse_d(d), parse_d(kept), "{d}");
        assert_eq!(parse_d_commands(d), parse_d_commands(kept), "{d}");
        assert!(parse_d_whole(d).is_none(), "{d}");
        assert!(parse_d_authored(d).is_none(), "{d}");
    }
    let spaced = parse_d_whole("M 0 0 L 10 10 20 20 Z L 5 5").unwrap();
    for d in ["M0,0L10,10,20,20ZL5,5", " M0 0,L10 10 , 20 20,Z L5 5"] {
        assert_eq!(parse_d_whole(d).as_ref(), Some(&spaced), "{d}");
    }
    assert_eq!(
        parse_d_whole("M0 0A5,5,0,0,1,10,0").unwrap(),
        parse_d("M0 0A5 5 0 0110 0")
    );
}

#[test]
fn transform_list_parse_css_and_case_folding_parity() {
    let raw = "MATRIX(1, 0, 0, 1, 12, 24) Translate(10px, 5px) TranslateX(3px) TranslateY(4px) \
               SCALE(2) Scale(3, 4) ScaleX(1.5) ScaleY(0.5) \
               ROTATE(45deg) Rotate(90 10 20) SKEWX(15deg) SkewY(0.5rad) Skew(10grad, 0.25turn)";
    let parsed = TransformList::parse(raw).expect("valid transform list");
    assert_eq!(parsed.0.len(), 13);
    assert_eq!(
        parsed.0[0],
        TransformFn::Matrix([1.0, 0.0, 0.0, 1.0, 12.0, 24.0])
    );
    assert_eq!(parsed.0[9], TransformFn::Rotate(90.0, 10.0, 20.0));

    let css = parsed.css();
    let reparsed = TransformList::parse(&css).expect("roundtrip css");
    let m1 = parsed.matrix();
    let m2 = reparsed.matrix();
    for (a, b) in m1.iter().zip(m2.iter()) {
        assert!((a - b).abs() < 1e-3, "matrix mismatch: {m1:?} vs {m2:?}");
    }

    assert_eq!(
        TransformList::parse(&raw.to_ascii_uppercase()),
        Some(parsed)
    );
    assert_eq!(
        TransformList::parse("rotate(1e2gRaD)").unwrap().0,
        [TransformFn::Rotate(90.0, 0.0, 0.0)]
    );
    for bad in ["scale(1,)", "scale(1,,1)", "scale(,1)", "scale(1, ,2)"] {
        assert!(TransformList::parse(bad).is_none(), "{bad}");
    }
    assert_eq!(
        TransformList::parse("scale(1, 2)").unwrap().0,
        [TransformFn::Scale(1., 2.)]
    );
    // CSS interpolates `skewY()` with `skewY()` only, so zero keeps its name.
    for kept in [
        "skewX(0deg)",
        "skewY(0deg)",
        "skew(0deg, 0deg)",
        "scale(0.8, 1.06)",
    ] {
        assert_eq!(TransformList::parse(kept).unwrap().css(), kept);
    }
    assert!(TransformList::parse("translate(2πx)").is_none());
    assert_eq!(TransformList::parse("NONE").unwrap().css(), "none");
    assert!(TransformList::parse("matrix(1, 2, 3, 4, 5, 6, 7)").is_none());
    assert!(TransformList::parse("unknownTransformFn(1)").is_none());
    assert!(TransformList::parse("translate(10px, 20px, 30px)").is_none());
}

/// Icon tools write the shortest list, where a sign or a decimal point starts
/// the next number.
#[test]
fn a_sign_or_a_point_separates_two_numbers() {
    for (joined, spaced) in [
        ("translate(10-5)", "translate(10 -5)"),
        ("translate(10+5)", "translate(10 5)"),
        ("rotate(45-10-10)", "rotate(45 -10 -10)"),
        ("scale(.5.5)", "scale(.5 .5)"),
        ("matrix(1 0 0 1-3-4.5)", "matrix(1 0 0 1 -3 -4.5)"),
        ("translate(1e1-2e-1)", "translate(10 -.2)"),
    ] {
        let list = TransformList::parse(joined).unwrap_or_else(|| panic!("{joined}"));
        assert_eq!(Some(list), TransformList::parse(spaced), "{joined}");
    }
    for bad in [
        "translate(10px-5px)",
        "translate(10-5px)",
        "translate(.5.5px)",
        "skew(10-5deg)",
        "translate(10--5)",
        "translate(10-)",
        "translate(1-2-3)",
        "rotate(45-10)",
    ] {
        assert_eq!(TransformList::parse(bad), None, "{bad}");
    }
    assert_eq!(parse_view_box("-5-5 24 24"), parse_view_box("-5 -5 24 24"));
    assert!(parse_view_box("-5-5 24 24").is_some());
    assert_eq!(parse_view_box("-5-5-5 24 24"), None);
}

#[test]
fn transform_tokens_keep_whitespace_and_matrix_bits() {
    assert_eq!(
        TransformList::parse("translate\u{a0}(\u{a0}5)"),
        TransformList::parse("translate(5)")
    );
    assert_eq!(
        TransformList::parse(" , , "),
        Some(TransformList::default())
    );
    assert_eq!(
        TransformFn::Rotate(0., 0., 0.).matrix().map(f32::to_bits),
        exact_svg_parse::IDENTITY.map(f32::to_bits)
    );
}

#[test]
fn a_cubic_extremum_contributes_both_coordinates() {
    // The y derivative alone falls below the solver's tolerance.
    let path = parse_d("M0 0C1 1e-14 1 1e-14 0 0");
    assert_eq!(path.bounds(), Some((0., 0., 0.75, 0.75 * 1e-14)));
}
