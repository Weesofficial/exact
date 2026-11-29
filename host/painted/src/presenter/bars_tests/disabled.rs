//! Disabled ancestors govern projected destinations as they govern in-page presses.
use super::*;
use crate::presenter::access::flag;

fn source(ancestor: &str) -> String {
    APP.replace(
        "  state said",
        "  state blocked = true\n  action toggle\n    blocked = !blocked\n  state said",
    )
    .replace(
        "      text said",
        "      button press=toggle testId=\"toggle\" display=\"none\" width=1 height=1\n      text said",
    )
    .replace(ancestor, &format!("{ancestor} disabled=blocked"))
}

// Deliver the fixture's state change even when its containing navigation root is disabled.
fn toggle(p: &mut Presenter<Nothing>) {
    let view = id(p, "toggle");
    let now = p.host.now();
    assert_eq!(
        p.host.dispatch_at(view, exact_runner::Event::Press, now),
        None
    );
    p.run_commands(|| Nothing);
}

fn enabled(p: &mut Presenter<Nothing>, name: &str, expected: bool) {
    let node = id(p, name);
    let tab = p
        .bar_plans()
        .1
        .unwrap()
        .tabs
        .iter()
        .find(|t| t.node == node)
        .unwrap();
    assert_eq!(tab.enabled, expected, "{name}: plan");
    let target = p
        .bars()
        .1
        .unwrap()
        .targets
        .iter()
        .find(|t| t.what == What::Tab(node))
        .copied()
        .unwrap();
    assert_eq!(target.enabled, expected, "{name}: target");
    assert_eq!(
        p.bar_stops().iter().any(|(id, _)| *id == node),
        expected,
        "{name}: focus stop"
    );
    let nodes = p.access_tree().0;
    let tab = nodes.iter().find(|n| n.view == node).unwrap();
    assert_eq!(
        tab.flags & flag::DISABLED != 0,
        !expected,
        "{name}: accessibility disabled"
    );
    assert_eq!(
        tab.flags & flag::CLICK != 0,
        expected,
        "{name}: accessibility click"
    );
}

#[test]
fn bottom_tabs_under_disabled_ancestors_are_disabled_and_do_not_select() {
    for ancestor in [
        "row role=\"tablist\"",
        "main navigationKey=`${top(nav).id}`",
    ] {
        let (mut p, _) = barred(&source(ancestor));
        for name in ["tab-home", "tab-other"] {
            enabled(&mut p, name, false);
        }
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert_eq!(top(&mut p).title, "Home");
        assert!(tap(&mut p, "tab-other")
            .unwrap_err()
            .contains("is disabled in the bottom bar"));
        assert_eq!(top(&mut p).title, "Home");
        toggle(&mut p);
        enabled(&mut p, "tab-other", true);
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert_eq!(top(&mut p).title, "Other");
        tap(&mut p, "tab-home").unwrap();
        toggle(&mut p);
        enabled(&mut p, "tab-other", false);
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert!(tap(&mut p, "tab-other").is_err());
        assert_eq!(top(&mut p).title, "Home");
    }
    for attr in ["disabled=true", "inert=true"] {
        let source = APP.replace(
            "testId=\"tab-other\"",
            &format!("testId=\"tab-other\" {attr}"),
        );
        let (mut p, _) = barred(&source);
        enabled(&mut p, "tab-home", true);
        enabled(&mut p, "tab-other", false);
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert!(tap(&mut p, "tab-other").is_err());
        assert_eq!(top(&mut p).title, "Home");
    }
}

#[test]
fn a_tv_remote_skips_disabled_bottom_destinations_and_selects_after_reenabling() {
    for ancestor in [
        "row role=\"tablist\"",
        "main navigationKey=`${top(nav).id}`",
    ] {
        let mut p = barred_tv(&source(ancestor));
        let tabs = [id(&p, "tab-home"), id(&p, "tab-other")];
        p.set_focus(Some(id(&p, "open-quiet")), 0.);
        remote(&mut p, "ArrowDown", "ArrowDown");
        assert!(!p.focus().is_some_and(|id| tabs.contains(&id)));
        p.set_focus(None, 0.);
        p.set_focus(Some(tabs[1]), 0.);
        remote(&mut p, "Select", "Enter");
        p.run_commands(|| Nothing);
        assert_eq!(top(&mut p).title, "Home");
        p.dismiss_surface(0.);
        toggle(&mut p);
        p.set_focus(Some(tabs[0]), 0.);
        remote(&mut p, "ArrowRight", "ArrowRight");
        assert_eq!(p.focus(), Some(tabs[1]));
        remote(&mut p, "Select", "Enter");
        p.run_commands(|| Nothing);
        assert_eq!(top(&mut p).title, "Other");
        p.set_focus(Some(tabs[0]), 0.);
        toggle(&mut p);
        enabled(&mut p, "tab-home", false);
        enabled(&mut p, "tab-other", false);
        remote(&mut p, "Select", "Enter");
        p.run_commands(|| Nothing);
        assert_eq!(top(&mut p).title, "Other");
        p.set_focus(None, 0.);
        remote(&mut p, "ArrowDown", "ArrowDown");
        assert!(!p.focus().is_some_and(|id| tabs.contains(&id)));
        p.set_focus(None, 0.);
        p.set_focus(Some(tabs[0]), 0.);
        remote(&mut p, "Select", "Enter");
        p.run_commands(|| Nothing);
        assert_eq!(top(&mut p).title, "Other");
    }
    let source = APP.replace("testId=\"tab-other\"", "testId=\"tab-other\" disabled=true");
    let mut p = barred_tv(&source);
    let other = id(&p, "tab-other");
    p.set_focus(Some(id(&p, "tab-home")), 0.);
    remote(&mut p, "ArrowRight", "ArrowRight");
    assert_ne!(p.focus(), Some(other));
    remote(&mut p, "Select", "Enter");
    p.run_commands(|| Nothing);
    assert_eq!(top(&mut p).title, "Home");
}
