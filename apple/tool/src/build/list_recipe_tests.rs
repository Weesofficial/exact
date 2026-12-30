//! What the lists of an app select in its core archive.
use super::*;

#[test]
fn a_fixed_release_omits_the_markdown_and_the_section_rows_it_lacks() {
    let omits = |change: &dyn Fn(&mut CoreArchivePlan)| {
        let selected = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let mut plan = selected.ios_plan(
            false,
            ("rust-native", "aarch64-apple-ios", "session"),
            false,
        );
        change(&mut plan);
        let args = core_archive_recipe("rust-core", &plan, Some("links.rs")).unwrap();
        ["exact_no_markdown", "exact_no_section_rows"]
            .map(|flag| args.iter().any(|arg| arg.contains(flag)))
    };
    assert_eq!(omits(&|_| {}), [true, true]);
    assert_eq!(omits(&|plan| plan.markdown_runs = true), [false, true]);
    assert_eq!(omits(&|plan| plan.uikit.section_rows = true), [true, false]);
    assert_eq!(
        omits(&|plan| plan.uikit.delivery_check = true),
        [false, false]
    );
    assert_eq!(omits(&|plan| plan.development = true), [false, false]);
    assert_eq!(omits(&|plan| plan.appkit_host = true), [false, false]);
}

#[test]
fn only_a_windowed_list_with_rows_in_its_sections_links_their_window() {
    let rows = "\n          for n in range(90) key=n:\n            text n";
    for (attrs, card, links) in [
        ("listStyle=\"grouped\" virtualized=true", rows, true),
        ("listStyle=\"grouped\"", rows, false),
        ("virtualized=true", rows, false),
        (
            "listStyle=\"grouped\" virtualized=true",
            "\n          text \"One\"",
            false,
        ),
        (
            "listStyle=\"grouped\" virtualized=true",
            "\n          if g > 0:\n            text \"One\"",
            false,
        ),
    ] {
        let source = format!(
            "component App:\n  view:\n    list height=460 {attrs}:\n      for g in range(3) key=g:\n        section:{card}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let omits = native_archive_args(&plan, true);
        let omits = omits.iter().any(|a| a.contains("exact_no_section_rows"));
        assert_eq!(omits, !links, "{attrs}{card}");
    }
}

#[test]
fn only_a_page_that_builds_all_its_rows_gets_the_far_ones_later() {
    let page = |rows: &str| {
        format!(
            "routes nav:\n  home \"/\":\n    page \"/page\"\n\ncomponent App:\n  action follow(url: string):\n    nav = go(nav, url)\n  action back:\n    nav = back(nav)\n  view:\n    main navigationKey=`${{top(nav).id}}` navigationBack=\"back\" navigate=follow:\n      for e in stack(nav) key=e.id:\n        column navigationKey=`${{e.id}}`:\n          {rows}"
        )
    };
    let each = "for n in range(90) key=n:\n              text n\n";
    for (rows, links) in [
        (format!("scroll height=460:\n            {each}"), true),
        (format!("scroll height=460:\n            Rows()\n\ncomponent Rows:\n  view:\n    column:\n      for n in range(90) key=n:\n        text n\n"), true),
        (format!("list height=460:\n            {each}"), true),
        (format!("list height=460 virtualized=true:\n            {each}"), false),
        (format!("column:\n            {each}"), false),
        ("scroll height=460:\n            text \"One\"\n".into(), false),
    ] {
        let plan = contract::compile(&page(&rows)).unwrap();
        assert_eq!(exact_core_plan::lists::opens_long_pages(&plan), links, "{rows}");
        let args = native_archive_args(&plan, true);
        let linked = args.iter().any(|a| a.contains("exact_later_rows"));
        assert_eq!(linked, links, "{rows}");
    }
    let one = "component App:\n  view:\n    scroll height=460:\n      for n in range(90) key=n:\n        text n\n";
    let plan = contract::compile(one).unwrap();
    assert!(
        !exact_core_plan::lists::opens_long_pages(&plan),
        "an app without pages"
    );
}

#[test]
fn grouped_reorder_links_focus_and_row_lookup_only_for_a_bound_list() {
    use crate::build::swift_hooks::{owner_policy, SwiftHooks};
    let source = include_str!("../../../../contract/tests/fixtures/section-reorder.contract");
    for (binding, expected) in [("", false), ("reorderdrop=drop", true)] {
        let plan = contract::compile(&source.replace("reorderdrop=drop", binding)).unwrap();
        let args = native_archive_args(&plan, true);
        assert_eq!(
            args.iter().any(|a| a.contains("exact_section_reorder")),
            expected
        );
        let mut links = String::new();
        SwiftHooks {
            appearance: true,
            gestures: true,
            owner: owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func hasReorderGrips("), expected);
    }
}

#[test]
fn list_selection_links_only_for_bound_uikit_lists() {
    let app = root().join("apple/tool/tests/list/cards");
    let cards = include_str!("../../tests/list/cards/app.contract");
    for bound in [false, true] {
        let source = if bound {
            cards.to_owned()
        } else {
            cards
                .replace(" bind=selected", "")
                .replace(" bind=picks", "")
        };
        let plan = contract::compile(&source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let mut sources = vec![];
        swift_link::select_opt_in_hosts(&plan, &app, false, false, false, &mut sources, &own)
            .unwrap();
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("list-selection/ListSelection.swift")),
            bound
        );
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_list_selection")),
            bound
        );
        crate::admit::admit_ios_plan(&plan, &app, false).unwrap();
        crate::admit::admit_ios_plan(&plan, &app, true).unwrap();
        let mut shared = Selected::of(&BuildAction::Link);
        let resident =
            shared.configure_plan_providers(&plan, &serde_json::Value::Null, (false, true, false));
        assert_eq!(resident.is_err(), bound);
    }
}

#[test]
fn a_list_links_clipboard_commands_only_for_its_own_copy_cut_or_paste() {
    let app = root().join("apple/tool/tests/list/cards");
    let linked = |menu: &str, button: &str, paste: &str| {
        let plan = contract::compile(&format!(
            r#"component App:
  state selected: string[] = []
  state keys = "Meta+C"
  state log = ""
  action act(e: ListActionEvent):
    log = e.keys.join(",")
  action receive(e: ClipboardEvent):
    log = e.text
  action touch:
    log = "touched"
  view:
    column:
      text log
      button "Other" press=touch{button}
      column id="actions" role="menu" popover="auto":
        button "Act" press=act{menu} popovertarget="actions" popovertargetaction="hide"
      list virtualized=true bind=selected contextPopover="actions"{paste} height=120:
        for key in ["A"] key=key:
          button key height=40
"#
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let mut sources = vec![];
        swift_link::select_opt_in_hosts(&plan, &app, false, false, false, &mut sources, &own)
            .unwrap();
        ["ListEdit", "ListClipboard"].map(|name| {
            (sources.iter()).any(|s| s.ends_with(format!("list-selection/{name}.swift")))
        })
    };
    let other = " aria-keyshortcuts=\"Meta+C Meta+X\"";
    for menu in ["", " aria-keyshortcuts=\"Meta+K Meta+Shift+X\""] {
        assert_eq!(linked(menu, other, ""), [false, false], "{menu}");
        assert_eq!(
            linked(menu, other, " paste=receive"),
            [false, true],
            "{menu}"
        );
    }
    for menu in [
        " aria-keyshortcuts=\"Meta+K Meta+C\"",
        " aria-keyshortcuts=\"Meta+X\"",
        " aria-keyshortcuts=keys",
    ] {
        assert_eq!(linked(menu, "", ""), [true, true], "{menu}");
    }
}

#[test]
fn only_pinned_lists_link_keyed_realization() {
    let field = r#"component App:
  view:
    list virtualized=true height=96:
      for row in range(100) key=row:
        input aria-label="Word" height=32
"#;
    for pinned in [false, true] {
        let source = if pinned {
            field.replace("virtualized=true", "virtualized=true keep-mounted=[50]")
        } else {
            field.to_owned()
        };
        let plan = contract::compile(&source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("exact_list_pins")), pinned);
        assert!(!args.iter().any(|a| a.contains("exact_list_selection")));
    }
}

#[test]
fn only_a_sideways_window_links_the_gap_index() {
    let app = root().join("apple/tool/tests/list/cards");
    for strip in [false, true] {
        let attrs = if strip {
            r#"display="flex" estimated-item-width=w gap=14"#
        } else {
            ""
        };
        let source = format!(
            r#"component App
  state w = 100
  view
    list virtualized=true height=(w * 1.3) {attrs}
      for i in range(2000) key=i
        text `${{i}}` width=w
"#
        );
        let plan = contract::compile(&source).unwrap();
        crate::admit::admit_ios_plan(&plan, &app, false).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("exact_list_strip")), strip);
    }
}

