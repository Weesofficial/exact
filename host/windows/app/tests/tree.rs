//! The page as a screen reader gets it (LLP 1271.006).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    tree::{Action, Element, Kind, Tree, Watch},
    Display, Input,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state n = 0
  state name = "Ada"
  state gone = false
  action more:
    n = n + 1
  action edit(v: string):
    name = v
  action remove:
    gone = true
  view:
    scroll height=300 gap=8 align-items="start":
      h1 "People"
      text `Count ${n}` testId="count"
      button press=more testId="more":
        text "Add"
        text "one"
      button press=more disabled=true testId="off":
        text "Off"
      a href="/about" testId="about":
        text "About"
      input value=name input=edit aria-label="Name" testId="name"
      input value="Fixed" readonly=true aria-label="Code" testId="code"
      input type="password" aria-label="Secret" testId="secret"
      if !gone:
        button press=remove testId="remove":
          text "Remove"
      text "Decoration" aria-hidden=true
      ul:
        for i in range(30) key=i:
          li:
            text `Row ${i}`
            text "Moved" display="none"
            text "Mark" aria-hidden=true
            text:
              text "Old" display="none"
      button command="show-modal" commandfor="ask" testId="open":
        text "Ask"
      dialog id="ask" aria-label="Sure?":
        button command="close" commandfor="ask" testId="yes":
          text "Yes"
"##;

fn read(display: &mut Display<Standard>) -> Watch {
    let watch = display.targets().watch();
    assert!(watch.tree().items.is_empty());
    send(display, Input::Expose);
    watch
}

fn named<'a>(tree: &'a Tree, name: &str) -> &'a Element {
    let mut all = tree.items.iter().filter(|e| e.name == name);
    let found = all
        .next()
        .unwrap_or_else(|| panic!("no {name}: {:?}", outline(tree)));
    assert!(all.next().is_none(), "two of {name}");
    found
}

fn outline(tree: &Tree) -> Vec<(Kind, &str)> {
    let all = tree.items.iter();
    all.map(|e| (e.kind, e.name.as_str())).collect()
}

fn act(display: &mut Display<Standard>, watch: &Watch, name: &str, action: Action) {
    let id = named(&watch.tree(), name).id;
    let message = display.targets().act(id, action);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
}

#[test]
fn seeded_the_tree_names_what_the_frame_shows_and_nothing_else() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    let tree = watch.tree();
    let field = Kind::Field { secure: false };
    let secret = Kind::Field { secure: true };
    let outline = outline(&tree);
    let start = [
        (Kind::Heading(1), "People"),
        (Kind::Text, "Count 0"),
        (Kind::Button, "Add one"),
        (Kind::Button, "Off"),
        (Kind::Link, "About"),
        (field, "Name"),
        (field, "Code"),
        (secret, "Secret"),
        (Kind::Button, "Remove"),
        (Kind::List, ""),
        (Kind::Row, "Row 0"),
        (Kind::Text, "Row 0"),
    ];
    let page = outline.iter().position(|e| *e == start[0]).unwrap();
    assert_eq!(&outline[page..page + start.len()], &start, "{outline:?}");
    assert_eq!(outline.last(), Some(&(Kind::Button, "Ask")));
    let hidden = ["Decoration", "Moved", "Mark", "Old"];
    assert!(!outline.iter().any(|(_, name)| hidden.contains(name)));

    assert_eq!(named(&tree, "Name").value.as_deref(), Some("Ada"));
    assert_eq!(named(&tree, "Secret").value, None);
    assert!(!named(&tree, "Off").enabled && !named(&tree, "Off").focusable);
    for (name, id) in [("Add one", "more"), ("Name", "name")] {
        let at = named(&tree, name).bounds;
        assert_eq!([at.x, at.y, at.w, at.h], bounds(&display, id), "{name}");
    }
    // A row below the window stays in the list, with nothing to see.
    let row = tree.items.iter().rfind(|e| e.kind == Kind::Row).unwrap();
    assert!(row.bounds.is_empty());
    let list = &tree.items[row.parent.unwrap() as usize];
    assert_eq!((list.kind, list.children.len()), (Kind::List, 30));
}

