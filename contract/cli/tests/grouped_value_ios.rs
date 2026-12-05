//! A grouped row's value on iOS (`grouped/value.rs`): beside its title
//! through the largest standard text size, under it at every accessibility
//! size, as UIKit's value cell stacks its two texts there
//! (`prefersSideBySideTextAndSecondaryText` off), however short the pair.
//! Grouped box and value layout share the iOS column in this process.
use exact_kernel::style::metrics::{set_column, Column};
use exact_kernel::text::{
    MonospaceMeasurer, SymbolRequest, TextMeasureRequest, TextMeasurer, TextMetrics,
};
use exact_kernel::{Hyphens, Kernel, Offer, StyleId, StyleMask};
use exact_runner::{DataError, DataSource, Runner, Value};

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

const SOURCE: &str = r#"component App
  view
    column testId="root" width=402 height=874
      list appearance="auto" flex=1
        section
          row
            column
              text "Transport" testId="title"
            text "$12.50" testId="value"
"#;

#[test]
fn a_short_value_goes_under_its_title_at_the_accessibility_sizes() {
    set_column(Column::Ios);
    let plan = contract::bake(contract::compile(SOURCE).unwrap(), NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let at = |r: &mut Runner<NoData>, body: f64| {
        r.set_root_font_size(body).unwrap();
        let k = r.kernel_mut();
        let root = k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id;
        k.compute_layout(root, Offer::definite(402.0, 874.0))
            .unwrap();
        let frame = |t: &str| {
            k.node(k.node_by_key(k.find_by_test_id(t)[0]).unwrap().id)
                .unwrap()
                .frame
        };
        (frame("title"), frame("value"))
    };
    // The largest standard size (xxxLarge, a 23-point body): side by side.
    let (title, value) = at(&mut r, 23.0);
    assert!(
        value.y < title.y + title.height,
        "beside it: {title:?} {value:?}"
    );
    assert!(
        value.x > title.x + title.width,
        "at the far edge: {title:?} {value:?}"
    );
    // Each accessibility size (AX1 to AX5): under it, at its leading edge.
    for body in [28.0, 33.0, 40.0, 47.0, 53.0] {
        let (title, value) = at(&mut r, body);
        assert!(
            value.y >= title.y + title.height,
            "{body}: under it: {title:?} {value:?}"
        );
        assert_eq!(value.x, title.x, "{body}: at its leading edge");
    }
}

#[derive(Default)]
struct Symbols(MonospaceMeasurer);

impl TextMeasurer for Symbols {
    fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
        self.0.measure(request)
    }

    fn symbol_size(&mut self, request: &SymbolRequest<'_>) -> Option<(f32, f32)> {
        Some((request.font_size, request.font_size))
    }
}

fn box_app(row: &str) -> Runner<NoData> {
    box_app_with("", row)
}

fn box_app_with(extra: &str, row: &str) -> Runner<NoData> {
    set_column(Column::Ios);
    let row = row
        .lines()
        .map(|l| format!("          {l}\n"))
        .collect::<String>();
    let source = format!("style Tile\n  height=300\nstyle Rounded\n  border-top-left-radius=16\nstyle Plain\n  color=\"red\"\ncomponent App\n  state show = false\n  state h = none\n  state icon: enum<\"star\", \"heart\"> = \"star\"\n  action flip\n    show = !show\n    h = show ? none : some(300)\n  action go\n  view\n    column testId=\"root\" width=402 height=874\n      button press=flip testId=\"flip\"\n        text \"Flip\"\n      list appearance=\"auto\" testId=\"list\" flex=1\n        section\n{row}{extra}");
    let plan = contract::bake(contract::compile(&source).unwrap(), NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::new(Box::new(Symbols::default())),
        Default::default(),
        "/",
    )
    .unwrap();
    let root = node(&r, "root");
    r.kernel_mut()
        .compute_layout(root, Offer::definite(402.0, 874.0))
        .unwrap();
    r
}
fn node(r: &Runner<NoData>, name: &str) -> u32 {
    let k = r.kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}

