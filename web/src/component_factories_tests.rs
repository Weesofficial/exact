use super::tests::extract_scripts;
use crate::{build_unmeasured, Build};
use std::path::Path;

#[test]
fn reused_component_preserves_conditional_length_units() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"name":"Quotes","app":{"id":"com.example.quotes","name":"Quotes"}}"#,
    )
    .unwrap();
    let source = r#"component App:
  state points = 12
  action enlarge:
    points = 20
  view:
    column:
      button "Enlarge" press=enlarge font-size="1.25rem"
      Quote(points=points)
      Quote(points=16)

component Quote(points: number):
  view:
    column:
      text "Headline" font-size=(points >= 16 ? "1.125rem" : "0.625rem")
      text "Spacing" letter-spacing=(points >= 16 ? "2px" : "0.1em")
      text "Gap" row-gap=(points >= 16 ? "1em" : "0.5rem")
      text "Left padding" padding-left=(points >= 16 ? "2rem" : "1rem")
      text "Three arms" font-size=(points >= 20 ? "1.25rem" : points >= 16 ? "0.9375rem" : "0.8125rem")
      text "Nested first arm" font-size=(points < 20 ? (points < 16 ? "0.8125rem" : "0.9375rem") : "1.25rem")
      text "Signed spacing" letter-spacing=(points >= 16 ? "-0.1em" : "-0.05em")
      text "Zero arm" letter-spacing=(points >= 16 ? "0" : "0.125rem")
      text "Zero last" letter-spacing=(points < 16 ? "0.125rem" : "0")
      text "Viewport height" font-size=(points >= 16 ? "3vh" : "2vh")
      text "Viewport units" font-size=(points >= 16 ? "2vw" : "1vw")
      text "Percentage padding" padding-left=(points>=16 ? "50%" : "10px")
      text "Character width" padding-left=(points >= 16 ? "2ch" : "1ch")
      text "Calculated size" font-size=(points >= 16 ? "calc(1rem + 4px)" : "calc(1rem - 4px)")
      text "Pixel sizes" font-size=(points >= 16 ? "14px" : "12px")
      text "Numeric" font-size=points
      text "Unitless" font-size=(points >= 16 ? "0" : "-0")
      text "Template" width=`${points}px`
      text "Percentage" width=`${points}%`
      text "Padding" padding-left=`${points}%`