#[test]
fn seeded_the_tree_follows_the_selected_tab() {
    let source = r#"routes nav:
  tab people "/"
  tab places "/places"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` position="absolute" inset=0 display="flex" flex-direction="column":
      row role="tablist" aria-label="Sections":
        for tab in nav.tabs key=tab.name:
          button tab.name role="tab" aria-controls=`panel-${tab.name}` aria-selected=(nav.tab == tab.name) press=pick(tab.name) testId=`tab-${tab.name}`
      column position="relative" flex=1:
        for tab in nav.tabs key=tab.name:
          column role="tabpanel" id=`panel-${tab.name}` position="absolute" inset=0:
            for entry in tab.stack key=entry.id:
              column navigationKey=`${entry.id}` position="absolute" inset=0:
                h1 `About ${entry.name}`
"#;
    let mut display = open(source);
    let watch = read(&mut display);
    let headings = |tree: &Tree| -> Vec<String> {
        let all = tree.items.iter();
        let headings = all.filter(|e| matches!(e.kind, Kind::Heading(_)));
        headings.map(|e| e.name.clone()).collect()
    };
    assert_eq!(headings(&watch.tree()), ["About people"]);
    click(&mut display, "tab-places");
    assert_eq!(headings(&watch.tree()), ["About places"]);
}

#[test]
fn seeded_a_client_can_complete_a_journey_without_the_pointer() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    act(&mut display, &watch, "Add one", Action::Press);
    named(&watch.tree(), "Count 1");
    act(&mut display, &watch, "Off", Action::Press);
    named(&watch.tree(), "Count 1");
    act(&mut display, &watch, "Name", Action::Focus);
    assert!(named(&watch.tree(), "Name").focused);
    act(&mut display, &watch, "Name", Action::Write("Grace".into()));
    assert_eq!(named(&watch.tree(), "Name").value.as_deref(), Some("Grace"));
    // The editor over the field shows the same text as the app's own write.
    let forms = display.forms();
    let shown = forms.active.unwrap().published;
    assert_eq!((shown.text.as_str(), shown.applied), ("Grace", 0));
    assert!(shown.serial > 0);
    act(&mut display, &watch, "Code", Action::Write("x".into()));
    let code = named(&watch.tree(), "Code").clone();
    assert!(code.read_only && !named(&watch.tree(), "Name").read_only);
    assert_eq!(code.value.as_deref(), Some("Fixed"));

    // The removed element's requests go nowhere, and its place is not reused.
    let removed = named(&watch.tree(), "Remove").id;
    act(&mut display, &watch, "Remove", Action::Press);
    assert!(watch.tree().at(removed).is_none());
    let message = display.targets().act(removed, Action::Press);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();

    act(&mut display, &watch, "Ask", Action::Show);
    let ask = named(&watch.tree(), "Ask").bounds;
    assert!(
        !ask.is_empty(),
        "{ask:?} {:?}",
        display.host.presented().unwrap().scrollers
    );
    act(&mut display, &watch, "Ask", Action::Press);
    let tree = watch.tree();
    assert_eq!(
        outline(&tree),
        [(Kind::Dialog, "Sure?"), (Kind::Button, "Yes")]
    );
    act(&mut display, &watch, "Yes", Action::Press);
    named(&watch.tree(), "People");
}

#[test]
fn seeded_no_reader_means_no_tree() {
    let mut display = open(PAGE);
    let places = |display: &Display<Standard>| display.host.presented().unwrap().places.len();
    assert_eq!(places(&display), 0);
    let watch = read(&mut display);
    assert!(places(&display) > 30);
    drop(watch);
    click(&mut display, "more");
    assert_eq!(places(&display), 0);
}
