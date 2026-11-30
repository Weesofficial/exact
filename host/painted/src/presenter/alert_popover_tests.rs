//! A non-modal popover follows HTML: opening it leaves the focus where it
//! was unless something inside it autofocuses, and the page stays live: a
//! press outside an auto popover closes it and reaches what it lands on, a
//! press on its invoker closes it, and a manual popover stays open. Modal
//! dialogs and alerts keep the inert page and move the focus in. (`role="dialog"`
//! keeps the popover off the menu-shaped surface, as `alert_input_tests` do.)
use super::*;
use exact_runner::Value;

const APP: &str = r#"component App
  state probes = 0
  state saves = 0
  action probe
    probes = probes + 1
  action save
    saves = saves + 1
  view
    column width="100%" height="100%"
      button "Probe" testId="probe" press=probe width=120 height=30
      button "Open" testId="open" popovertarget="menu" width=120 height=30
      column id="menu" testId="menu" popover="auto" role="dialog" width=200
        button "Save" testId="save" press=save height=30
        button "Other" testId="other" height=30
"#;

fn boot(source: &str) -> Presenter<()> {
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(source),
        (),
        (480., 400.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p.serve_overlays();
    p.frame();
    p
}

fn id(p: &Presenter<()>, name: &str) -> ViewId {
    let k = p.host.kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}

fn tap(p: &mut Presenter<()>, name: &str) {
    p.tap(id(p, name)).unwrap();
    p.run_commands(|| ());
    p.frame();
}

/// A person's click at the middle of `name`'s box.
fn click(p: &mut Presenter<()>, name: &str, at: f64) {
    let (x, y, w, h) = p.rect_of(id(p, name)).expect("drawn");
    let (x, y) = (x + w / 2., y + h / 2.);
    p.pointer_down(x, y, at).unwrap();
    p.pointer_up(x, y, at + 50.).unwrap();
    p.run_commands(|| ());
    p.frame();
}

fn count(p: &Presenter<()>, slot: &str) -> Option<Value> {
    p.host.runner().slot(slot).cloned()
}

#[test]
fn an_auto_popover_leaves_the_focus_on_its_invoker_and_a_tap_outside_reaches_the_page() {
    let mut p = boot(APP);
    tap(&mut p, "open");
    assert!(!p.alerts.is_empty(), "the popover is open");
    assert_eq!(
        p.focus,
        Some(id(&p, "open")),
        "the focus stays on the invoker"
    );
    tap(&mut p, "probe");
    assert!(p.alerts.is_empty(), "the tap outside light-dismisses it");
    assert_eq!(
        count(&p, "probes"),
        Some(Value::Number(1.)),
        "and presses the page"
    );
    assert_eq!(p.focus, Some(id(&p, "probe")));
}

#[test]
fn a_non_neutral_popover_keeps_only_its_authored_padding() {
    assert!(!crate::paint::look::neutral());
    for (padding, expected) in [
        ("", (0., 0., 0., 0.)),
        ("padding=0", (0., 0., 0., 0.)),
        ("padding-top=7 padding-left=0", (0., 7., 0., 0.)),
    ] {
        let mut p = boot(&APP.replace("width=200", &format!("width=200 {padding}")));
        tap(&mut p, "open");
        let k = p.host.kernel();
        assert_eq!(
            k.resolved_padding(k.node(id(&p, "menu")).unwrap().key),
            Some(expected)
        );
    }
}

#[test]
fn a_click_outside_an_auto_popover_closes_it_and_presses_what_it_lands_on() {
    let mut p = boot(APP);
    click(&mut p, "open", 0.);
    assert!(!p.alerts.is_empty());
    click(&mut p, "probe", 200.);
    assert!(p.alerts.is_empty());
    assert_eq!(count(&p, "probes"), Some(Value::Number(1.)));
}

#[test]
fn a_click_on_the_invoker_closes_its_open_popover_once() {
    let mut p = boot(APP);
    click(&mut p, "open", 0.);
    assert!(!p.alerts.is_empty());
    click(&mut p, "open", 200.);
    assert!(
        p.alerts.is_empty(),
        "the invoker's toggle closes it, not reopens it"
    );
    click(&mut p, "open", 400.);
    assert!(!p.alerts.is_empty());
}

#[test]
fn a_popover_focuses_what_autofocuses_inside_and_escape_returns_the_focus() {
    let mut p = boot(&APP.replace("testId=\"other\"", "testId=\"other\" autofocus=true"));
    tap(&mut p, "open");
    assert_eq!(p.focus, Some(id(&p, "other")));
    p.key_down("Escape", 300.);
    p.frame();
    assert!(p.alerts.is_empty());
    assert_eq!(p.focus, Some(id(&p, "open")));
}

#[test]
fn a_manual_popover_stays_open_under_a_live_page() {
    let mut p = boot(&APP.replace("popover=\"auto\"", "popover=\"manual\""));
    tap(&mut p, "open");
    assert_eq!(p.focus, Some(id(&p, "open")));
    tap(&mut p, "probe");
    assert!(
        !p.alerts.is_empty(),
        "a manual popover has no light dismiss"
    );
    assert_eq!(count(&p, "probes"), Some(Value::Number(1.)));
    assert_eq!(p.focus, Some(id(&p, "probe")));
    tap(&mut p, "save");
    assert_eq!(count(&p, "saves"), Some(Value::Number(1.)));
}

/// One test per kind: only the popover leaves the page live.
#[test]
fn each_kind_keeps_its_own_focus_and_inertness() {
    let dialog = APP
        .replace(
            "popovertarget=\"menu\"",
            "commandfor=\"menu\" command=\"show-modal\"",
        )
        .replace(
            "column id=\"menu\" testId=\"menu\" popover=\"auto\" role=\"dialog\"",
            "dialog id=\"menu\" testId=\"menu\"",
        );
    // An alert's rows are actions that close it and one cancel.
    let alert = dialog
        .replace(
            "dialog id=\"menu\"",
            "dialog role=\"alertdialog\" aria-label=\"Prompt\" id=\"menu\"",
        )
        .replace(
            "press=save",
            "press=save commandfor=\"menu\" command=\"close\"",
        )
        .replace(
            "testId=\"other\"",
            "testId=\"other\" commandfor=\"menu\" command=\"close\"",
        );
    for (kind, source, inert) in [
        ("popover", APP.to_owned(), false),
        ("dialog", dialog, true),
        ("alert", alert, true),
    ] {
        let mut p = boot(&source);
        tap(&mut p, "open");
        assert!(!p.alerts.is_empty(), "{kind}");
        let root = p.alert_root();
        let k = p.host.kernel();
        let inside = std::iter::successors(p.focus, |f| k.node(*f).and_then(|n| n.parent))
            .any(|f| Some(f) == root);
        assert_eq!(
            inside, inert,
            "{kind}: the focus moves in only for a modal box"
        );
        assert_eq!(p.alert_allows(id(&p, "probe")), !inert, "{kind}");
        let _ = p.tap(id(&p, "probe"));
        p.run_commands(|| ());
        p.frame();
        let pressed = if inert { 0. } else { 1. };
        assert_eq!(count(&p, "probes"), Some(Value::Number(pressed)), "{kind}");
    }
}

/// The page under a popover stays in the accessibility tree, with the
/// popover's own nodes; under a modal dialog the box is the whole tree.
#[test]
fn the_accessibility_tree_keeps_the_page_under_a_popover() {
    let mut p = boot(APP);
    tap(&mut p, "open");
    let views: Vec<ViewId> = p.access_tree().0.iter().map(|n| n.view).collect();
    for name in ["probe", "open", "save"] {
        assert!(views.contains(&id(&p, name)), "{name} in {views:?}");
    }
}

/// Structural reads see an open popover's subtree, as the web's do: the
/// presenter reports the box to the runner's top layer, and a closed one
/// is hidden again.
#[test]
fn reads_see_an_open_popovers_subtree() {
    let source = APP
        .replace("  state saves = 0", "  state saves = 0\n  state marked = []\n  action mark\n    marked = querySelectorAll(\"[data-mood~=\\\"accent\\\"]\")")
        .replace("testId=\"save\"", "testId=\"save\" id=\"save\" data-mood=\"accent\"");
    let mut p = boot(&source);
    let marked = |p: &mut Presenter<()>| {
        p.host.runner_mut().act("mark", vec![]).unwrap();
        p.host.runner().slot("marked").cloned()
    };
    assert_eq!(marked(&mut p), Some(Value::list(vec![])));
    tap(&mut p, "open");
    assert_eq!(marked(&mut p), Some(Value::list(vec![Value::str("save")])));
    p.key_down("Escape", 300.);
    p.frame();
    assert_eq!(marked(&mut p), Some(Value::list(vec![])));
}

/// What the runner's `frame()` reads for `name`.
fn read_frame(p: &mut Presenter<()>, name: &str) -> Option<Value> {
    p.host.runner_mut().act("measure", vec![]).unwrap();
    let _ = name;
    p.host.runner().slot("box").cloned()
}

const MEASURED: &str = "  state saves = 0\n  state box = []\n  action measure\n    box = [frame(\"menu\").x, frame(\"menu\").y, frame(\"menu\").width, frame(\"menu\").height]";

fn painted(p: &mut Presenter<()>, name: &str) -> Value {
    let (x, y, w, h) = p.rect_of(id(p, name)).expect("drawn");
    Value::list([x, y, w, h].map(|v| Value::Number(f64::from(v))).to_vec())
}

/// The popover's box the reads see follows its placement: after its
/// invoker moves, and once (not twice) through its own transform.
#[test]
fn reads_see_an_open_popovers_box_where_it_is_drawn() {
    let source = APP
        .replace("  state saves = 0", MEASURED)
        .replace(
            "testId=\"open\" popovertarget",
            "testId=\"open\" position=\"absolute\" right=20 top=100 popovertarget",
        )
        .replace(
            "role=\"dialog\" width=200",
            "role=\"dialog\" width=200 transform=\"translateX(10px)\"",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    let drawn = painted(&mut p, "menu");
    assert_eq!(read_frame(&mut p, "menu"), Some(drawn));
    assert!(p.resize(600., 400.).is_none());
    p.frame();
    let drawn = painted(&mut p, "menu");
    assert_eq!(
        read_frame(&mut p, "menu"),
        Some(drawn),
        "after the invoker moved"
    );
}

/// Any button that targets the open popover toggles it, not only the one
/// that opened it: its press is no light dismiss (HTML).
#[test]
fn a_second_invoker_closes_the_open_popover_once() {
    let source = APP.replace(
        "      button \"Probe\"",
        "      button \"Again\" testId=\"again\" popovertarget=\"menu\" width=120 height=30\n      button \"Probe\"",
    );
    let mut p = boot(&source);
    click(&mut p, "open", 0.);
    assert!(!p.alerts.is_empty());
    click(&mut p, "again", 200.);
    assert!(p.alerts.is_empty(), "the second invoker's toggle closes it");
}

/// The agent's tap on a page control the popover covers lands on the
/// popover, as a person's would: nothing under it is pressed.
#[test]
fn the_agents_tap_on_a_covered_page_control_presses_nothing() {
    let source = APP.replace(
        "      column id=\"menu\"",
        "      button \"Under\" testId=\"under\" press=probe position=\"absolute\" left=0 top=64 width=200 height=40\n      column id=\"menu\"",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    let menu = p.rect_of(id(&p, "menu")).unwrap();
    let under = p.rect_of(id(&p, "under")).unwrap();
    assert!(
        under.1 >= menu.1 && under.1 + under.3 <= menu.1 + menu.3,
        "{menu:?} covers {under:?}"
    );
    let _ = p.tap(id(&p, "under"));
    p.run_commands(|| ());
    p.frame();
    assert_eq!(count(&p, "probes"), Some(Value::Number(0.)));
    assert!(!p.alerts.is_empty(), "the press landed on the popover");
}

/// Tab goes from the invoker into its popover and from the popover's last
/// stop to what follows the invoker (HTML's popover focus scope).
#[test]
fn tab_enters_the_popover_after_its_invoker() {
    let source = APP.replace(
        "      column id=\"menu\"",
        "      button \"After\" testId=\"after\" width=120 height=30\n      column id=\"menu\"",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    for next in ["save", "other", "after"] {
        p.key_down("Tab", 0.);
        assert_eq!(p.focus, Some(id(&p, next)), "{next}");
    }
}

/// A `dialog` shown as a popover runs the dialog focusing steps: its first
/// stop takes the focus (HTML).
#[test]
fn a_dialog_popover_focuses_its_first_stop() {
    let source = APP.replace(
        "column id=\"menu\" testId=\"menu\" popover=\"auto\" role=\"dialog\"",
        "dialog id=\"menu\" testId=\"menu\" popover=\"auto\"",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert!(!p.alerts.is_empty());
    assert_eq!(p.focus, Some(id(&p, "save")));
}

/// A manual popover keeps no focus to give back: hidden with the focus
/// inside, the focus is not returned to its invoker (HTML).
#[test]
fn a_manual_popover_gives_no_focus_back() {
    let source = APP
        .replace("popover=\"auto\"", "popover=\"manual\"")
        .replace(
            "testId=\"other\"",
            "testId=\"other\" popovertarget=\"menu\" popovertargetaction=\"hide\" autofocus=true",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert_eq!(p.focus, Some(id(&p, "other")));
    tap(&mut p, "other");
    assert!(p.alerts.is_empty());
    assert_ne!(p.focus, Some(id(&p, "open")));
}

/// Back under a manual popover is the page's: nothing closes it, so the
/// app does not take Back with no route to go back to.
#[test]
fn back_under_a_manual_popover_is_the_pages() {
    let mut p = boot(&APP.replace("popover=\"auto\"", "popover=\"manual\""));
    tap(&mut p, "open");
    assert!(!p.system_back(0.), "nothing to go back to");
    assert!(!p.alerts.is_empty());
}

/// A page key the popover doesn't handle reaches the page's shortcuts.
#[test]
fn a_page_shortcut_works_under_a_popover() {
    let source = APP.replace(
        "testId=\"probe\" press=probe",
        "testId=\"probe\" press=probe aria-keyshortcuts=\"Alt+P\"",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    p.hardware_key("AltLeft", "Alt", true, false);
    p.hardware_key("KeyP", "p", true, false);
    p.hardware_key("KeyP", "p", false, false);
    p.hardware_key("AltLeft", "Alt", false, false);
    p.run_commands(|| ());
    assert_eq!(count(&p, "probes"), Some(Value::Number(1.)));
}

/// A long press on the live page under a manual popover opens its context
/// popover there.
#[test]
fn a_long_press_works_under_a_manual_popover() {
    let source = APP
        .replace("popover=\"auto\"", "popover=\"manual\"")
        .replace(
            "testId=\"probe\" press=probe",
            "testId=\"probe\" press=probe contextPopover=\"menu\"",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    let (x, y, ..) = p.rect_of(id(&p, "probe")).unwrap();
    assert!(p.long_press(x + 5., y + 5., 500.));
}

/// A wheel over a popover that doesn't scroll goes on to the page.
#[test]
fn a_wheel_over_a_popover_scrolls_the_page() {
    let source = APP
        .replace(
            "column width=\"100%\" height=\"100%\"",
            "column width=\"100%\"",
        )
        .replace(
            "        button \"Other\" testId=\"other\" height=30\n",
            "        button \"Other\" testId=\"other\" height=30\n      box height=2000\n",
        );
    let mut p = boot(&source);
    p.wheel_at(400., 300., 0., 100.);
    p.frame();
    assert_eq!(p.page().1, 100., "the page scrolls without a popover");
    p.wheel_at(400., 300., 0., -100.);
    p.frame();
    tap(&mut p, "open");
    let (x, y, w, h) = p.rect_of(id(&p, "menu")).unwrap();
    p.wheel_at(x + w / 2., y + h / 2., 0., 100.);
    p.frame();
    assert!(p.page().1 > 0., "the page scrolled: {:?}", p.page());
}

/// A popover authored inside a scroller is drawn in the top layer: the
/// scroller's clip does not drop it from the accessibility tree.
#[test]
fn a_popover_inside_a_scroller_stays_in_the_accessibility_tree() {
    let source = APP.replace(
        "      column id=\"menu\" testId=\"menu\"",
        "      scroll testId=\"clip\" height=10 width=40\n        box height=100\n        column id=\"menu\" testId=\"menu\"",
    )
    .replace("        button \"Save\"", "          button \"Save\"")
    .replace("        button \"Other\"", "          button \"Other\"");
    let mut p = boot(&source);
    tap(&mut p, "open");
    let save = id(&p, "save");
    let node = p.access_tree().0.into_iter().find(|n| n.view == save);
    assert!(
        node.is_some_and(|n| n.rect[2] > 0. && n.rect[3] > 0.),
        "save is in the tree with its box"
    );
}

/// The reads see the popover where it is drawn with a margin too: the
/// runner takes a block root's rectangle as its block, margins included.
#[test]
fn reads_see_a_popover_with_a_margin_where_it_is_drawn() {
    let source = APP.replace("  state saves = 0", MEASURED).replace(
        "role=\"dialog\" width=200",
        "role=\"dialog\" width=200 margin-left=20 margin-top=12",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    let drawn = painted(&mut p, "menu");
    assert_eq!(read_frame(&mut p, "menu"), Some(drawn));
}

/// A positive `tabindex` inside the popover orders it within the popover's
/// scope, which still follows its invoker (HTML's flattened order).
#[test]
fn a_positive_tabindex_stays_in_the_popovers_scope() {
    let source = APP
        .replace(
            "      column id=\"menu\"",
            "      button \"After\" testId=\"after\" width=120 height=30\n      column id=\"menu\"",
        )
        .replace("testId=\"other\"", "testId=\"other\" tabindex=1");
    let mut p = boot(&source);
    tap(&mut p, "open");
    for next in ["other", "save", "after"] {
        p.key_down("Tab", 0.);
        assert_eq!(p.focus, Some(id(&p, next)), "{next}");
    }
}

/// A popover whose page ancestor is scrolled out of view is still drawn in
/// the top layer, and in the accessibility tree.
#[test]
fn a_popover_under_an_offscreen_scroller_stays_in_the_accessibility_tree() {
    let source = APP
        .replace(
            "      column id=\"menu\" testId=\"menu\"",
            "      scroll testId=\"clip\" position=\"absolute\" top=900 height=10 width=40\n        box height=100\n        column id=\"menu\" testId=\"menu\"",
        )
        .replace("        button \"Save\"", "          button \"Save\"")
        .replace("        button \"Other\"", "          button \"Other\"");
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert!(p.rect_of(id(&p, "save")).is_some(), "drawn");
    let save = id(&p, "save");
    assert!(p.access_tree().0.iter().any(|n| n.view == save));
}

/// A `dialog` popover with nothing to focus inside takes the focus itself
/// (the dialog focusing steps' fallback).
#[test]
fn a_dialog_popover_with_no_stop_focuses_itself() {
    let source = APP
        .replace(
            "column id=\"menu\" testId=\"menu\" popover=\"auto\" role=\"dialog\"",
            "dialog id=\"menu\" testId=\"menu\" popover=\"auto\"",
        )
        .replace(
            "        button \"Save\" testId=\"save\" press=save height=30\n",
            "        text \"Only text\"\n",
        )
        .replace("        button \"Other\" testId=\"other\" height=30\n", "");
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert!(!p.alerts.is_empty());
    assert_eq!(p.focus, Some(id(&p, "menu")));
}

/// A button whose command targets the open popover but is no popover
/// command (`close`) is an ordinary press outside it: it light-dismisses.
#[test]
fn a_close_command_outside_light_dismisses_an_auto_popover() {
    let source = APP.replace(
        "      button \"Probe\"",
        "      button \"Shut\" testId=\"shut\" commandfor=\"menu\" command=\"close\" width=120 height=30\n      button \"Probe\"",
    );
    let mut p = boot(&source);
    click(&mut p, "open", 0.);
    assert!(!p.alerts.is_empty());
    click(&mut p, "shut", 200.);
    assert!(p.alerts.is_empty());
}

/// Escape under a manual popover is the page's: a page shortcut hears it.
#[test]
fn escape_under_a_manual_popover_reaches_the_page() {
    let source = APP
        .replace("popover=\"auto\"", "popover=\"manual\"")
        .replace(
            "testId=\"probe\" press=probe",
            "testId=\"probe\" press=probe aria-keyshortcuts=\"Escape\"",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    p.hardware_key("Escape", "Escape", true, false);
    p.hardware_key("Escape", "Escape", false, false);
    p.run_commands(|| ());
    assert_eq!(count(&p, "probes"), Some(Value::Number(1.)));
    assert!(!p.alerts.is_empty());
}

/// A popover opened with nothing focused does not take the page's keys:
/// they go to the page's root, not the popover's handlers.
#[test]
fn an_unfocused_popover_does_not_hear_the_pages_keys() {
    let source = APP
        .replace(
            "  state saves = 0",
            "  state saves = 0\n  state heard = 0\n  action hear(key: string)\n    heard = heard + 1",
        )
        .replace("role=\"dialog\" width=200", "role=\"dialog\" width=200 key=hear");
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert!(!p.alerts.is_empty());
    // As a programmatic opening with nothing focused leaves it.
    p.focus = None;
    p.key_down("x", 0.);
    assert_eq!(count(&p, "heard"), Some(Value::Number(0.)));
}

/// A press on a popover over a page scroller's track is the popover's: the
/// page's scrollbar under it takes nothing.
#[test]
fn a_page_scrollbar_under_a_popover_takes_no_press() {
    let source = APP
        .replace(
            "      button \"Probe\"",
            "      column testId=\"pane\" width=480 height=300 overflow-y=\"auto\"\n        box height=2000 flex-shrink=0\n      button \"Probe\"",
        )
        .replace("role=\"dialog\" width=200", "role=\"dialog\" width=200 height=200 left=\"280px\" top=\"40px\"");
    let mut p = boot(&source);
    p.set_scrollbars(false);
    tap(&mut p, "open");
    let pane = id(&p, "pane");
    let bar = *p
        .brush
        .scrollbars
        .bars
        .iter()
        .find(|b| b.id == pane && b.vertical)
        .unwrap();
    let menu = p.rect_of(id(&p, "menu")).unwrap();
    let (x, y) = (bar.track.0 + bar.track.2 / 2., menu.1 + menu.3 / 2.);
    assert!(
        x >= menu.0 && x < menu.0 + menu.2,
        "the popover covers the track at {x}"
    );
    p.pointer_down(x, y, 0.).unwrap();
    p.pointer_up(x, y, 1.).unwrap();
    p.frame();
    assert_eq!(p.scroll_of(pane), (0., 0.));
    assert!(!p.alerts.is_empty());
}

/// Tab from a focused node that is no stop (an autofocused `tabindex=-1`)
/// goes on from its place, inside the popover's scope.
#[test]
fn tab_from_a_focused_non_stop_goes_on_from_its_place() {
    let source = APP.replace(
        "testId=\"save\"",
        "testId=\"save\" autofocus=true tabindex=-1",
    );
    let mut p = boot(&source);
    tap(&mut p, "open");
    assert_eq!(p.focus, Some(id(&p, "save")));
    p.key_down("Tab", 0.);
    assert_eq!(p.focus, Some(id(&p, "other")));
}

#[test]
fn tab_from_a_focused_negative_index_control_uses_tree_order_within_its_scope() {
    let source = r#"component App
  view
    column width="100%" height="100%"
      button "Open" testId="open" commandfor="box" command="show-modal" height=30
      button "Outside" testId="outside" height=30
      dialog id="box" testId="box" width=200
        button "Before" testId="before" tabindex=1 height=30
        button "Middle" tabindex=-1 testId="middle" height=30
        button "After" testId="after" tabindex=2 height=30
"#;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for popover in [false, true] {
        let source = if popover {
            source
                .replace("command=\"show-modal\"", "command=\"show-popover\"")
                .replace(
                    "dialog id=\"box\"",
                    "column popover=\"auto\" role=\"dialog\" id=\"box\"",
                )
        } else {
            source.to_owned()
        };
        for position in ["between", "first", "last"] {
            let source = match position {
                "first" => source.replace(
                    "testId=\"before\" tabindex=1",
                    "testId=\"before\" tabindex=-1",
                ),
                "last" => source.replace(
                    "testId=\"after\" tabindex=2",
                    "testId=\"after\" tabindex=-1",
                ),
                _ => source.clone(),
            };
            let mut p = boot(&source);
            tap(&mut p, "open");
            for backward in [false, true] {
                assert_eq!(p.set_focus(Some(id(&p, "middle")), 0.), None);
                p.hold_modifier("ShiftLeft", backward);
                p.key_down("Tab", 0.);
                let next = match (position, popover, backward) {
                    ("first", true, true) => "open",
                    ("first", false, _) => "after",
                    ("last", true, false) => "outside",
                    ("last", false, _) => "before",
                    (_, _, true) => "before",
                    (_, _, false) => "after",
                };
                actual.push((popover, position, backward, p.focus()));
                expected.push((popover, position, backward, Some(id(&p, next))));
            }
        }
    }
    assert_eq!(actual, expected);
}

#[test]
fn tab_from_a_focused_negative_index_control_on_the_page_uses_the_popovers_invoker_slot() {
    let source = r#"component App
  view
    column width="100%" height="100%"
      button "Open" testId="open" popovertarget="menu" height=30
      button "Middle" testId="middle" tabindex=-1 height=30
      column id="menu" popover="auto" role="dialog" width=200
        button "Inside" testId="inside" tabindex=1 height=30
      button "After" testId="after" height=30
"#;
    let mut p = boot(source);
    tap(&mut p, "open");
    for (backward, expected) in [
        (false, ["after", "open", "inside"]),
        (true, ["inside", "open", "after"]),
    ] {
        assert_eq!(p.set_focus(Some(id(&p, "middle")), 0.), None);
        p.hold_modifier("ShiftLeft", backward);
        for next in expected {
            p.key_down("Tab", 0.);
            assert_eq!(p.focus(), Some(id(&p, next)), "backward={backward}: {next}");
        }
    }
}

#[test]
fn tab_from_a_focused_negative_index_control_in_an_unscoped_popover_uses_page_order() {
    let source = r#"component App
  action pop
    showPopover("menu")
  view
    column width="100%" height="100%"
      button "Before" testId="before" press=pop height=30
      column id="menu" popover="auto" role="dialog" width=200
        button "Middle" testId="middle" tabindex=-1 height=30
        button "Inside" testId="inside" tabindex=1 height=30
      button "After" testId="after" height=30
"#;
    let mut p = boot(source);
    tap(&mut p, "before");
    assert!(!p.alerts.is_empty());
    for (backward, expected) in [
        (false, ["inside", "before", "after"]),
        (true, ["before", "inside", "after"]),
    ] {
        assert_eq!(p.set_focus(Some(id(&p, "middle")), 0.), None);
        p.hold_modifier("ShiftLeft", backward);
        for next in expected {
            p.key_down("Tab", 0.);
            assert_eq!(p.focus(), Some(id(&p, next)), "backward={backward}: {next}");
        }
    }
}

#[test]
fn tab_from_a_focused_negative_index_control_wraps_to_stops_without_page_stops() {
    let source = r#"component App
  view
    column width="100%" height="100%"
      button "Open" testId="open" tabindex=-1 popovertarget="menu" height=30
      column id="menu" popover="auto" role="dialog" width=200
        button "Before" testId="before" tabindex=-1 height=30
        button "Middle" testId="middle" tabindex=-1 height=30
        button "After" testId="after" tabindex=-1 height=30
"#;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for stop in ["before", "after", "none"] {
        let source = source.replace(
            &format!("testId=\"{stop}\" tabindex=-1"),
            &format!("testId=\"{stop}\" tabindex=1"),
        );
        let mut p = boot(&source);
        tap(&mut p, "open");
        for backward in [false, true] {
            assert_eq!(p.set_focus(Some(id(&p, "middle")), 0.), None);
            p.hold_modifier("ShiftLeft", backward);
            for _ in 0..3 {
                p.key_down("Tab", 0.);
                actual.push((stop, backward, p.focus()));
                let next = if stop == "none" { "middle" } else { stop };
                expected.push((stop, backward, Some(id(&p, next))));
            }
        }
    }
    assert_eq!(actual, expected);
}

#[test]
fn tab_from_a_focused_negative_index_control_that_invokes_a_popover_enters_its_scope() {
    let source = r#"component App
  view
    column width="100%" height="100%"
      button "Open" testId="open" tabindex=-1 popovertarget="menu" height=30
      button "After" testId="after" height=30
      column id="menu" popover="auto" role="dialog" width=200
        button "Second" testId="second" tabindex=2 height=30
        button "First" testId="first" tabindex=1 height=30
"#;
    let mut p = boot(source);
    tap(&mut p, "open");
    for (backward, expected) in [
        (false, ["first", "second", "after", "first"]),
        (true, ["after", "second", "first", "after"]),
    ] {
        assert_eq!(p.set_focus(Some(id(&p, "open")), 0.), None);
        p.hold_modifier("ShiftLeft", backward);
        for next in expected {
            p.key_down("Tab", 0.);
            assert_eq!(p.focus(), Some(id(&p, next)), "backward={backward}: {next}");
        }
    }
}

#[test]
fn tab_from_a_focused_negative_index_control_keeps_the_surface_scope() {
    let source = r#"component App
  view
    column width="100%" height="100%"
      button "Open" testId="open" commandfor="box" command="show-modal" height=30
      button "Outside" testId="outside" height=30
      dialog id="box" testId="box" width=200
        button "Before" testId="before" height=30
        button "Middle" tabindex=-1 testId="middle" height=30
        button "After" testId="after" height=30
"#;
    for popover in [false, true] {
        let source = if popover {
            source
                .replace("command=\"show-modal\"", "command=\"show-popover\"")
                .replace(
                    "dialog id=\"box\"",
                    "column popover=\"auto\" role=\"dialog\" id=\"box\"",
                )
        } else {
            source.to_owned()
        };
        let mut p = boot(&source);
        tap(&mut p, "open");
        for backward in [false, true] {
            assert_eq!(p.set_focus(Some(id(&p, "middle")), 0.), None);
            p.hold_modifier("ShiftLeft", backward);
            let expected: &[&str] = match (popover, backward) {
                (false, false) => &["after", "before", "after"],
                (false, true) => &["before", "after", "before"],
                (true, false) => &["after", "outside", "open", "before", "after"],
                (true, true) => &["before", "open", "outside", "after", "before"],
            };
            for name in expected {
                p.key_down("Tab", 0.);
                assert_eq!(
                    p.focus(),
                    Some(id(&p, name)),
                    "popover={popover}, backward={backward}: {name}"
                );
            }
            p.hold_modifier("ShiftLeft", false);
        }
    }
}

/// An invoker that is no stop still owns its popover's scope: Shift+Tab
/// from the popover's first stop goes to what comes before the invoker.
#[test]
fn an_invoker_that_is_no_stop_keeps_its_popovers_scope() {
    let source = APP
        .replace(
            "      column id=\"menu\"",
            "      button \"After\" testId=\"after\" width=120 height=30\n      column id=\"menu\"",
        )
        .replace(
            "testId=\"open\" popovertarget",
            "testId=\"open\" tabindex=-1 popovertarget",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    p.focus = Some(id(&p, "save"));
    p.move_focus(true, 0.);
    assert_eq!(p.focus, Some(id(&p, "probe")));
}

/// A button that no longer targets the popover is an ordinary press
/// outside it, though it opened it.
#[test]
fn a_former_invoker_light_dismisses() {
    let source = APP
        .replace(
            "  state saves = 0",
            "  state saves = 0\n  state armed = true\n  action disarm\n    armed = false",
        )
        .replace(
            "popovertarget=\"menu\"",
            "popovertarget=(armed ? \"menu\" : \"\")",
        );
    let mut p = boot(&source);
    click(&mut p, "open", 0.);
    assert!(!p.alerts.is_empty());
    p.host.runner_mut().act("disarm", vec![]).unwrap();
    p.run_commands(|| ());
    p.frame();
    click(&mut p, "open", 200.);
    assert!(p.alerts.is_empty());
}

/// Whether the popover is manual is read as it is now, not as it opened.
#[test]
fn a_popover_turned_auto_hears_escape() {
    let source = APP
        .replace(
            "  state saves = 0",
            "  state saves = 0\n  state kind = \"manual\"\n  action auto\n    kind = \"auto\"",
        )
        .replace("popover=\"auto\"", "popover=kind");
    let mut p = boot(&source);
    tap(&mut p, "open");
    p.host.runner_mut().act("auto", vec![]).unwrap();
    p.run_commands(|| ());
    p.frame();
    p.key_down("Escape", 300.);
    p.frame();
    assert!(p.alerts.is_empty());
}

/// In the accessibility tree a popover is no child of the page's scroller.
#[test]
fn a_popover_is_no_child_of_the_page_scroller_in_the_accessibility_tree() {
    let source = APP
        .replace(
            "column width=\"100%\" height=\"100%\"",
            "column width=\"100%\"",
        )
        .replace(
            "        button \"Other\" testId=\"other\" height=30\n",
            "        button \"Other\" testId=\"other\" height=30\n      box height=2000\n",
        );
    let mut p = boot(&source);
    tap(&mut p, "open");
    let nodes = p.access_tree().0;
    let save = id(&p, "save");
    let mut at = nodes.iter().find(|n| n.view == save).expect("save").parent;
    while at != 0 {
        let n = nodes.iter().find(|n| n.id == at).unwrap();
        assert_ne!(n.view, 0, "the page scroller holds the popover");
        at = n.parent;
    }
}

/// A fragment's starting point inside a popover searches the popover's
/// scope, then leaves through its edge to the page's next stop (Shift: the
/// invoker), as HTML's search in tree order does from inside it.
#[test]
fn tab_from_a_fragment_in_a_popover_leaves_through_its_edge() {
    let source = r##"routes nav
  home "/"
component App
  action follow(url: string)
    nav = go(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          button "Open" testId="open" popovertarget="menu" height=30
          column id="menu" popover="auto" role="dialog" width=200
            link href="#end" testId="link"
              text "End"
            box id="end" testId="end" height=30
          button "After" testId="after" height=30
"##;
    let target_first = source.replace(
        "            link href=\"#end\" testId=\"link\"\n              text \"End\"\n            box id=\"end\" testId=\"end\" height=30\n",
        "            box id=\"end\" testId=\"end\" height=30\n            link href=\"#end\" testId=\"link\"\n              text \"End\"\n",
    );
    assert_ne!(target_first, source);
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (source, forward, backward) in [(source, "after", "link"), (&target_first, "link", "open")]
    {
        for (backward, next) in [(false, forward), (true, backward)] {
            let mut p = boot(source);
            tap(&mut p, "open");
            tap(&mut p, "link");
            p.run_commands(|| ());
            p.frame();
            assert!(!p.alerts.is_empty(), "the popover stays open");
            assert_eq!(
                (p.focus, p.focus_start),
                (None, Some(id(&p, "end"))),
                "the fragment is the starting point"
            );
            p.move_focus(backward, 0.);
            actual.push((backward, p.focus()));
            expected.push((backward, Some(id(&p, next))));
        }
    }
    assert_eq!(actual, expected);
}

/// The dialog focusing steps of a `dialog` popover choose the first stop
/// in its own order, wherever the page's focus was: on a button, or on an
/// inline control that is no stop.
#[test]
fn a_dialog_popover_shown_from_a_focused_page_control_focuses_its_first_stop() {
    let source = r#"component App
  action edit
    showPopover("box")
  view
    column width="100%" height="100%"
      button "Edit" testId="edit" press=edit height=30
      dialog id="box" popover="auto" width=200
        button "Later" testId="later" height=30
        button "Sooner" testId="sooner" tabindex=1 height=30
"#;
    let inline = source.replace(
        "      button \"Edit\" testId=\"edit\" press=edit height=30\n",
        "      text\n        text \"Edit\" testId=\"edit\" tabindex=-1 press=edit\n",
    );
    assert_ne!(inline, source);
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for source in [source, &inline] {
        let mut p = boot(source);
        assert_eq!(p.set_focus(Some(id(&p, "edit")), 0.), None);
        tap(&mut p, "edit");
        assert!(!p.alerts.is_empty());
        actual.push(p.focus());
        expected.push(Some(id(&p, "sooner")));
    }
    assert_eq!(actual, expected);
}

/// LLP 1035.001 D11: a modal dialog's `::backdrop` colour is what lies over the
/// page beneath it, in place of the scrim; `transparent` lays nothing.
#[test]
fn a_dialogs_backdrop_colour_replaces_the_scrim() {
    let source = |backdrop: &str| {
        format!(
            r##"component App
  view
    column width="100%" height="100%" background-color="#FFFFFF"
      button "Open" testId="open" commandfor="box" command="show-modal" width=120 height=30
      dialog id="box" testId="box" width=100 height=40
{backdrop}        text "Hi"
"##
        )
    };
    let page = |backdrop: &str| {
        let mut p = boot(&source(backdrop));
        tap(&mut p, "open");
        let c = p.frame().pixel(400, 380).unwrap();
        (c.red(), c.green(), c.blue())
    };
    let (r, g, b) = page("");
    assert!(r == g && g == b && r < 240, "the scrim: {r} {g} {b}");
    let (r, g, b) = page("        ::backdrop\n          background-color=\"#FF000080\"\n");
    assert!(
        r >= 254 && (126..=129).contains(&g) && g == b,
        "{r} {g} {b}"
    );
    let (r, g, b) = page("        ::backdrop\n          background-color=\"transparent\"\n");
    assert_eq!((r, g, b), (255, 255, 255));
}

#[test]
fn a_removed_popover_cannot_take_back_between_commit_and_layout() {
    let mut p = boot(
        r#"component App
  state shown = true
  action remove
    shown = false
  view
    column
      button "Remove" testId="remove" press=remove
      button "Open" testId="open" popovertarget="menu"
      if shown
        column id="menu" popover="auto" role="dialog"
          button "Save"
"#,
    );
    tap(&mut p, "open");
    let serial = p.back_layers().popover;
    assert_ne!(serial, 0);
    assert!(p
        .host
        .dispatch_at(id(&p, "remove"), Event::Press, 5.)
        .is_none());
    assert!(p.alert_root().is_none());
    assert!(!p.system_back(6.), "the shell takes Back");
    assert_eq!(p.dispatched_back(3, serial, 6.), -1);
    assert_eq!(p.back_layers().popover, 0);
}

#[test]
fn manual_popover_survives_other_popovers_selects_and_modal_dialogs() {
    let mut p = boot(
        r#"component App
  state picked = "a"
  action choose(v: string)
    picked = v
  action openModal
    showModal("dlg")
  action closeModal
    close("dlg")
  view
    column width=600 height=400
      button "Panel" testId="open-panel" popovertarget="panel"
      button "Panel2" testId="open-panel2" popovertarget="panel2"
      button "Other" testId="open-other" popovertarget="other"
      button "Modal" testId="open-modal" press=openModal
      column id="panel" testId="panel" popover="manual" width=200 height=80
        text "Stays" testId="stays"
        select value=picked change=choose testId="sel"
          option value="a" testId="opt-a" "Alpha"
          option value="b" testId="opt-b" "Beta"
      column id="panel2" testId="panel2" popover="manual" width=180 height=60
        text "Second"
      column id="other" testId="other" popover="auto" width=200 height=80
        text "Other"
      dialog id="dlg" testId="dlg" width=240 height=120
        button "Done" testId="done" press=closeModal
"#,
    );
    // Open manual panel, then auto popover: both remain open.
    tap(&mut p, "open-panel");
    let panel = id(&p, "panel");
    let panel2 = id(&p, "panel2");
    let other = id(&p, "other");
    let dlg = id(&p, "dlg");
    assert_eq!(p.alert_roots(), vec![panel]);

    tap(&mut p, "open-other");
    assert_eq!(
        p.alert_roots(),
        vec![panel, other],
        "opening auto keeps manual open"
    );

    // Escape closes only the auto popover, leaving the manual panel open.
    assert!(p.dismiss_surface(10.));
    assert_eq!(
        p.alert_roots(),
        vec![panel],
        "dismissing auto leaves manual open"
    );

    // Opening a second manual popover keeps both open; toggling the first closes only it.
    tap(&mut p, "open-panel2");
    assert_eq!(p.alert_roots(), vec![panel, panel2]);
    tap(&mut p, "open-panel2");
    assert_eq!(
        p.alert_roots(),
        vec![panel],
        "toggling second manual leaves first open"
    );

    // Opening a select inside the manual panel keeps the panel open; choosing closes only select.
    let _ = p.frame();
    tap(&mut p, "sel");
    assert!(p.shape_surface_open(), "select surface opened");
    assert_eq!(
        p.alert_roots(),
        vec![panel],
        "opening select keeps manual panel open"
    );
    tap(&mut p, "opt-b");
    assert!(!p.shape_surface_open(), "choosing option closes select");
    assert_eq!(
        p.alert_roots(),
        vec![panel],
        "closing select leaves manual panel open"
    );

    // Opening a modal dialog keeps manual panel behind it and restores it when modal closes.
    tap(&mut p, "open-modal");
    assert_eq!(p.alert_roots(), vec![panel, dlg]);
    assert!(p.alert_inert());
    tap(&mut p, "done");
    assert!(!p.alert_inert());
    assert_eq!(
        p.alert_roots(),
        vec![panel],
        "closing modal restores manual panel"
    );

    // Explicitly toggling the manual panel closes it.
    tap(&mut p, "open-panel");
    assert!(p.alert_roots().is_empty());
}