"#;
    let publish = |source: &str, out: &Path| {
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        build_unmeasured(&Build {
            app: app.path().to_path_buf(),
            out: out.to_path_buf(),
            development: false,
            fragment: None,
        })
    };
    let out = app.path().join("dist");
    let result = publish(source, &out);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(
        html.contains(".e1{display:flex;box-sizing:border-box;font-size:1.25rem;appearance:auto;}")
    );
    let js = extract_scripts(&html);
    assert!(js.contains("function _c0("), "component factory");
    let style = |label: &str| {
        let before_text = js.split_once(&format!(r#"}},text:"{label}""#)).unwrap().0;
        before_text.rsplit_once("attrs:{style:").unwrap().1
    };
    let cases = [
        (
            "Headline",
            [
                "font-size:0.625rem;",
                "font-size:1.125rem;",
                "font-size:1.125rem;",
            ],
        ),
        (
            "Spacing",
            [
                "letter-spacing:0.1em;",
                "letter-spacing:2px;",
                "letter-spacing:2px;",
            ],
        ),
        ("Gap", ["row-gap:0.5rem;", "row-gap:1em;", "row-gap:1em;"]),
        (
            "Left padding",
            [
                "padding-left:1rem;",
                "padding-left:2rem;",
                "padding-left:2rem;",
            ],
        ),
        (
            "Three arms",
            [
                "font-size:0.8125rem;",
                "font-size:0.9375rem;",
                "font-size:1.25rem;",
            ],
        ),
        (
            "Nested first arm",
            [
                "font-size:0.8125rem;",
                "font-size:0.9375rem;",
                "font-size:1.25rem;",
            ],
        ),
        (
            "Signed spacing",
            [
                "letter-spacing:-0.05em;",
                "letter-spacing:-0.1em;",
                "letter-spacing:-0.1em;",
            ],
        ),
        (
            "Zero arm",
            [
                "letter-spacing:0.125rem;",
                "letter-spacing:0px;",
                "letter-spacing:0px;",
            ],
        ),
        (
            "Zero last",
            [
                "letter-spacing:0.125rem;",
                "letter-spacing:0px;",
                "letter-spacing:0px;",
            ],
        ),
        (
            "Viewport height",
            ["font-size:2vh;", "font-size:3vh;", "font-size:3vh;"],
        ),
        (
            "Viewport units",
            ["font-size:1vw;", "font-size:2vw;", "font-size:2vw;"],
        ),
        (
            "Percentage padding",
            [
                "padding-left:10px;",
                "padding-left:50%;",
                "padding-left:50%;",
            ],
        ),
        (
            "Character width",
            [
                "padding-left:8px;",
                "padding-left:16px;",
                "padding-left:16px;",
            ],
        ),
        (
            "Calculated size",
            [
                "font-size:calc(-4px + 1rem);",
                "font-size:calc(4px + 1rem);",
                "font-size:calc(4px + 1rem);",
            ],
        ),
        (
            "Pixel sizes",
            ["font-size:12px;", "font-size:14px;", "font-size:14px;"],
        ),
    ];
    let styles = cases.map(|(label, _)| format!("($p) => {}", style(label)));
    let output = std::process::Command::new("bun")
        .args(["-e", &format!(
            "const styles = [{}]; console.log(JSON.stringify(styles.map(style => [12, 16, 20].map(points => style([points])))));",
            styles.join(","),
        )])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: Vec<[String; 3]> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(actual.len(), cases.len());
    for ((label, expected), actual) in cases.into_iter().zip(actual) {
        assert_eq!(actual, expected, "{label} at 12, 16 and 20 points");
    }
    assert_eq!(
        style("Numeric"),
        "'font-size:'+(($p[0])===0?'0':($p[0])+'px')+';'"
    );
    assert_eq!(
        style("Unitless"),
        r#"'font-size:'+(((($p[0]>=16)?"0":"-0"))===0?'0':((($p[0]>=16)?"0":"-0"))+'px')+';'"#
    );
    assert_eq!(style("Template"), "('width:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid width');return v})($p[0])+'px;')");
    assert_eq!(style("Percentage"), "('width:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid width');return v})($p[0])+'%;')");
    assert_eq!(
        style("Padding"),
        r#"'padding-left:'+(((String($p[0])+"%"))===0?'0':((String($p[0])+"%"))+'px')+';'"#
    );

    let invalid = source.replace(
        r#"points >= 16 ? "1.125rem""#,
        "points >= 99 ? invalidLength()",
    ) + "\nfn invalidLength() -> string = \"1rem; color:red\"\n";
    let result = publish(&invalid, &app.path().join("invalid"));
    assert_ne!(result.exit_code, 0);
    assert!(
        result.findings.iter().any(|finding| {
            finding.id == "web.static-required" && finding.message.contains("style: FontSize")
        }),
        "{:?}",
        result.findings
    );
}

#[test]
fn a_derive_in_a_slot_fill_reads_the_callers_match_value() {
    let source = r#"type Item = { id: number, title: string }

component App:
  state feed = [Item(id=1, title="First"), Item(id=2, title="Second")]
  state pick = 1
  action switchItem:
    pick = 3 - pick
  view:
    main:
      button "Switch" press=switchItem
      Frame(testId="one"):
        text("One")
      match feed.find(i => i.id == pick):
        some(c):
          Frame(testId="two"):
            if c.title != "":
              Words(words=c.title)
        none:
          text("None")

component Frame(testId: string):
  slot
  view:
    column(testId=testId):
      children

component Words(words: string):
  view:
    text(words)
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    assert!(js.contains("function _c0("), "Frame must be shared");
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Switch', 'One', 'First']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['Switch', 'One', 'Second']);
"#,
    );
}