#[test]
fn a_plain_justified_row_matches_a_full_width_inner_row() {
    let ids = ["row", "logo", "title", "detail"];
    for alignment in ["center", "space-between", "flex-end", "space-around"] {
        for (count, source, color, image_attrs) in [
            (2, "`symbol:star`", "", "alt=\"Logo\""),
            (2, "\"symbol:star\"", "color=\"red\"", "aria-label=\"Logo\""),
            (
                2,
                "\"symbol:star\"",
                "",
                "-exact-symbol-rendering=\"multicolor\"",
            ),
            (
                2,
                "\"symbol:star\"",
                "",
                "-exact-symbol-rendering=\"palette\" -exact-symbol-palette=\"#1e88e5 #43a047\"",
            ),
            (2, "\"symbol:star\"", "", "aria-hidden=true"),
            (2, "`${\"symbol:star\"}`", "", ""),
            (2, "`symbol:sf/person.${2}.fill`", "", ""),
            (1, "\"symbol:star\"", "", ""),
            (3, "\"symbol:star\"", "", ""),
        ] {
            let row = |wrap| {
                let mut row = format!("row testId=\"row\" {color}");
                if wrap {
                    row.push_str("\n  row width=\"100%\"");
                }
                row.push_str(&format!(" justify-content=\"{alignment}\""));
                let symbol = format!(
                    "image {source} font=\"-exact-large-title\" testId=\"logo\" {image_attrs}"
                );
                let parts = [
                    symbol.as_str(),
                    r#"text "Title" testId="title""#,
                    r#"text "Detail" testId="detail""#,
                ];
                for part in &parts[..count] {
                    row.push_str(if wrap { "\n    " } else { "\n  " });
                    row.push_str(part);
                }
                box_app(&row)
            };
            let mut direct = row(false);
            let mut wrapped = row(true);
            for body in [17.0, 53.0] {
                let frames = |r: &mut Runner<NoData>| {
                    r.set_root_font_size(body).unwrap();
                    let root = node(r, "root");
                    r.kernel_mut()
                        .compute_layout(root, Offer::definite(402.0, 874.0))
                        .unwrap();
                    let k = r.kernel();
                    ids[..=count]
                        .iter()
                        .map(|id| k.node(node(r, id)).unwrap().frame)
                        .collect::<Vec<_>>()
                };
                let reference = frames(&mut wrapped);
                assert!(
                    reference[1].width > body as f32,
                    "large title: {reference:?}"
                );
                assert_eq!(
                    frames(&mut direct),
                    reference,
                    "{alignment}, {count} parts, {source}, {color}, {image_attrs}, {body} pt body"
                );
            }
        }
    }
    // Constant image sources and alignment/direction props folded through Contract's evaluator.
    let helpers = r#"enum BrandIcon
  "star"
  "heart"
fn badge(): enum<"symbol:star", "symbol:heart"> = "symbol:star"
fn numbered(n: number): string = `symbol:sf/person.${n}.fill`
component SimpleBrand
  props
    name: enum<"star", "heart">
  view
    row testId="row" justify-content="center"
      image `symbol:${name}` font="-exact-large-title" testId="logo"
      text "Title" testId="title"
component WrappedSimpleBrand
  props
    name: enum<"star", "heart">
  view
    row testId="row"
      row width="100%" justify-content="center"
        image `symbol:${name}` font="-exact-large-title" testId="logo"
        text "Title" testId="title"
component NamedBrand
  props
    name: BrandIcon
  view
    row testId="row" justify-content="center"
      image `symbol:${name}` font="-exact-large-title" testId="logo"
      text "Title" testId="title"
component WrappedNamedBrand
  props
    name: BrandIcon
  view
    row testId="row"
      row width="100%" justify-content="center"
        image `symbol:${name}` font="-exact-large-title" testId="logo"
        text "Title" testId="title"
component Brand
  props
    name: enum<"star", "heart">
    align: enum<"center", "space-between", "flex-end", "space-around">
    dir: enum<"row", "row-reverse">
  view
    row testId="row" justify-content=align flex-direction=dir
      image `symbol:${name}` font="-exact-large-title" testId="logo"
      text "Title" testId="title"
component WrappedBrand
  props
    name: enum<"star", "heart">
    align: enum<"center", "space-between", "flex-end", "space-around">
    dir: enum<"row", "row-reverse">
  view
    row testId="row"
      row width="100%" justify-content=align flex-direction=dir
        image `symbol:${name}` font="-exact-large-title" testId="logo"
        text "Title" testId="title"
"#;
    let check_pair = |label: &str, direct_row: &str, wrapped_row: &str| {
        let mut direct = box_app_with(helpers, direct_row);
        let mut wrapped = box_app_with(helpers, wrapped_row);
        for body in [17.0, 53.0] {
            let frames = |r: &mut Runner<NoData>| {
                r.set_root_font_size(body).unwrap();
                let root = node(r, "root");
                r.kernel_mut()
                    .compute_layout(root, Offer::definite(402.0, 874.0))
                    .unwrap();
                let k = r.kernel();
                ["row", "logo", "title"]
                    .iter()
                    .map(|id| k.node(node(r, id)).unwrap().frame)
                    .collect::<Vec<_>>()
            };
            let reference = frames(&mut wrapped);
            assert!(
                reference[1].width > body as f32,
                "{label}, {body} pt body: {reference:?}"
            );
            assert_eq!(frames(&mut direct), reference, "{label}, {body} pt body");
        }
    };
    check_pair(
        "enum-prop-center",
        "SimpleBrand(name=\"star\")",
        "WrappedSimpleBrand(name=\"star\")",
    );
    check_pair(
        "named-enum-center",
        "NamedBrand(name=\"star\")",
        "WrappedNamedBrand(name=\"star\")",
    );
    for alignment in ["center", "space-between", "flex-end", "space-around"] {
        for (label, direct_row, wrapped_row) in [
            (
                "enum-prop",
                format!("Brand(name=\"star\", align=\"{alignment}\", dir=\"row\")"),
                format!("WrappedBrand(name=\"star\", align=\"{alignment}\", dir=\"row\")"),
            ),
            (
                "fn-enum",
                format!(
                    "row testId=\"row\" justify-content=\"{alignment}\"\n  image badge() font=\"-exact-large-title\" testId=\"logo\"\n  text \"Title\" testId=\"title\""
                ),
                format!(
                    "row testId=\"row\"\n  row width=\"100%\" justify-content=\"{alignment}\"\n    image badge() font=\"-exact-large-title\" testId=\"logo\"\n    text \"Title\" testId=\"title\""
                ),
            ),
            (
                "fn-template",
                format!(
                    "row testId=\"row\" justify-content=\"{alignment}\"\n  image numbered(2) font=\"-exact-large-title\" testId=\"logo\"\n  text \"Title\" testId=\"title\""
                ),
                format!(
                    "row testId=\"row\"\n  row width=\"100%\" justify-content=\"{alignment}\"\n    image numbered(2) font=\"-exact-large-title\" testId=\"logo\"\n    text \"Title\" testId=\"title\""
                ),
            ),
        ] {
            check_pair(&format!("{label}, {alignment}"), &direct_row, &wrapped_row);
        }
    }
}

