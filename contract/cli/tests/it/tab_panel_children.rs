//! Lowering checks and rewrites a tab panel's children as their author wrote
//! them, and lowers them in the panel's one arm (LLP 1075.003 §9.14).

use crate::source::{boxed, NoData, Source};
use contract_syntax::{Expr, Node};
use exact_kernel::{Dimension, Kernel, Offer, PropId};
use exact_plan::{ArmsId, RegionKind};
use exact_runner::Runner;

fn indent(source: &str, prefix: &str) -> String {
    source
        .lines()
        .map(|line| format!("{prefix}{line}\n"))
        .collect()
}

fn app(panel: &str, components: &str) -> String {
    let panel = indent(panel, "      ");
    format!(
        r#"routes nav
  tab a "/"
  tab b "/b"

component App
  action pick(url: string)
    nav = go(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${{top(nav).id}}` navigationBack="back" testId="root"
      row role="tablist"
        button role="tab" aria-controls="panel-a" aria-selected=(top(nav).name == "a") press=pick("/")
          text "A"
        button role="tab" aria-controls="panel-b" aria-selected=(top(nav).name == "b") press=pick("/b")
          text "B"
{panel}      column role="tabpanel" id="panel-b"
        text "B"
{components}"#
    )
}

fn boot(panel: &str, components: &str) -> Runner<Source> {
    Runner::boot(
        contract::compile(&app(panel, components)).unwrap_or_else(|e| panic!("{e}")),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn id(r: &Runner<Source>, test_id: &str) -> u32 {
    let k = r.kernel();
    k.node_by_key(k.find_by_test_id(test_id)[0]).unwrap().id
}

fn panel_arm(r: &Runner<Source>) -> ArmsId {
    let site = Some(r.plan_site_of(id(r, "panel")).unwrap());
    let plan = r.plan();
    let children = plan.nodes.iter().filter(|n| n.parent == site).count();
    let regions: Vec<_> = plan
        .regions
        .iter()
        .filter(|region| region.parent == site)
        .collect();
    let (0, [region]) = (children, regions.as_slice()) else {
        panic!("expected one region under the panel");
    };
    assert_eq!(
        (region.kind, region.order, region.arms.len),
        (RegionKind::When, 0, 2)
    );
    region.arms.iter().next().unwrap()
}

#[test]
fn a_section_panel_keeps_its_header_and_row() {
    let r = boot(
        r#"list appearance="auto"
  section role="tabpanel" id="panel-a" testId="panel"
    header testId="head"
      text "Head"
    row testId="row"
      text "Row""#,
        "",
    );
    let arm = panel_arm(&r);
    for test_id in ["head", "row"] {
        let site = r.plan_site_of(id(&r, test_id)).unwrap();
        assert_eq!(r.plan().node(site).arm, Some(arm), "{test_id}");
    }
}

#[test]
fn a_grouped_row_panel_keeps_its_childs_height_in_the_arm() {
    let r = boot(
        r#"list appearance="auto"
  section
    row role="tabpanel" id="panel-a" testId="panel"
      Tile()"#,
        r#"
component Tile
  state show = true
  view
    column height=(show ? 300 : none)
      text "Title"
      text "Subtitle"
"#,
    );
    let row = r.kernel().node(id(&r, "panel")).unwrap();
    assert_eq!(row.style.padding_top, Dimension::Points(15.0));
    assert_eq!(row.style.padding_bottom, Dimension::Points(15.0));
}

#[test]
fn a_header_panel_folds_its_text_inside_the_arm() {
    let r = boot(
        r#"list appearance="auto"
  section
    header role="tabpanel" id="panel-a" testId="panel"
      Title()
    row
      text "Row""#,
        r#"
component Title
  state on = true
  view
    if on
      text "Head" testId="title"
    else
      text "Off" testId="title"
"#,
    );
    let title = id(&r, "title");
    let site = r.plan_site_of(title).unwrap();
    assert_eq!(r.plan().node(site).arm, Some(panel_arm(&r)));
    let node = r.kernel().node(title).unwrap();
    assert_eq!(node.props.str(PropId::Text), Some("Head"));
}

#[test]
fn a_grouped_header_cannot_fold_text_panels_into_one_text() {
    let e = contract::compile(&app(
        r#"list appearance="auto"
  section
    header
      if top(nav).name == "a"
        Title()
      else
        Title()
    row
      text "Row""#,
        r#"
component Title
  slot
  view
    text "Head" role="tabpanel"
      children
"#,
    ))
    .unwrap_err();
    assert_eq!(e.id, "lower-grouped-list", "{e}");
}

#[test]
fn the_lean_embedding_reads_a_row_panels_children_as_the_plan_does() {
    let panel = r#"list appearance="auto"
  section
    row role="tabpanel" id="panel-a" testId="panel"
      text "Title"
      text "One"
      text "Two""#;
    let file = contract_syntax::parse(&app(panel, "")).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let (expanded, _) = contract_syntax::expand_typed(&file);
    let view = contract_lower::expand_row_deletes(&expanded, &checked);
    let embedded = Node::walk(&view)
        .find_map(|n| match n {
            Node::Element {
                attrs, children, ..
            } if attrs.iter().any(|a| a.name == "testId") => match children.as_slice() {
                [Node::When { tag, then, .. }] if expanded.lazy_panels.contains(tag) => Some(then),
                _ => None,
            },
            _ => None,
        })
        .expect("the row's children in its arm");
    let r = boot(panel, "");
    let arm = Some(panel_arm(&r));
    let lowered = r
        .plan()
        .nodes
        .iter()
        .filter(|n| n.arm == arm && n.parent.is_none());
    assert_eq!(embedded.len(), lowered.count());
    assert_ne!(
        embedded.len(),
        3,
        "the row's texts are boxed as the plan's are"
    );
}

#[test]
fn a_list_panel_holds_its_swipe_rows_inside_the_arm() {
    fn arm(node: &Node) -> (u32, &[Node]) {
        let Node::Element {
            panel: None,
            children,
            ..
        } = node
        else {
            panic!("expected a panel in the expander's shape");
        };
        let [Node::When {
            tag,
            cond: Expr::Bool(true, _),
            then,
            otherwise,
            ..
        }] = children.as_slice()
        else {
            panic!("expected one panel arm");
        };
        assert!(otherwise.is_empty());
        (*tag, then)
    }

    let panel = r#"list role="tabpanel" id="panel-a" testId="panel"
  row role="tabpanel" id="swipe-row" delete=pick("/b")
    text "Row""#;
    let file = contract_syntax::parse(&app(panel, "")).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let (expanded, _) = contract_syntax::expand_typed(&file);
    let view = contract_lower::expand_row_deletes(&expanded, &checked);
    let original_list = &expanded.root.view[0].child_lists()[0][1];
    let (original_tag, original_rows) = arm(original_list);
    let (
        arm_tag,
        [Node::Element {
            tag,
            children,
            panel: None,
            ..
        }],
    ) = arm(&view[0].child_lists()[0][1])
    else {
        panic!("expected a scroll inside the list's arm");
    };
    assert_eq!(arm_tag, original_tag);
    assert_eq!(tag, "scroll");
    let [row @ Node::Element { tag, attrs, .. }, Node::Element {
        tag: action,
        attrs: button,
        panel: None,
        ..
    }] = children.as_slice()
    else {
        panic!("expected the row and its delete action");
    };
    assert_eq!((tag.as_str(), action.as_str()), ("row", "button"));
    assert!(attrs
        .iter()
        .any(|a| a.name == "role" && matches!(&a.value, Expr::Str(v, _) if v == "tabpanel")));
    assert!(button.iter().any(|a| a.name == "press"));
    assert_eq!(arm(row), arm(&original_rows[0]));
    panel_arm(&boot(panel, ""));
}

#[test]
fn a_description_list_panel_starts_with_a_term() {
    let e = contract::compile(&app(
        "dl role=\"tabpanel\" id=\"panel-a\"\n  dd\n    text \"d\"",
        "",
    ))
    .unwrap_err();
    assert!(
        e.id == "lower-dl-content"
            && e.message
                .contains("a `dl`'s first group starts with its `dt`"),
        "{e}"
    );
}

#[test]
fn a_void_panel_can_have_an_empty_slot_fill() {
    for tag in ["hr", "progress"] {
        let r = boot(
            "Rule()",
            &format!(
                "\ncomponent Rule\n  slot\n  view\n    {tag} role=\"tabpanel\" id=\"panel-a\" testId=\"panel\"\n      children\n"
            ),
        );
        panel_arm(&r);
    }
}

#[test]
fn the_first_section_has_the_same_top_margin_in_a_list_panel() {
    let list = r#"list appearance="auto" testId="list""#;
    let section = r#"  section testId="section"
    row
      text "Row""#;
    let top = |mut r: Runner<Source>| {
        let root = id(&r, "root");
        r.kernel_mut()
            .compute_layout(root, Offer::definite(402.0, 874.0))
            .unwrap();
        let y = |test_id| r.kernel().node(id(&r, test_id)).unwrap().frame.y;
        y("section") - y("list")
    };
    let direct = format!("{list} role=\"tabpanel\" id=\"panel-a\"\n{section}");
    let wrapped = format!(
        "column role=\"tabpanel\" id=\"panel-a\"\n{}",
        indent(&format!("{list}\n{section}"), "  "),
    );
    assert_eq!(top(boot(&direct, "")), top(boot(&wrapped, "")));
}

#[test]
fn a_section_header_must_be_outside_an_authored_if() {
    let e = contract::compile(&app(
        r#"list appearance="auto" id="panel-a"
  section role="tabpanel"
    if true
      header
        text "Head"
      Stateful()"#,
        r#"
component Stateful
  state label = "Row"
  view
    row
      text label
"#,
    ))
    .unwrap_err();
    assert!(
        e.id == "lower-grouped-list" && e.message.contains("outside `if`"),
        "{e}"
    );
}

#[test]
fn a_table_panels_implied_body_is_in_its_arm() {
    let r = boot(
        r#"table role="tabpanel" id="panel-a" testId="panel"
  tr testId="first"
    td
      text "A"
  tr
    td
      text "B""#,
        "",
    );
    let row = r.kernel().node(id(&r, "first")).unwrap();
    let body = r.kernel().node(row.parent.unwrap()).unwrap();
    let body_site = r.plan_site_of(body.id).unwrap();
    assert_eq!(
        (
            body.props.str(PropId::SemanticTag),
            r.plan().node(body_site).arm
        ),
        (Some("tbody"), Some(panel_arm(&r)))
    );
}

/// The ids of the warnings `panel` earns with `components`.
fn warned(panel: &str, components: &str) -> Vec<String> {
    crate::warnings::warned(&app(panel, components))
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn a_panel_keyed_by_its_position_holds_its_components_state() {
    let ids = warned(
        r#"for t, i in ["a"] key=i
  column role="tabpanel" id=`panel-${t}`
    Stateful()"#,
        r#"
component Stateful
  state label = "Row"
  view
    text label
"#,
    );
    assert!(ids.iter().any(|id| id == "lower-key-position"), "{ids:?}");
}

#[test]
fn a_transform_choice_on_a_panels_state_varies_with_the_panels_row() {
    let ids = warned(
        r#"column overflow="hidden"
  column id="outer" width="100%" height="100%" box-sizing="border-box" overflow="hidden"
    column id="inner" width="100%" height="100%" box-sizing="border-box"
      for t in ["a", "c"] key=t
        column role="tabpanel" id=`panel-${t}`
          Handle()"#,
        r#"
component Handle
  state active = true
  state n = 0
  action geometry(bw: number, bh: number, pw: number, ph: number)
    n = 1
  action release(x: number, y: number, scale: number, vx: number, vy: number, vs: number)
    n = 2
  view
    if active
      column transformDragFor="outer" transformgeometry=geometry transformrelease=release
    else
      column transformDragFor="inner" transformgeometry=geometry transformrelease=release
"#,
    );
    let owners = ids
        .iter()
        .filter(|id| *id == "lower-transform-drag-owners")
        .count();
    assert_eq!(owners, 2, "{ids:?}");
}