/// Children shown in a list row belong to that row: their nodes move with it, a component among
/// them keeps its own state, and they still read the state of the component that wrote them.
#[test]
fn children_shown_in_rows_keep_their_row() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  view:
    column:
      Card(name="A")
      Card(name="B")

component Card(name: string):
  state items = ["1", "2", "3"]
  state count = 0
  action flip:
    items = items.length == 3 ? ["3", "1"] : ["1", "2", "3"]
  action add:
    count = count + 1
  view:
    column:
      button "flip" press=flip
      button "add" press=add
      Outer(rows=items):
        Tally()
        for part in ["p", "q"] key=part:
          text `${name}${count}${part}`
      Outer(rows=["x"]):
        Tally()

component Outer(rows: string[]):
  slot
  view:
    column:
      Rows(rows=rows):
        children
      Rows(rows=["y"]):
        text "-"

component Rows(rows: string[]):
  slot
  view:
    column:
      for row in rows key=row:
        if row != "":
          text row
          children

component Tally:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button `${taps}` press=tap
"#;
    // An element around the children keeps the fields apart, but not the state of a component.
    let wrapped = source.replace(
        "          text row\n          children",
        "          column:\n            text row\n            children",
    );
    assert_ne!(source, wrapped);
    for source in [source, &wrapped] {
        let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
        assert!(js.contains("...($s?$s("), "Rows must be shared");
        run(
            &js,
            r#"
const assert = require('node:assert/strict');
const read = () => walk(root).join(' ');
const unique = node => {
  const keys = node.children.map(child => child.dataset.k).filter(Boolean);
  assert.equal(new Set(keys).size, keys.length, keys.join('\n'));
  node.children.forEach(unique);
};
const rest = 'y - x 0 y -';
const other = `flip add 1 0 B0p B0q 2 0 B0p B0q 3 0 B0p B0q ${rest}`;
assert.equal(read(), `flip add 1 0 A0p A0q 2 0 A0p A0q 3 0 A0p A0q ${rest} ${other}`);
unique(root);
const tally = buttons(root).slice(2, 5);
tally[2].onclick(ev());
buttons(root)[1].onclick(ev());
assert.equal(read(), `flip add 1 0 A1p A1q 2 0 A1p A1q 3 1 A1p A1q ${rest} ${other}`);
buttons(root)[0].onclick(ev());
assert.equal(read(), `flip add 3 1 A1p A1q 1 0 A1p A1q ${rest} ${other}`);
assert.ok(buttons(root)[2] === tally[2] && buttons(root)[3] === tally[0]);
unique(root);
"#,
        );
    }
}

/// Code in a list row of a component reads and writes the one state of that component.
#[test]
fn rows_share_the_state_of_their_component() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  view:
    column:
      Card()
      Card()

component Card:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      for row in ["1", "2"] key=row:
        button `${row}:${count}` press=add
      text `${count}`
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    assert!(js.contains("function _c0("), "Card must be shared");
    run(
        &js,
        r#"
const assert = require('node:assert/strict');
buttons(root)[1].onclick(ev());
assert.deepEqual(walk(root), ['1:1', '2:1', '1', '1:0', '2:0', '0']);
"#,
    );
}

/// An action that a component runs for its caller acts on the event of the component's
/// handler: bound to it or called by a local action, also through a second component.
#[test]
fn a_callers_action_cancels_the_event_in_a_component() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  state log = ""
  action cancel(name: string, by: number):
    log = `${log}${name}${by} `
    preventDefault()
    stopPropagation()
  action late:
    preventDefault()
  task once mount:
    after(100, late)
  view:
    column:
      text log
      Step(name="a", step=cancel("a"))
      Step(name="b", step=cancel("b"))

component Step:
  props:
    name: string
    step: action(number)
  action double(by: number):
    step(by * 2)
  view:
    column:
      Inner(name=name, run=step)
      Inner(name=name, run=double)