#[test]
fn carried_titles_keep_the_standard_cells_live_text_and_hyphenation() {
    let brand = r#"component SimpleBrand
  props
    name: enum<"star", "heart">
  view
    row testId="row" justify-content="center"
      image `symbol:${name}` font="-exact-large-title" testId="logo"
      text "Title" testId="title"
component WrappedSimpleBrand
  props
    name: enum<"star", "heart">
  view
    row testId="row"
      row width="100%" justify-content="center"
        image `symbol:${name}` font="-exact-large-title" testId="logo"
        text "Title" testId="title"
component BrandRow
  props
    name: enum<"star", "heart">
    centred: bool
    shown: bool
  view
    if centred
      row justify-content="center"
        image `symbol:${name}` alt="Favourite"
        text (shown ? "Alice   Anderson" : "") testId="title"
        text "$20"
    else
      row
        image `symbol:${name}` alt="Favourite"
        text (shown ? "Alice   Anderson" : "") testId="title"
        text "$20"
"#;
    let check = |label: &str, mut rows: [Runner<NoData>; 2]| {
        for title in [None, Some("Alice Anderson"), None] {
            let labels = rows.each_ref().map(|r| {
                let k = r.kernel();
                let list = k.grouped_list(node(r, "list")).unwrap();
                let row = &list.sections[0].rows[0];
                (row.custom, row.title.clone(), row.secondary.clone())
            });
            assert_eq!(labels[0].0, title.is_none(), "{label}");
            assert!(labels[1].0, "{label}");
            assert_eq!(labels[1].1.as_deref(), title, "{label}");
            if title.is_some() {
                assert_eq!(
                    (&labels[1].1, &labels[1].2),
                    (&labels[0].1, &labels[0].2),
                    "{label}"
                );
                assert_eq!(labels[1].2.as_deref(), Some("$20"), "{label}");
            }
            let text = rows[1].kernel().node(node(&rows[1], "title")).unwrap();
            let mut mask = StyleMask::EMPTY;
            mask.set(StyleId::Hyphens);
            assert_eq!(text.computed_style(mask).hyphens, Hyphens::Auto, "{label}");
            for r in &mut rows {
                r.dispatch(node(r, "flip"), exact_runner::Event::Press)
                    .unwrap();
            }
        }
    };
    for source in [
        "\"symbol:star\"",
        "`${\"symbol:star\"}`",
        "`symbol:sf/person.${2}.fill`",
    ] {
        let rows = ["", "justify-content=\"center\""].map(|alignment| {
            box_app(&format!(
                "row {alignment}\n  image {source} alt=\"Favourite\"\n  text (show ? \"Alice   Anderson\" : \"\") testId=\"title\"\n  text \"$20\""
            ))
        });
        check(source, rows);
    }
    check(
        "enum-prop",
        [
            box_app_with(brand, "BrandRow(name=\"star\", centred=false, shown=show)"),
            box_app_with(brand, "BrandRow(name=\"star\", centred=true, shown=show)"),
        ],
    );
    // `aria-hidden` on text stays on the standard cell path.
    let hidden_text = box_app(
        "row justify-content=\"center\"\n  text \"Title\"\n  text \"Hidden\" aria-hidden=true",
    );
    assert!(
        !hidden_text
            .kernel()
            .grouped_list(node(&hidden_text, "list"))
            .unwrap()
            .sections[0]
            .rows[0]
            .custom
    );
}