#[test]
fn vertical_grips_omit_the_strip_lookup() {
    use crate::build::swift_hooks::{owner_policy, SwiftHooks};
    for (attrs, strip) in [
        ("", false),
        (r#"display="flex" estimated-item-width=90"#, true),
    ] {
        let source = format!(
            r#"component App:
  state last = ""
  action moved(item: string, before: string?):
    last = item
  view:
    list id="clips" virtualized=true height=72 width=220 {attrs} reorderdrop=moved:
      for clip in ["A", "B"] key=clip:
        box width=90 height=72 reorderFor="clips" touch-action="none"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        assert_eq!(own.config.list_strip, strip);
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            owner: owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut links);
        assert!(links.contains(&format!("func reorderStrips() -> Bool {{ {strip} }}")));
    }
}

#[test]
fn a_world_refuses_a_strip_at_check_and_build() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.json"), r#"{"app":{"id":"dev.exact.rows","name":"Rows"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
    let plan = contract::compile(
        r#"component App
  view
    list virtualized=true display="flex" height=96 estimated-item-width=96
      for i in range(2000) key=i
        text `${i}` width=96
"#,
    )
    .unwrap();
    let mut selected = Selected::of(&BuildAction::Link);
    selected.set_worlds(true);
    let failure = selected
        .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
        .unwrap_err();
    let errors = crate::admit::admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    let refusal = errors
        .iter()
        .find(|e| e.key.as_deref() == Some("list.window-axis"))
        .unwrap();
    assert_eq!(refusal.message, failure.to_string());
}