component Inner:
  props:
    name: string
    run: action(number)
  state taps = 0
  action tap:
    taps = taps + 1
    run(5)
  task once mount:
    after(50, tap)
  view:
    row:
      button appearance="none" press=run(3):
        text name
      button appearance="none" press=tap:
        text name
"#;
    let js = extract_scripts(&super::tests::component_page(CALLS, source));
    assert_eq!(js.matches("function _c").count(), 2);
    run(
        &js,
        r#"
const event = (calls) => ({ preventDefault: () => calls.push('prevent'), stopPropagation: () => calls.push('stop') });
for (const at of [4, 5, 6, 7]) {
  const calls = [];
  buttons(root)[at].onclick(event(calls));
  // A press never bubbles; the action adds its own two calls.
  if (calls.join() !== 'stop,prevent,stop') throw Error(`button ${at}: ${calls}`);
}
const log = () => walk(root)[0];
if (log() !== 'b3 b5 b6 b10 ') throw Error(log());
// A timer runs the same actions without an event.
advance(100);
if (log() !== 'b3 b5 b6 b10 a5 a10 b5 b10 ') throw Error(log());
"#,
    );
}

/// A shared component lets the keys through that its caller's action does not stop, as one
/// that is written in place does. Another use of it, whose action acts on no key, stops them.
#[test]
fn a_component_lets_the_keys_through_that_its_caller_does_not_stop() {
    let page = |uses: &str| {
        let source = format!(
            r#"component App:
  state last = ""
  action only(name: string):
    last = name
    if name == "Enter":
      stopPropagation()
  action note(name: string):
    last = name
  view:
    column:
      text last
{uses}
component Box:
  props:
    act: action(string)
  view:
    column tabindex=0 keydown=act:
      text "box"
"#
        );
        super::tests::component_page(CALLS, &source)
    };
    let [only, note] = ["only", "note"].map(|name| format!("      Box(act={name})\n"));
    for (uses, shared) in [(only.clone(), false), (only.repeat(2), true)] {
        let html = page(&uses);
        assert_eq!(html.contains("function _c0("), shared);
        let (before, _) = html.split_once(r#",event:["keydown""#).unwrap();
        let (_, handler) = before.rsplit_once("press:e=>{").unwrap();
        assert!(handler.starts_with("turn("), "{handler}");
        assert!(!html.contains("e?.stopPropagation();"));
    }
    let mixed = page(&(only + &note));
    assert_eq!(mixed.matches("(p0,e)=>{e?.stopPropagation();").count(), 1);
}

/// Neither a shared component nor one written in place takes an event that the commands
/// cannot act on, also when an input runs as a press.
#[test]
fn a_component_refuses_events_that_cannot_be_acted_on() {
    let page = |uses: usize, development: bool, field: &str| {
        let uses = "        Field(act=cancel)\n".repeat(uses);
        let source = format!(
            r#"routes nav:
  tab home "/"
  tab other "/other"
component App:
  state text = ""
  action cancel(name: string):
    text = name
    preventDefault()
  view:
    column navigationKey=top(nav).id:
      if top(nav).name == "home":
{uses}        text text
component Field:
  props:
    act: action(string)
  view:
    {field}
"#
        );
        crate::tests::build_app(CALLS, &source, development).1
    };
    let focus = "column tabindex=0 focus=act(\"box\"):\n      text \"box\"";
    let input = "input type=\"text\" aria-label=\"Name\" input=act";
    for field in [focus, input] {
        for (uses, development) in [(1, false), (2, false), (2, true)] {
            let result = page(uses, development, field);
            let messages: Vec<_> = result.findings.iter().map(|f| f.message.as_str()).collect();
            let refused = messages.iter().any(|m| m.contains("preventDefault needs"));
            assert!(refused, "{uses} {development} {field}: {messages:?}");
        }
    }
}

const CALLS: &str =
    r#"{"name":"calls","id":"com.example.calls","app":{"id":"com.example.calls","name":"calls"}}"#;