#[test]
fn a_justified_value_keeps_its_color_unless_the_text_writes_one() {
    for (row_color, color) in [("", ""), ("color=\"red\"", ""), ("", "color=\"blue\"")] {
        let color_of = |alignment, id| {
            let r = box_app(&format!("row {row_color} {alignment}\n  text \"Balance\" testId=\"title\"\n  text \"$20\" testId=\"value\" {color}"));
            r.kernel().node(node(&r, id)).unwrap().text_color()
        };
        let alignment = "justify-content=\"center\"";
        assert_ne!(color_of(alignment, "value"), color_of(alignment, "title"));
        assert_eq!(color_of(alignment, "value"), color_of("", "value"));
    }
}

#[test]
fn a_literal_template_accessory_keeps_the_standard_cell() {
    let r = box_app("row justify-content=\"center\"\n  text \"Title\"\n  image `symbol:checkmark`");
    let list = r.kernel().grouped_list(node(&r, "list")).unwrap();
    let row = &list.sections[0].rows[0];
    assert!(!row.custom);
    assert_eq!(row.accessory, exact_kernel::grouped::Accessory::Checkmark);

    // An enum prop that resolves to a trailing accessory also keeps the standard cell.
    let trailing = r#"component MarkRow
  props
    name: enum<"star", "checkmark">
  view
    row justify-content="center"
      text "Title"
      image `symbol:${name}`
"#;
    let r = box_app_with(trailing, "MarkRow(name=\"checkmark\")");
    let list = r.kernel().grouped_list(node(&r, "list")).unwrap();
    let row = &list.sections[0].rows[0];
    assert!(!row.custom);
    assert_eq!(row.accessory, exact_kernel::grouped::Accessory::Checkmark);

    // A runtime enum state stays on the standard cell path.
    let dynamic = r#"component DynamicRow
  props
    name: enum<"star", "heart">
  view
    row justify-content="center"
      image `symbol:${name}` font="-exact-large-title"
      text "Title"
"#;
    let r = box_app_with(dynamic, "DynamicRow(name=icon)");
    let list = r.kernel().grouped_list(node(&r, "list")).unwrap();
    assert!(!list.sections[0].rows[0].custom);

    // Constant evaluation keeps image validation intact on untaken branches.
    let invalid = "component App\n  view\n    list appearance=\"auto\"\n      section\n        row justify-content=\"center\"\n          image (true ? \"symbol:star\" : \"symbol:not-a-role\")\n          text \"Title\"\n";
    assert!(contract::compile(invalid).is_err());
}

