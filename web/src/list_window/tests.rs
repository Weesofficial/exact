use super::*;

const HOLDER: &str = "const windowHeights=new Map();";

fn release(routed: bool, selection: Selection) -> String {
    runtime(
        false,
        (routed, routed),
        routed,
        selection,
        Default::default(),
        false,
        false,
        (false, false, false),
    )
    .unwrap()
}

fn selection(measured: bool) -> Selection {
    Selection {
        element: true,
        estimated: measured,
        proven: !measured,
        ..Selection::default()
    }
}

fn has_holder(source: &str, selected: bool) -> bool {
    source.contains(HOLDER) == selected
}

#[test]
fn seeded_row_geometry_selects_a_fixed_measured_or_ordinary_list() {
    let (fixed, measured, none) = (Some(false), Some(true), None);
    for (list, row, window) in [
        ("", "row height=36", fixed),
        ("border-width=1", "row height=36", fixed),
        ("", "row height=36 padding=4", measured),
        ("", "row height=36 margin-bottom=4", measured),
        ("", "row max-height=36", none),
        ("", r#"row max-height=36 overflow="hidden""#, measured),
        ("", r#"image "/a.png" alt="A" max-height=36"#, measured),
        ("", r#"image "symbol:star" alt="A" max-height=36"#, measured),
        ("", "row min-height=36", measured),
        ("", r#"image "/a.png" alt="A" width=36 height=36"#, fixed),
        ("", r#"link href="https://a.example" height=36"#, measured),
        ("", "button press=select(i) height=36", measured),
        (
            "",
            r#"button press=select(i) appearance="auto" height=36"#,
            measured,
        ),
        (
            "",
            r#"text "[A](https://a.example)" markup="markdown" min-height=36 user-select="none""#,
            measured,
        ),
        ("", r#"input type="checkbox" aria-label="A""#, none),
        (
            "",
            r#"button press=select(i) appearance="none" height=36"#,
            fixed,
        ),
        (
            "",
            r#"button press=select(i) appearance="none" display="block" height=36"#,
            fixed,
        ),
        (
            "",
            r#"button press=select(i) appearance="none" height=36 padding=4"#,
            measured,
        ),
        ("", r#"button press=select(i) appearance="none""#, measured),
        ("", "row height=(i > 5 ? 36 : 24)", measured),
        ("", "row min-height=0", measured),
        ("", r#"row min-height="24px""#, measured),
        ("", r#"row max-height="50%" overflow="hidden""#, none),
        ("", r#"row max-height="none""#, none),
        ("", r#"row height="50%""#, none),
        ("", "row min-height=(i > 5 ? 36 : 24)", none),
        ("", r#"row max-height=size overflow="hidden""#, none),
        ("", "row height=i margin-bottom=4", none),
        ("border-width=1", "row height=i", none),
        ("", "button press=select(i) height=size", none),
        ("", r#"link href="https://a.example" height="50%""#, none),
        ("", r#"image "/a.png" alt="A" height=i"#, none),
        ("", r#"row height=36 position="relative" top=4"#, none),
        ("", "row height=36 margin-block=4", measured),
        ("", "row height=36 margin-block=-20", none),
        ("", "row height=36 margin-block=(i > 5 ? -4 : 4)", none),
        (r#"scroll-snap-type="y mandatory""#, "row height=36", none),
    ] {
        let source = format!(
            r#"component App
  state current = 0
  state size = 36
  action select(i: number)
    current = i
    size = 48
  view
    list virtualized=true height=360 estimated-item-height=36 {list}
      for i in range(200) key=i
        {row}
          text i.toString()
"#
        );
        let source = match row.split(' ').next() {
            Some("image" | "input" | "text") => source.replace("          text i.toString()\n", ""),
            _ => source,
        };
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let admitted = windows(&plan).values().next();
        assert_eq!(admitted.map(|w| w.measured), window, "{list} {row}");
        if let Some(window) = admitted {
            assert_eq!(window.pitch, 36.);
            // Markdown can hold a link.
            if row.starts_with("button") || row.starts_with("link") || row.contains("markup") {
                assert!(window.pins, "{row}");
            }
            assert_eq!(
                window.image_rows,
                row.starts_with("image") && !row.contains("symbol:")
            );
        }
    }
}

#[test]
fn a_shared_component_brings_its_image_and_its_button_to_the_row() {
    for (body, found) in [
        (r#"image "/a.png" alt=label"#, (true, false)),
        (r#"image "symbol:star" alt=label"#, (false, false)),
        (
            "button press=pick(label) appearance=\"none\"\n        text label user-select=\"none\"",
            (false, true),
        ),
        (r#"text label user-select="none""#, (false, false)),
    ] {
        let source = format!(
            r#"component App
  state picked = ""
  action pick(label: string)
    picked = label
  view
    column
      list virtualized=true height=360 estimated-item-height=36 listStyle="none"
        for i in range(200) key=i
          row
            Card(label=i.toString(), pick=pick)
      Card(label="a", pick=pick)
      Card(label="b", pick=pick)

component Card(label: string, pick: action(string))
  view
    row
      {body}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        assert_eq!(compiled.component_defs.len(), 1, "{body}");
        let plan = Plan::new(&compiled);
        let window = windows(&plan).values().next().unwrap();
        assert_eq!((window.image_rows, window.pins), found, "{body}");
    }
}

#[test]
fn kept_ports_follows_the_published_measured_lists() {
    let fixture = include_str!("../../../apps/web-fixture/list-window/app.contract");
    let measured = fixture.replace("row height=96", "row height=(position == 0 ? 100 : 96)");
    let element = measured.replace("max-height=\"none\"", "height=480 overflow-y=\"auto\"");
    let list = element.find("          list virtualized=").unwrap();
    let pruned = format!(
        "{}          if false\n{}          else\n            view\n",
        &element[..list],
        element[list..]
            .lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>()
    );
    for (name, source, ports) in [
        ("fixed", fixture, (false, false)),
        ("pruned", &pruned, (false, false)),
        ("element", &element, (true, false)),
        ("document", &measured, (true, true)),
    ] {
        let compiled = contract::compile(source).unwrap();
        let mut plan = Plan::new(&compiled);
        if name == "pruned" {
            let (&site, _) = windows(&plan).first_key_value().unwrap();
            let arm = plan.node(NodesId(site as u32)).arm.unwrap();
            let region = plan.arm(arm).region;
            let other = plan
                .region(region)
                .arms
                .iter()
                .position(|id| id != arm)
                .unwrap();
            plan.facts.route_arms = Some(BTreeMap::from([(region.0, other)]));
        }
        assert_eq!(kept_ports(&plan, false), Some(ports), "{name}");
    }
}

#[test]
fn seeded_short_enclosing_repeat_excludes_measured_window() {
    let compiled = contract::compile(include_str!(
        "../../tests/fixtures/list-window/nested.contract"
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    assert_eq!(windows(&plan).len(), 1);
    let qualified = |instances| crate::resource::repeat_keys_qualified(&plan, instances, false);
    assert!(qualified(true));
    assert!(!qualified(false));
    assert_eq!(kept_ports(&plan, qualified(true)), Some((true, false)));
    assert_eq!(
        kept_ports(&plan, qualified(false)),
        None,
        "a measured window under a short repeat cannot use the holder"
    );
}

#[test]
fn kept_height_selection_follows_routing_and_estimates() {
    for (routed, list, expected) in [
        (true, selection(true), true),
        (true, selection(false), false),
        (true, Selection::default(), false),
        (false, selection(true), false),
    ] {
        assert!(
            has_holder(&release(routed, list), expected),
            "routed={routed}, measured={}: expected holder={expected}",
            list.estimated
        );
    }
}

#[test]
fn seeded_kept_height_selection_refuses_missing_and_extra_holders() {
    let measured = selection(true);
    assert!(!has_holder(&release(false, measured), true));
    assert!(!has_holder(&release(true, measured), false));
}
