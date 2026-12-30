use super::*;

#[test]
fn field_range_in_an_action() {
    for tag in ["textarea", "input"] {
        let source = format!(
            r#"component App:
  state draft = "😀猫B"
  action choose:
    focus("draft")
    setSelectionRange("draft", 2, 3)
  view:
    column:
      {tag} id="draft" bind=draft aria-label="Draft"
      button "Select word" press=choose
"#
        );
        assert_eq!(
            admit(&plan(&source), &App::default()).unwrap(),
            Runner::Standard
        );
        let answer = source.replace("2, 3)", "2, 3, then=selected)\n  action selected(outcome: string, start: number, end: number):\n    draft = outcome");
        let refusal = refused(&plan(&answer));
        assert!(
            refusal.contains("setSelectionRange") && refusal.contains("then="),
            "{refusal}"
        );
    }
}

#[test]
fn a_password_cannot_start_a_composition() {
    let field = plan(
        r#"component App:
  state count = 0
  action begin(value: string):
    count = count + 1
  view:
    input type="password" compositionstart=begin aria-label="Secret"
"#,
    );
    let message = refused(&field);
    assert!(
        message.contains("compositionstart") && message.contains("password"),
        "{message}"
    );
}

#[test]
fn a_range_needs_a_field() {
    let page = plan(
        r#"component App:
  action choose:
    setSelectionRange("draft", 2, 3)
  view:
    button "Select word" press=choose
"#,
    );
    let message = refused(&page);
    assert!(
        message.contains("setSelectionRange") && message.contains("input"),
        "{message}"
    );
}

#[test]
fn the_file_button_takes_filters_and_multiple_but_refuses_folders() {
    let input = |folder: bool| {
        view(&format!(
            r#"input type="file" accept=".csv" multiple webkitdirectory={folder} aria-label="Import""#
        ))
    };
    assert_eq!(
        admit(&input(false), &App::default()).unwrap(),
        Runner::Standard
    );
    let refusal = refused(&input(true));
    assert!(
        refusal.contains("webkitdirectory") && refusal.contains("multiple"),
        "{refusal}"
    );
}