#[test]
fn a_direct_column_keeps_authored_alignment_and_a_plain_minimum_stays_standard() {
    for own in [
        "align-items=\"center\"",
        "justify-content=\"flex-end\"",
        "align-items=\"center\" justify-content=\"flex-end\"",
        "",
    ] {
        let r = box_app(&format!(
            "column min-height=300 {own}\n  text \"Puzzle\"\n  text \"Detail\""
        ));
        let list = r.kernel().grouped_list(node(&r, "list")).unwrap();
        assert_eq!(list.sections[0].rows[0].custom, !own.is_empty(), "{own}");
    }
}
#[test]
fn authored_tiles_have_a_300_point_border_box() {
    for (row, column) in [
        ("", "height=300 align-items=\"center\" justify-content=\"center\" border-radius=16 background-color=\"-exact-fill\""),
        ("", "min-height=300"), ("", "class=Tile"),
        ("height=300", "height=\"100%\""), ("height=300", ""),
        ("class=Tile", "height=\"100%\""),
        ("delete=go", "class=Tile"), ("class=Tile delete=go", "height=\"100%\""),
    ] {
        let r = box_app(&format!("row {row} testId=\"row\"\n  column {column} flex=1 testId=\"tile\"\n    text \"Puzzle\"\n    text \"A 300-point tile\""));
        let k = r.kernel();
        let tile = k.node(node(&r, "tile")).unwrap();
        if !column.is_empty() {
            assert_eq!(tile.frame.height, 300.0, "row {row}, column {column}");
        }
        assert!(k.grouped_list(node(&r, "list")).unwrap().sections[0].rows[0].custom);
        assert_eq!(k.node(node(&r, "row")).unwrap().frame.height, 300.0, "row {row}, column {column}");
        assert_eq!(k.resolved_padding(tile.key).unwrap().1, 0.0, "no subtitle top padding");
        assert_eq!(k.resolved_padding(tile.key).unwrap().3, 0.0, "no subtitle bottom padding");
    }
}

#[test]
fn nullable_boxes_keep_padding_unless_their_presence_is_known() {
    for (own, boxed_padding) in [
        (
            "height=(match [300].at(show ? 0 : 1) { case some(n) => n, case none => none })",
            15.0,
        ),
        (
            "height=(match h { case some(n) => n, case none => none })",
            15.0,
        ),
        (
            "height=(match h { case some(n) => 300, case none => none })",
            15.0,
        ),
        ("class=(show ? Tile : Plain)", 0.0),
        ("class=Tile height=(show ? 300 : none)", 0.0),
        (
            "class=Tile height=(match h { case some(n) => n, case none => none })",
            15.0,
        ),
        ("height=(show ? 300 : none)", 0.0),
        ("background-color=(show ? \"transparent\" : none)", 0.0),
        ("border-radius=(show ? 16 : none)", 0.0),
        ("class=Rounded border-radius=(show ? 16 : none)", 0.0),
        ("min-height=(show ? 300 : none)", 0.0),
        ("align-items=(show ? \"center\" : none)", 0.0),
        ("justify-content=(show ? \"center\" : none)", 0.0),
    ] {
        for on_row in [false, true] {
            if on_row
                && (own.starts_with("min-height")
                    || own.starts_with("align-items")
                    || own.starts_with("justify-content"))
            {
                continue;
            }
            let (row, column) = if on_row { (own, "") } else { ("", own) };
            let mut r = box_app(&format!("row {row} testId=\"row\"\n  column {column} testId=\"tile\"\n    text \"Title\"\n    text \"Detail\""));
            for custom in [false, true, false] {
                let root = node(&r, "root");
                r.kernel_mut()
                    .compute_layout(root, Offer::definite(402.0, 874.0))
                    .unwrap();
                let k = r.kernel();
                // The cell's content margins are the row's padding, its subtitle column's none
                let row = k.node(node(&r, "row")).unwrap();
                let padding = k.resolved_padding(row.key).unwrap();
                let tile = k.node(node(&r, "tile")).unwrap();
                let stack = k.resolved_padding(tile.key).unwrap();
                assert_eq!((stack.1, stack.3), (0.0, 0.0), "{own}, on_row={on_row}");
                assert_eq!(
                    k.grouped_list(node(&r, "list")).unwrap().sections[0].rows[0].custom,
                    custom,
                    "{own}, on_row={on_row}"
                );
                assert_eq!(
                    k.grouped_list(node(&r, "list")).unwrap().sections[0].rows[0].subtitle,
                    !custom
                );
                assert_eq!(
                    (padding.1, padding.3),
                    if custom {
                        (boxed_padding, boxed_padding)
                    } else {
                        (15.0, 15.0)
                    },
                    "{own}, on_row={on_row}, custom={custom}"
                );
                r.dispatch(node(&r, "flip"), exact_runner::Event::Press)
                    .unwrap();
            }
        }
    }
}

#[test]
fn literal_absent_boxes_keep_standard_subtitle_padding() {
    let r = box_app("row height=(true ? none : 300) testId=\"row\"\n  column height=(true ? none : 300) testId=\"tile\"\n    text \"Title\"\n    text \"Detail\"");
    let k = r.kernel();
    let row = &k.grouped_list(node(&r, "list")).unwrap().sections[0].rows[0];
    assert!(!row.custom);
    assert!(row.subtitle);
    // The cell's content margins are the row's padding
    let padding = k
        .resolved_padding(k.node(node(&r, "row")).unwrap().key)
        .unwrap();
    assert_eq!((padding.1, padding.3), (15.0, 15.0));
}

#[test]
fn plain_justified_rows_keep_lexical_scope_and_match_lean() {
    use contract_syntax::{Expr, Node};

    fn lean_wrapped(source: &str) -> bool {
        fn find_row(nodes: &[Node]) -> Option<&[Node]> {
            for node in nodes {
                match node {
                    Node::Element {
                        attrs, children, ..
                    } => {
                        let is_row = attrs.iter().any(|a| {
                            a.name == "testId" && matches!(&a.value, Expr::Str(v, _) if v == "row")
                        });
                        if is_row {
                            return Some(children);
                        }
                        if let Some(found) = find_row(children) {
                            return Some(found);
                        }
                    }
                    Node::When {
                        then, otherwise, ..
                    } => {
                        if let Some(found) = find_row(then).or_else(|| find_row(otherwise)) {
                            return Some(found);
                        }
                    }
                    Node::Each { body, .. } => {
                        if let Some(found) = find_row(body) {
                            return Some(found);
                        }
                    }
                    Node::Match { some, none, .. } => {
                        if let Some(found) = find_row(&some.1).or_else(|| find_row(none)) {
                            return Some(found);
                        }
                    }
                    Node::Use { .. } | Node::Children { .. } => {}
                }
            }
            None
        }
        let file = contract_syntax::parse(source).unwrap();
        let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
        let (typed, _) = contract_syntax::expand_typed(checked.file);
        let view = contract_lower::expand_row_deletes(&typed, &checked);
        assert!(contract::lean::emit_checked(&checked, "app").is_ok());
        let children = find_row(&view).expect("testId=\"row\" in Lean view");
        matches!(
            children,
            [Node::Element { tag, attrs, .. }]
                if tag == "row"
                    && attrs.iter().any(|a| {
                        a.name == "ua:width" && matches!(&a.value, Expr::Str(v, _) if v == "100%")
                    })
        )
    }

    let boot = |source: &str| {
        set_column(Column::Ios);
        let plan = contract::bake(contract::compile(source).unwrap(), NoData).unwrap();
        let mut r = Runner::boot(
            plan,
            NoData,
            Kernel::new(Box::new(Symbols::default())),
            Default::default(),
            "/",
        )
        .unwrap();
        let root = node(&r, "root");
        r.kernel_mut()
            .compute_layout(root, Offer::definite(402.0, 874.0))
            .unwrap();
        r
    };

    let wrap_app = |decls: &str, body: &str| {
        let body = body
            .lines()
            .map(|l| format!("      {l}\n"))
            .collect::<String>();
        format!(
            "shape RowItem\n  icon: string\nfn badge(): string = \"symbol:star\"\nfn list_auto(): string = \"auto\"\ncomponent App\n{decls}  view\n    column testId=\"root\" width=402 height=874\n{body}"
        )
    };

    fn row_markup(wrap: bool, align: &str, dir: &str, src: &str) -> String {
        if wrap {
            format!(
                "row testId=\"row\"\n  row width=\"100%\" justify-content={align}{dir}\n    image {src} font=\"-exact-large-title\" testId=\"logo\"\n    text \"Title\" testId=\"title\""
            )
        } else {
            format!(
                "row testId=\"row\" justify-content={align}{dir}\n  image {src} font=\"-exact-large-title\" testId=\"logo\"\n  text \"Title\" testId=\"title\""
            )
        }
    }

    fn indent(text: &str, spaces: usize) -> String {
        let pad = " ".repeat(spaces);
        text.lines()
            .map(|l| format!("{pad}{l}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    type Case = (&'static str, &'static str, fn(bool) -> String);
    let cases: [Case; 15] = [
        ("cardless-appearance-quoted", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section background-color=\"transparent\"\n{}",
                indent(&row_markup(w, "\"center\"", "", "\"symbol:star\""), 4)
            )
        }),
        ("cardless-appearance-template", "", |w| {
            format!(
                "list appearance=`auto` testId=\"list\" flex=1\n  section background-color=\"transparent\"\n{}",
                indent(&row_markup(w, "\"center\"", "", "\"symbol:star\""), 4)
            )
        }),
        ("cardless-appearance-scoped-template", "", |w| {
            format!(
                "for item in [\"none\"] key=item\n  list appearance=`${{true ? \"auto\" : item}}` listStyle=`inset-grouped` testId=\"list\" flex=1\n    section background-color=\"transparent\"\n{}",
                indent(&row_markup(w, "\"center\"", "", "\"symbol:star\""), 6)
            )
        }),
        ("cardless-fn-badge-and-template-appearance", "", |w| {
            format!(
                "list appearance=`${{list_auto()}}` testId=\"list\" flex=1\n  section background-color=\"transparent\"\n{}",
                indent(&row_markup(w, "\"center\"", "", "badge()"), 4)
            )
        }),
        ("for-in-section", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [\"symbol:heart\"] key=item\n{}",
                indent(
                    &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                    6
                )
            )
        }),
        ("for-around-list", "", |w| {
            format!(
                "for item in [\"symbol:heart\"] key=item\n  list appearance=\"auto\" testId=\"list\" flex=1\n    section\n{}",
                indent(
                    &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                    6
                )
            )
        }),
        ("for-around-section", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  for item in [\"symbol:heart\"] key=item\n    section\n{}",
                indent(
                    &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                    6
                )
            )
        }),
        ("for-index-in-section", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item, idx in [\"symbol:heart\"] key=item\n{}",
                indent(
                    &row_markup(
                        w,
                        "\"center\"",
                        "",
                        "`symbol:sf/person.${true ? 2 : idx}.fill`"
                    ),
                    6
                )
            )
        }),
        ("for-align-and-dir-in-section", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [\"flex-end\"] key=item\n{}",
                indent(
                    &row_markup(
                        w,
                        "(true ? \"center\" : item)",
                        " flex-direction=(true ? \"row\" : item)",
                        "\"symbol:star\""
                    ),
                    6
                )
            )
        }),
        ("for-shadowing-state", "  state item = 1\n", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [\"symbol:heart\"] key=item\n{}",
                indent(
                    &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                    6
                )
            )
        }),
        ("for-record-in-section", "", |w| {
            format!(
                "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [RowItem(icon=\"symbol:heart\")] key=item.icon\n{}",
                indent(
                    &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item.icon)"),
                    6
                )
            )
        }),
        (
            "match-in-section",
            "  state maybe: option<string> = some(\"symbol:heart\")\n",
            |w| {
                format!(
                    "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    match maybe\n      case some(item)\n{}\n      case none\n        row\n          text \"Empty\"",
                    indent(
                        &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                        8
                    )
                )
            },
        ),
        (
            "match-around-section",
            "  state maybe: option<string> = some(\"symbol:heart\")\n",
            |w| {
                format!(
                    "list appearance=\"auto\" testId=\"list\" flex=1\n  match maybe\n    case some(item)\n      section\n{}\n    case none\n      section\n        row\n          text \"Empty\"",
                    indent(
                        &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                        8
                    )
                )
            },
        ),
        (
            "match-around-list",
            "  state maybe: option<string> = some(\"symbol:heart\")\n",
            |w| {
                format!(
                    "match maybe\n  case some(item)\n    list appearance=\"auto\" testId=\"list\" flex=1\n      section\n{}\n  case none\n    text \"Empty\"",
                    indent(
                        &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : item)"),
                        8
                    )
                )
            },
        ),
        (
            "nested-for-and-match-none",
            "  state maybe: option<number> = none\n",
            |w| {
                format!(
                    "for outer in [\"symbol:heart\"] key=outer\n  list appearance=\"auto\" testId=\"list\" flex=1\n    section\n      match maybe\n        case some(outer)\n          row\n            text `${{outer}}`\n        case none\n{}",
                    indent(
                        &row_markup(w, "\"center\"", "", "(true ? \"symbol:star\" : outer)"),
                        10
                    )
                )
            },
        ),
    ];

    for (label, decls, make_body) in cases {
        let direct_src = wrap_app(decls, &make_body(false));
        let wrapped_src = wrap_app(decls, &make_body(true));
        assert!(lean_wrapped(&direct_src), "{label}: Lean should wrap row");
        let mut direct = boot(&direct_src);
        let mut wrapped = boot(&wrapped_src);
        assert_eq!(
            direct.plan().nodes.len(),
            wrapped.plan().nodes.len(),
            "{label}: plan node count should match handwritten wrapper"
        );
        assert!(
            direct
                .kernel()
                .grouped_list(node(&direct, "list"))
                .unwrap()
                .sections[0]
                .rows[0]
                .custom,
            "{label}: plan should mark row custom"
        );
        for body in [17.0, 53.0] {
            let frames = |r: &mut Runner<NoData>| {
                r.set_root_font_size(body).unwrap();
                let root = node(r, "root");
                r.kernel_mut()
                    .compute_layout(root, Offer::definite(402.0, 874.0))
                    .unwrap();
                let k = r.kernel();
                ["row", "logo", "title"]
                    .iter()
                    .map(|id| k.node(node(r, id)).unwrap().frame)
                    .collect::<Vec<_>>()
            };
            let reference = frames(&mut wrapped);
            assert!(
                reference[1].width > body as f32,
                "{label}, {body} pt: {reference:?}"
            );
            assert_eq!(frames(&mut direct), reference, "{label}, {body} pt");
        }
    }

    // Negative cases: runtime-dependent branch and trailing accessory stay standard in both plan and Lean.
    for (label, decls, body) in [
        (
            "for-runtime-arm",
            "",
            "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [\"symbol:heart\"] key=item\n      row testId=\"row\" justify-content=\"center\"\n        image (false ? \"symbol:star\" : item) font=\"-exact-large-title\"\n        text \"Title\"",
        ),
        (
            "match-runtime-arm",
            "  state maybe: option<string> = some(\"symbol:heart\")\n",
            "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    match maybe\n      case some(item)\n        row testId=\"row\" justify-content=\"center\"\n          image (false ? \"symbol:star\" : item) font=\"-exact-large-title\"\n          text \"Title\"\n      case none\n        row\n          text \"Empty\"",
        ),
        (
            "for-trailing-accessory",
            "",
            "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    for item in [\"symbol:heart\"] key=item\n      row testId=\"row\" justify-content=\"center\"\n        text \"Title\"\n        image (true ? \"symbol:checkmark\" : item)",
        ),
        (
            "match-trailing-accessory",
            "  state maybe: option<string> = some(\"symbol:heart\")\n",
            "list appearance=\"auto\" testId=\"list\" flex=1\n  section\n    match maybe\n      case some(item)\n        row testId=\"row\" justify-content=\"center\"\n          text \"Title\"\n          image (true ? \"symbol:checkmark\" : item)\n      case none\n        row\n          text \"Empty\"",
        ),
    ] {
        let src = wrap_app(decls, body);
        assert!(
            !lean_wrapped(&src),
            "{label}: Lean should keep standard cell"
        );
        let r = boot(&src);
        let row = &r
            .kernel()
            .grouped_list(node(&r, "list"))
            .unwrap()
            .sections[0]
            .rows[0];
        assert!(!row.custom, "{label}: plan should keep standard cell");
        if label.ends_with("trailing-accessory") {
            assert_eq!(row.accessory, exact_kernel::grouped::Accessory::Checkmark);
        }
    }
}
