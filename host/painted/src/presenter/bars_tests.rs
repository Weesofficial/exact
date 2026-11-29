//! A shell's bars (LLP 1115.001 D11): what each shows for Shelf's routes,
//! the room they take of the page, what a touch in one does, how a driver
//! addresses what they stand for, and a host with no such shell unchanged.
use super::look::{nav_height, top_height};
use super::*;
use crate::presenter::top::SurfacePainter;
use exact_kernel::HostCover;
use exact_runner::{DataError, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Shelf's data, as much as its screens read: a library of two books, no
/// works for a subject, no book for an ISBN, and the clock. The fixture below asks for none.
#[derive(Default)]
pub(in crate::presenter) struct Nothing;
impl DataSource for Nothing {
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        let book = |id: &str, title: &str| {
            let text = |s: &str| Value::str(s);
            Value::record(vec![
                text(id),
                text(title),
                text("Susanna Clarke"),
                Value::Number(272.0),
                Value::Number(120.0),
                text("reading"),
                Value::Number(0.0),
                text(""),
                Value::Number(0.0),
                text(""),
                text(""),
                Value::Number(0.0),
            ])
        };
        match name {
            "library" => Ok(Value::record(vec![
                Value::Bool(true),
                Value::list(vec![book("seed-1", "Piranesi"), book("seed-2", "Emma")]),
                Value::Number(12.0),
                Value::Number(0.0),
                Value::str("—"),
            ])),
            "subjectWorks" => Ok(Value::record(vec![
                Value::Bool(true),
                Value::str(""),
                Value::list(Vec::new()),
            ])),
            "bookByIsbn" => Ok(Value::record(vec![
                Value::str(""),
                Value::Bool(false),
                Value::str(""),
                Value::str(""),
                Value::Number(0.0),
            ])),
            "exactTime" => Ok(Value::record(vec![Value::Number(0.0)])),
            _ => Err(DataError::UnknownSource(name.into())),
        }
    }
}

/// Two tabs. Home: a level-1 heading, a button that opens a menu, and a
/// list taller than the screen. Detail, pushed: the Back control, a
/// heading, a text button. Bare, pushed: no header. Quiet, pushed: a header
/// its route says is no bar's. Other: a heading alone.
pub(in crate::presenter) const APP: &str = r#"routes nav
  tab home "/"
    detail "/detail"
    bare "/bare"
    quiet "/quiet"
  tab other "/other"
component App
  state said = "nothing"
  action pick(name: string)
    nav = select(nav, name)
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  action edit
    said = "edited"
  action share
    said = "shared"
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%" display="flex" flex-direction="column"
      column flex=1 min-height=0 position="relative"
        for t in nav.tabs key = t.name
          column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0
            for e in t.stack key = e.id
              if e.name == "home"
                column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0 display="flex" flex-direction="column"
                  header display="flex" padding="8px 16px" testId="home-header"
                    text "Home" role="heading" aria-level=1 flex=1 testId="home-title"
                    button popovertarget="more" aria-label="More" testId="more"
                      image "symbol:more"
                  scroll testId="list" flex=1 min-height=0
                    button press=open("/detail") testId="open" height=40
                      text "Open"
                    button press=open("/bare") testId="open-bare" height=40
                      text "Bare"
                    button press=open("/quiet") testId="open-quiet" height=40
                      text "Quiet"
                    column height=2000
                      text "Tall"
                  box testId="home-footer" position="absolute" bottom=0 left=0 right=0 height=40
              if e.name == "detail"
                column navigationKey=`${e.id}` testId="route-detail" position="absolute" inset=0 display="flex" flex-direction="column"
                  header display="flex" testId="detail-header"
                    button id="back" press=back testId="back"
                      image "symbol:back"
                    text "Detail" role="heading"
                    button press=edit testId="edit"
                      text "Edit"
                  text "Body" testId="body"
              if e.name == "bare"
                column navigationKey=`${e.id}` testId="route-bare" position="absolute" inset=0
                  text "No header here" testId="bare-body"
              if e.name == "quiet"
                column navigationKey=`${e.id}` navigationBar="none" testId="route-quiet" position="absolute" inset=0
                  header testId="quiet-header"
                    text "Quiet" role="heading" testId="quiet-title"
              if e.name == "other"
                column navigationKey=`${e.id}` testId="route-other" position="absolute" inset=0 display="flex" flex-direction="column"
                  header
                    text "Other" role="heading" aria-level=1
                  text "Other body" testId="other-body"
      row role="tablist" testId="tabs"
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home") testId="tab-home" flex=1
          image "symbol:home"
          text "Home"
        button role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other") testId="tab-other" flex=1
          image "symbol:star"
          text "Other"
      text said testId="said" display="none"
      column id="more" popover="auto" role="menu" aria-label="More"
        button press=share popovertarget="more" popovertargetaction="hide" testId="menu-share"
          text "Share"
"#;

const SHELF: &str = include_str!("../../../../apps/shelf/app.contract");

/// The CPU painter standing in for a shell's: it keeps each picture.
struct Pixels(Rc<RefCell<Vec<Pixmap>>>);
impl SurfacePainter for Pixels {
    fn record(
        &mut self,
        size: (f32, f32),
        scale: f32,
        paint: &mut dyn FnMut(&mut dyn Backend),
    ) -> Vec<u32> {
        let mut raster = crate::raster::Raster::transparent();
        raster.begin(size.0, size.1, scale);
        paint(&mut raster);
        let pixels = raster.finish().unwrap();
        let words = vec![pixels.width(), pixels.height()];
        self.0.borrow_mut().push(pixels);
        words
    }
}

/// A Pixel's window in points: a 52 status bar and a 24 gesture bar.
const WINDOW: Window = Window {
    size: (412.0, 916.0),
    bars: [52.0, 0.0, 24.0, 0.0],
    cutout: [0.0; 4],
    keyboard: [0.0; 4],
    gestures: [0.0; 4],
};

fn boot(source: &str) -> Presenter<Nothing> {
    let (p, error) = Presenter::boot_with(
        &crate::test_plan(source),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

/// A presenter whose shell shows bars, in a phone's window, and the
/// pictures it recorded.
pub(in crate::presenter) fn barred(source: &str) -> (Presenter<Nothing>, Rc<RefCell<Vec<Pixmap>>>) {
    let mut p = boot(source);
    let pictures = Rc::new(RefCell::new(Vec::new()));
    p.serve_requests();
    p.serve_windows(Box::new(Pixels(Rc::new(RefCell::new(Vec::new())))));
    assert_eq!(p.serve_bars(Box::new(Pixels(pictures.clone()))), None);
    assert_eq!(p.set_window(WINDOW), None);
    (p, pictures)
}

fn id(p: &Presenter<Nothing>, name: &str) -> ViewId {
    let kernel = p.host().kernel();
    let found = kernel.find_by_test_id(name);
    assert!(!found.is_empty(), "no node has the test id {name}");
    kernel.node_by_key(found[0]).unwrap().id
}

fn text(p: &Presenter<Nothing>, name: &str) -> String {
    let node = p.host().kernel().node(id(p, name)).unwrap();
    node.text_runs().iter().map(|r| &*r.text).collect()
}

pub(in crate::presenter) fn tap(p: &mut Presenter<Nothing>, name: &str) -> Result<String, String> {
    let view = id(p, name);
    let result = p.tap(view);
    p.run_commands(|| Nothing);
    result
}

/// A finger down and up in the middle of the bar's target that stands for
/// the node `name`, or for the Up arrow where `name` is `None`.
fn touch(p: &mut Presenter<Nothing>, which: i32, name: Option<&str>) {
    let node = name.map(|name| id(p, name));
    let (top, bottom) = p.bars();
    let bar = if which == TOP { top } else { bottom }.expect("the bar shows");
    let target = (bar.targets.iter())
        .find(|t| match (t.what, node) {
            (What::Up, None) => true,
            (What::Item(n) | What::Tab(n), Some(node)) => n == node,
            _ => false,
        })
        .expect("a target for the node");
    let (x, y, w, h) = target.rect;
    for action in [0, 1] {
        p.bar_event(which, action, x + w / 2.0, y + h / 2.0, 0.0);
    }
    p.run_commands(|| Nothing);
}

fn top(p: &mut Presenter<Nothing>) -> Top {
    p.bar_plans().0.cloned().expect("a top bar")
}

fn titles(buttons: &[Button]) -> Vec<(&str, Option<&str>)> {
    (buttons.iter())
        .map(|b| (b.title.as_str(), b.symbol.as_deref()))
        .collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn shelfs_library_is_a_top_app_bar_and_a_navigation_bar() {
    let (mut p, _) = barred(SHELF);
    let library = top(&mut p);
    assert_eq!(library.title, "Library");
    assert!(!library.up, "the first route of its stack has no Up arrow");
    assert_eq!(titles(&library.leading), []);
    assert_eq!(titles(&library.trailing), [("Add Book", Some("add"))]);
    let tabs = p.bar_plans().1.cloned().expect("a navigation bar");
    let said: Vec<_> = (tabs.tabs.iter())
        .map(|t| (t.label.as_str(), t.symbol.as_deref(), t.selected))
        .collect();
    assert_eq!(
        said,
        [
            ("Library", Some("book"), true),
            ("Discover", Some("sparkles"), false),
            ("Stats", Some("chart"), false),
        ]
    );
    // Where each is: the top bar under the status bar, 64 tall; the
    // navigation bar over the gesture bar, 80 tall; both the window's width.
    let (above, below) = p.bars();
    let below = below.unwrap();
    assert_eq!(above.unwrap().frame, [0.0, 0.0, 412.0, 52.0 + 64.0]);
    assert_eq!(below.frame, [0.0, 916.0 - 104.0, 412.0, 80.0 + 24.0]);
    // Its destinations share what 8 between each leaves, as Compose's row
    // spaces its items; a touch in a gap is the nearer one's.
    let cells: Vec<_> = (below.targets.iter())
        .map(|t| (t.rect.0, t.rect.2))
        .collect();
    assert_eq!(cells, [(0.0, 136.0), (136.0, 140.0), (276.0, 136.0)]);
    // Out of the page: the heading, the button and the tablist take no box.
    // The search field stays, under the bar; the list ends at the
    // navigation bar. The page is the window less the system's bars.
    assert_eq!(p.viewport(), (412.0, 916.0 - 52.0 - 24.0));
    for gone in ["add-book", "tabs", "tab-library"] {
        let view = id(&p, gone);
        assert_eq!(p.rect_of(view), None, "{gone} is in a bar");
    }
    let search = id(&p, "search");
    let field = p.rect_of(search).expect("the search field is in the page");
    assert!(near(field.1, 64.0 + 8.0), "under the bar: {field:?}");
    let list = id(&p, "library-list");
    let list = p.rect_of(list).unwrap();
    assert!(near(list.1 + list.3, 840.0 - 80.0), "{list:?}");
}

#[test]
fn shelfs_add_form_and_its_other_tabs() {
    let (mut p, _) = barred(SHELF);
    // The add form, presented, is a sheet (`stage.rs`): its header projects
    // inside the sheet (LLP 1156.008.001 B5), and the library's bar stays under the scrim.
    assert!(tap(&mut p, "add-book").unwrap().contains("\"bar\":\"top\""));
    let open = p.host().now() + 1000.;
    p.tick(open);
    let _ = p.frame();
    assert!(p.top_sheet().is_some());
    assert_eq!(top(&mut p).title, "Library");
    let kernel = p.host().kernel();
    let form = kernel.find_by_id("add-form")[0];
    let form = kernel.node_by_key(form).unwrap().id;
    let form = p.rect_of(form).unwrap();
    let (_, sheet) = p.top_sheet().unwrap();
    assert!(
        form.1 > sheet.1 + SHEET_HANDLE,
        "the form is in the sheet: {form:?}"
    );
    tap(&mut p, "add-cancel").unwrap();
    assert!(p.top_sheet().is_none());
    assert_eq!(top(&mut p).title, "Library");
    // Stats and Discover, each chosen in the navigation bar.
    touch(&mut p, BOTTOM, Some("tab-stats"));
    assert_eq!(top(&mut p).title, "Stats");
    let tabs = p.bar_plans().1.cloned().unwrap();
    let selected: Vec<_> = tabs.tabs.iter().map(|t| t.selected).collect();
    assert_eq!(selected, [false, false, true]);
    assert!(tap(&mut p, "tab-discover")
        .unwrap()
        .contains("\"bar\":\"bottom\""));
    assert_eq!(top(&mut p).title, "Discover");
    assert_eq!(titles(&top(&mut p).trailing), []);
}

/// An absolutely positioned footer over a route whose last child is its
/// scroller rests on the navigation bar, not under it, as the scroller ends
/// there (the kernel moves an absolute child's insets past its parent's
/// cover; Linux insets no scroller, so the route keeps its padding).
#[test]
fn an_absolute_footer_over_the_routes_scroller_rests_on_the_navigation_bar() {
    let (mut p, _) = barred(APP);
    // The bar's top in the page's points, below the status bar's 52.
    let bar = p.bars().1.expect("the navigation bar shows").frame;
    let top = bar[1] - WINDOW.bars[0];
    let (footer, list) = (id(&p, "home-footer"), id(&p, "list"));
    let footer = p.rect_of(footer).unwrap();
    let list = p.rect_of(list).unwrap();
    assert!(
        near(footer.1 + footer.3, top),
        "the footer rests on the bar: {footer:?} over {bar:?}"
    );
    assert!(
        near(list.1 + list.3, top),
        "the scroller ends at the bar: {list:?} over {bar:?}"
    );
}

#[test]
fn a_pushed_route_has_the_up_arrow_which_goes_back() {
    let (mut p, _) = barred(APP);
    assert_eq!(top(&mut p).title, "Home");
    assert_eq!(titles(&top(&mut p).trailing), [("More", Some("more"))]);
    tap(&mut p, "open").unwrap();
    let detail = top(&mut p);
    assert_eq!(detail.title, "Detail");
    assert!(detail.up, "pushed: the Up arrow");
    // The Back control is the arrow's, not an item; Edit is a text button.
    assert_eq!(titles(&detail.leading), []);
    assert_eq!(titles(&detail.trailing), [("Edit", None)]);
    touch(&mut p, TOP, Some("edit"));
    assert_eq!(text(&p, "said"), "edited");
    // The arrow goes Back through its order: the route's authored control.
    touch(&mut p, TOP, None);
    assert_eq!(top(&mut p).title, "Home");
    // A driver names the Back control, which the arrow stands for.
    tap(&mut p, "open").unwrap();
    assert!(tap(&mut p, "back").unwrap().contains("\"bar\":\"top\""));
    assert_eq!(top(&mut p).title, "Home");
    // System Back does the same.
    tap(&mut p, "open").unwrap();
    assert!(p.back_goes());
    assert!(p.system_back(0.0));
    assert_eq!(top(&mut p).title, "Home");
}

#[test]
fn a_modal_route_blocks_the_shell_tab_bar_until_dismissed() {
    // A popover is a sheet here (LLP 1123 D7)
    for presentation in ["modal", "fullscreen", "push", "popover"] {
        let anchor = if presentation == "popover" {
            " navigationPopoverAnchor=\"open\""
        } else {
            ""
        };
        let source = APP.replace(
            "testId=\"route-detail\"",
            &format!("testId=\"route-detail\" navigationPresentation=\"{presentation}\"{anchor}"),
        );
        let (mut p, _) = barred(&source);
        tap(&mut p, "open").unwrap();
        touch(&mut p, BOTTOM, Some("tab-other"));
        let modal = presentation != "push";
        // Under a sheet the bar is the page's, under its scrim.
        let title = match presentation {
            "modal" | "popover" => "Home",
            "fullscreen" => "Detail",
            _ => "Other",
        };
        assert_eq!(top(&mut p).title, title);
        if !modal {
            touch(&mut p, BOTTOM, Some("tab-home"));
        } else {
            assert!(tap(&mut p, "tab-other").is_err());
            assert!(p
                .bar_stops()
                .iter()
                .all(|(node, _)| *node != id(&p, "tab-other")));
        }
        assert!(p.system_back(0.));
        assert_eq!(top(&mut p).title, "Home");
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert_eq!(top(&mut p).title, "Other");
    }
}

#[test]
fn a_route_with_no_header_or_that_says_no_bar_has_none() {
    let (mut p, _) = barred(APP);
    // Pushed with no header: no bar. Android's Back is the system's.
    tap(&mut p, "open-bare").unwrap();
    assert!(p.bar_plans().0.is_none());
    let body = id(&p, "bare-body");
    let body = p.rect_of(body).unwrap();
    assert!(near(body.1, 0.0), "nothing is taken of its top: {body:?}");
    assert!(p.bar_plans().1.is_some(), "the navigation bar stays");
    assert!(p.system_back(0.0));
    // `navigationBar="none"`: its header paints in the page, as written.
    tap(&mut p, "open-quiet").unwrap();
    assert!(p.bar_plans().0.is_none());
    let title = id(&p, "quiet-title");
    assert!(p.rect_of(title).is_some(), "its header is the page's");
}

/// `appearance="none"` written on a header or the root's tablist keeps the
/// author's bar (LLP 1075.003 §9.10, #393): no Material bar is made of
/// either, and both paint in the page.
#[test]
fn a_header_or_tablist_that_writes_appearance_none_stays_the_pages() {
    let source = APP
        .replace(
            r#"header display="flex" padding="8px 16px" testId="home-header""#,
            r#"header display="flex" padding="8px 16px" testId="home-header" appearance="none""#,
        )
        .replace(
            r#"row role="tablist" testId="tabs""#,
            r#"row role="tablist" testId="tabs" appearance="none""#,
        );
    assert_ne!(source, APP);
    let (mut p, _) = barred(&source);
    assert!(p.bar_plans().0.is_none(), "no top app bar");
    assert!(p.bar_plans().1.is_none(), "no navigation bar");
    for name in ["home-title", "tabs", "tab-home"] {
        let view = id(&p, name);
        assert!(p.rect_of(view).is_some(), "{name} paints in the page");
    }
}

#[test]
fn a_bottom_bar_hides_its_sidebar_footer_and_returns_it_to_the_page() {
    let source = r#"component App
  state page = "home"
  state own = false
  state hidden = false
  action pick(name: string)
    page = name
  action hide
    hidden = !hidden
  action toggle
    own = !own
  view
    main navigationKey=page navigationBack="back" display="flex" flex-direction="column" width="100%" height="100%"
      column role="tabpanel" id="home-panel"
        column navigationKey="home"
          button testId="toggle" press=toggle
            text "Change bars"
          button testId="hide" press=hide
            text "Show or hide tabs"
      column role="tabpanel" id="other-panel"
        column navigationKey="other"
          header
            button id="back" press=pick("home")
              text "Back"
            text "Other" role="heading"
      nav
        row role="tablist" display=(hidden ? "none" : "flex") appearance=(own ? "none" : "auto")
          button role="tab" aria-controls="home-panel" aria-selected=(page == "home") press=pick("home")
            text "Home"
          button role="tab" aria-controls="other-panel" aria-selected=(page == "other") press=pick("other")
            text "Other"
        footer
          button press=toggle testId="account"
            text "Account"
"#;
    let (mut p, _) = barred(source);
    let account = id(&p, "account");
    assert!(p.bar_plans().1.is_some());
    assert!(
        p.rect_of(account).is_none(),
        "the sidebar footer has no box above a bottom bar"
    );
    assert!(
        p.tap(account).is_err(),
        "the hidden footer cannot be pressed"
    );
    tap(&mut p, "hide").unwrap();
    assert!(p.bar_plans().1.is_none());
    assert!(p.rect_of(account).is_none());
    tap(&mut p, "hide").unwrap();
    tap(&mut p, "toggle").unwrap();
    assert!(p.bar_plans().1.is_none());
    assert!(p.rect_of(account).is_some());
    tap(&mut p, "account").unwrap();
    assert!(p.bar_plans().1.is_some());
    assert!(p.rect_of(account).is_none());

    for source in [
        source.replace(
            "        footer",
            "        footer position=\"absolute\" top=100",
        ),
        source.replace(
            "      nav\n",
            "      nav display=\"flex\" flex-direction=\"row\"\n",
        ),
    ] {
        let (mut p, _) = barred(&source);
        assert!(p.bar_plans().1.is_some());
        let account = id(&p, "account");
        assert!(
            p.rect_of(account).is_some(),
            "an explicitly placed footer stays in the page"
        );
    }
}

#[test]
fn a_touch_lights_its_target_and_the_shell_is_told_each_change_once() {
    let (mut p, pictures) = barred(APP);
    let words = p.reader_bars(2.0).expect("the bars are told");
    // A count, then for each bar which it is, its frame in pixels, and its
    // stream (the test's painter writes two words).
    assert_eq!(words[0], 2);
    assert_eq!(&words[1..6], &[TOP, 0, 0, 824, 232]);
    assert_eq!(words[6], 2);
    assert_eq!(&words[9..14], &[BOTTOM, 0, 1624, 824, 208]);
    assert_eq!(words.len(), 17);
    assert_eq!(p.reader_bars(2.0), None, "told once");
    // A finger down on a destination lights it; lifting chooses it.
    let other = id(&p, "tab-other");
    let (_, bottom) = p.bars();
    let target = bottom.unwrap().targets[1];
    assert_eq!(target.what, What::Tab(other));
    let (x, y, w, h) = target.rect;
    let before = pictures.borrow().len();
    p.bar_event(BOTTOM, 0, x + w / 2.0, y + h / 2.0, 0.0);
    assert!(p.reader_bars(2.0).is_some(), "lit");
    assert_eq!(pictures.borrow().len(), before + 2);
    // A finger that leaves its target lets go of it, and chooses nothing.
    p.bar_event(BOTTOM, 2, 10.0, 10.0, 0.0);
    p.bar_event(BOTTOM, 1, 10.0, 10.0, 0.0);
    p.run_commands(|| Nothing);
    assert_eq!(top(&mut p).title, "Home");
    assert!(p.reader_bars(2.0).is_some(), "unlit");
    touch(&mut p, BOTTOM, Some("tab-other"));
    assert_eq!(top(&mut p).title, "Other");
    // A reader made again is told its bars anew.
    assert!(p.reader_bars(2.0).is_some());
    assert_eq!(p.reader_bars(2.0), None);
    p.bars_reset();
    assert!(p.reader_bars(2.0).is_some());
}

/// The colour in the middle of the status bar's area of the last top bar.
fn bar_colour(pictures: &Rc<RefCell<Vec<Pixmap>>>) -> [u8; 4] {
    let all = pictures.borrow();
    let top = (all.iter().rev())
        .find(|p| p.height() == 116)
        .expect("a top bar was painted");
    let c = top.pixel(206, 20).unwrap();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

#[path = "bars_tests/disabled.rs"]
mod disabled;
#[path = "bars_tests/insets.rs"]
mod insets;
#[path = "bars_tests/links.rs"]
mod links;
#[path = "bars_tests/scheme.rs"]
mod scheme;
#[path = "bars_tests/scroll.rs"]
mod scroll;
#[path = "bars_tests/subtitle.rs"]
mod subtitle;

#[test]
fn the_top_bar_takes_its_on_scroll_colour_and_a_retapped_tab_scrolls_to_the_top() {
    let (mut p, pictures) = barred(APP);
    // The dark scheme: with no device palette told, the table's light pair
    // has one white for both colours.
    p.set_system_scheme(true);
    p.reader_bars(1.0).unwrap();
    let rest = bar_colour(&pictures);
    assert!(!top(&mut p).scrolled);
    let list = id(&p, "list");
    assert_eq!(p.scroll_to(list, (0.0, 300.0)), Some((0.0, 300.0)));
    assert!(top(&mut p).scrolled);
    p.reader_bars(1.0).expect("told its new colour");
    let scrolled = bar_colour(&pictures);
    // Sampled in the status bar's area, which is the bar's own colour.
    assert_ne!(rest, scrolled, "surface, then surfaceContainer");
    assert_eq!(p.scroll_of(list), (0.0, 300.0));
    // The selected destination tapped again, its stack at its root: to the top.
    touch(&mut p, BOTTOM, Some("tab-home"));
    assert_eq!(p.scroll_of(list), (0.0, 0.0));
    assert!(!top(&mut p).scrolled);
    p.reader_bars(1.0).unwrap();
    assert_eq!(bar_colour(&pictures), rest);
    // Above its root the tap is the app's own (it selects the tab): the
    // list beneath keeps its place.
    tap(&mut p, "open").unwrap();
    p.scroll_to(list, (0.0, 300.0));
    touch(&mut p, BOTTOM, Some("tab-home"));
    assert_eq!(p.scroll_of(list), (0.0, 300.0));
}

/// Material's destination tapped again returns its list to the top as a
/// scroll the person sees, as Compose's `animateScrollToItem(0)` does: a
/// glide on the display's clock, not a cut.
#[test]
fn a_retapped_tab_glides_its_list_to_the_top_on_the_displays_clock() {
    let (mut p, _) = barred(APP);
    let wall = Rc::new(Cell::new(0.0));
    let read = wall.clone();
    p.set_live_clock(Some(Rc::new(move || read.get())));
    let list = id(&p, "list");
    p.scroll_to(list, (0.0, 300.0));
    touch(&mut p, BOTTOM, Some("tab-home"));
    assert_eq!(
        p.scroll_of(list),
        (0.0, 300.0),
        "it starts from where the list was"
    );
    assert!(p.needs_animation_frame());
    for at in [100.0, 150.0] {
        wall.set(at);
        p.tick(at);
        let y = p.scroll_of(list).1;
        assert!(y > 0.0 && y < 300.0, "{at}: {y}");
    }
    wall.set(320.0);
    p.tick(320.0);
    assert_eq!(p.scroll_of(list), (0.0, 0.0));
}

#[test]
fn a_keyboard_covers_the_navigation_bar_and_the_page_ends_at_the_keyboard() {
    let (mut p, _) = barred(APP);
    let list = id(&p, "list");
    let at_rest = p.rect_of(list).unwrap();
    assert!(near(at_rest.1 + at_rest.3, 840.0 - 80.0), "{at_rest:?}");
    let mut window = WINDOW;
    window.keyboard = [0.0, 0.0, 320.0, 0.0];
    assert_eq!(p.set_window(window), None);
    // The page ends at the keyboard's top; the navigation bar stays where
    // it was, under the keyboard, and takes nothing of the page.
    assert_eq!(p.viewport(), (412.0, 916.0 - 52.0 - 320.0));
    let (_, bottom) = p.bars();
    assert_eq!(bottom.unwrap().frame, [0.0, 812.0, 412.0, 104.0]);
    let list = p.rect_of(list).unwrap();
    assert!(near(list.1 + list.3, 544.0), "{list:?}");
    assert!(near(list.1, 64.0), "the top bar's room stands: {list:?}");
}

#[test]
fn the_largest_font_scale_clips_neither_bar() {
    let (mut p, _) = barred(APP);
    let device = Device {
        night: false,
        font_scale: 2.0,
        orientation: None,
        screen_reader: exact_runner::ScreenReader::Unknown,
        locale: "en-US".into(),
        rtl: false,
        hour24: false,
        reduced_motion: false,
        bold_text: false,
        high_contrast: false,
        touch: true,
        tv: false,
        touch_slop: 8.0,
        dates: String::new(),
        format_locale: String::new(),
    };
    assert_eq!(p.set_device(&device), None);
    assert_eq!(p.fit_window(), None);
    assert_eq!(nav_height(2.0), 80.0, "Material's 80 holds a doubled label");
    assert!(nav_height(3.0) > 80.0, "and grows past it");
    let (above, below) = p.bars();
    assert_eq!(above.unwrap().frame[3], 52.0 + top_height());
    assert_eq!(below.unwrap().frame[3], 24.0 + 80.0);
}

#[test]
fn a_bars_button_hangs_its_menu_from_the_bar() {
    let (mut p, _) = barred(APP);
    assert!(tap(&mut p, "more").unwrap().contains("\"bar\":\"top\""));
    let surface = p.surface().expect("its menu opens");
    assert_eq!(surface.kind, crate::presenter::top::SurfaceKind::Menu);
    p.tell_shell();
    let words = p.take_requests().unwrap();
    // The surface's statement: kind 7; its frame's y is under the button's
    // 48 target, which is in the top bar (52 of status bar, then 8).
    let at = words.iter().position(|w| *w == 7).unwrap();
    let frame = &words[at + 6..at + 10];
    assert_eq!(frame[1], 52 + 8 + 48, "{frame:?}");
    assert!(frame[0] + frame[2] <= 412, "inside the window: {frame:?}");
}

#[test]
fn a_driver_reads_the_bars_and_what_each_target_stands_for() {
    let (mut p, _) = barred(APP);
    tap(&mut p, "open").unwrap();
    let state = p.bars_json();
    assert_eq!(state["top"]["title"], "Detail");
    assert_eq!(state["top"]["up"], true);
    let kinds: Vec<_> = (state["top"]["targets"].as_array().unwrap().iter())
        .map(|t| (t["kind"].as_str().unwrap().to_string(), t["id"].clone()))
        .collect();
    let edit = id(&p, "edit");
    assert_eq!(
        kinds,
        [
            ("up".to_string(), serde_json::Value::Null),
            ("item".to_string(), edit.into())
        ]
    );
    // The arrow: 4 from the edge, in the bar under the status bar.
    let up = &state["top"]["targets"][0];
    assert_eq!(
        (up["x"].as_f64(), up["y"].as_f64()),
        (Some(4.0), Some(60.0))
    );
    assert_eq!(
        (up["w"].as_f64(), up["h"].as_f64()),
        (Some(48.0), Some(48.0))
    );
    assert_eq!(state["bottom"]["tabs"][0]["label"], "Home");
    assert_eq!(state["bottom"]["targets"][1]["kind"], "tab");
    // What a bar stands for needs no scrolling into view, and a node of the
    // header the bar does not show is not in the page either.
    assert!(p.reveal(edit).unwrap().contains("\"scrolled\":false"));
    let header = id(&p, "detail-header");
    assert!(p.tap(header).is_err());
}

#[test]
fn a_host_with_no_such_shell_paints_the_header_and_the_tablist_in_the_page() {
    // Desktop Linux, a headless run, the agent: nothing serves bars.
    let mut p = boot(SHELF);
    assert!(!p.has_bars());
    assert!(p.bar_plans().0.is_none() && p.bar_plans().1.is_none());
    assert_eq!(p.reader_bars(1.0), None);
    assert!(p.host().bars().routes.is_empty());
    for shown in ["add-book", "tabs", "tab-library", "search"] {
        let view = id(&p, shown);
        assert!(p.rect_of(view).is_some(), "{shown} is in the page");
    }
    // Its buttons are pressed in the page, as they were.
    let result = tap(&mut p, "add-book").unwrap();
    assert!(!result.contains("bar"), "{result}");
    assert_eq!(p.viewport(), (412.0, 840.0));
    // With a window told and no bars, the page is the window less the
    // system's bars, and nothing more is taken of it.
    let mut p = boot(APP);
    assert_eq!(p.set_window(WINDOW), None);
    let list = id(&p, "list");
    let header = id(&p, "home-header");
    let (header, list) = (p.rect_of(header).unwrap(), p.rect_of(list).unwrap());
    assert!(near(header.1, 0.0) && near(list.1, header.3));
}

/// A TV's device facts: no pointer (LLP 1115.001.003 D2).
fn tv() -> Device {
    Device {
        night: false,
        font_scale: 1.0,
        orientation: None,
        screen_reader: exact_runner::ScreenReader::Unknown,
        locale: "en-US".into(),
        rtl: false,
        hour24: false,
        reduced_motion: false,
        bold_text: false,
        high_contrast: false,
        touch: false,
        tv: true,
        touch_slop: 0.0,
        dates: String::new(),
        format_locale: String::new(),
    }
}

/// [`barred`] on a TV.
fn barred_tv(source: &str) -> Presenter<Nothing> {
    let (mut p, _) = barred(source);
    assert_eq!(p.set_device(&tv()), None);
    assert_eq!(p.fit_window(), None);
    p
}

/// A remote's key, down and up.
fn remote(p: &mut Presenter<Nothing>, code: &str, key: &str) {
    p.hardware_key(code, key, true, false);
    p.hardware_key(code, key, false, false);
}

/// A TV's remote reaches what the bars stand for (LLP 1115.001.003 D4): Up
/// from the list's first button is the header's More, lit in its bar and
/// opened by Select; Down from the list's last button is a destination.
#[test]
fn a_tvs_remote_reaches_the_bars_targets() {
    let mut p = barred_tv(APP);
    let key = remote;
    assert!(p.reader_bars(2.0).is_some());
    p.set_focus(Some(id(&p, "open")), 0.);
    key(&mut p, "ArrowUp", "ArrowUp");
    assert_eq!(p.focus(), Some(id(&p, "more")), "the header's button");
    assert!(p.reader_bars(2.0).is_some(), "its bar is told again, lit");
    key(&mut p, "Select", "Enter");
    let surface = p.surface().expect("Select opens its menu");
    assert_eq!(surface.kind, crate::presenter::top::SurfaceKind::Menu);
    assert!(p.dismiss_surface(0.));
    p.set_focus(Some(id(&p, "open-quiet")), 0.);
    key(&mut p, "ArrowDown", "ArrowDown");
    let tabs = [id(&p, "tab-home"), id(&p, "tab-other")];
    assert!(
        p.focus().is_some_and(|f| tabs.contains(&f)),
        "a destination"
    );
    p.set_focus(Some(tabs[0]), 0.);
    key(&mut p, "ArrowRight", "ArrowRight");
    assert_eq!(p.focus(), Some(tabs[1]));
    key(&mut p, "Select", "Enter");
    p.run_commands(|| Nothing);
    assert_eq!(top(&mut p).title, "Other");
}

/// The focus on a bar's target outlives a commit, though its node is inert
/// under its route; Select opens its menu with the first row focused, and
/// a held Select chooses nothing more (LLP 1115.001.003 D3, D4).
#[test]
fn a_bar_targets_focus_outlives_a_commit_and_a_held_select_opens_once() {
    let mut p = barred_tv(APP);
    p.set_focus(Some(id(&p, "open")), 0.);
    remote(&mut p, "ArrowUp", "ArrowUp");
    let more = id(&p, "more");
    assert_eq!(p.focus(), Some(more));
    assert_eq!(p.after_commit(), None);
    assert_eq!(p.focus(), Some(more), "kept through a commit");
    p.hardware_key("Select", "Enter", true, false);
    for _ in 0..3 {
        p.hardware_key("Select", "Enter", true, true);
    }
    p.hardware_key("Select", "Enter", false, false);
    assert!(p.surface().is_some(), "the menu stays open");
    assert_eq!(text(&p, "said"), "nothing", "no row chosen by a repeat");
    remote(&mut p, "Select", "Enter");
    p.run_commands(|| Nothing);
    assert_eq!(text(&p, "said"), "shared", "Select chose the first row");
}

/// From no focus on a screen whose only controls are the bars', an arrow
/// reaches the bars' first target.
#[test]
fn from_no_focus_the_remote_reaches_a_bars_only_screen() {
    let mut p = barred_tv(APP);
    tap(&mut p, "tab-other").unwrap();
    p.run_commands(|| Nothing);
    assert_eq!(top(&mut p).title, "Other");
    p.set_focus(None, 0.);
    remote(&mut p, "ArrowDown", "ArrowDown");
    assert_eq!(p.focus(), Some(id(&p, "tab-home")));
}

/// A TV's bars keep inside its overscan margin, as the page does (LLP
/// 1115.001.003 D7): 5% of a 1920 × 1080 page is 96 at the sides and 54
/// above and below.
#[test]
fn a_tvs_bars_keep_inside_its_overscan_margin() {
    let mut p = barred_tv(APP);
    let screen = Window {
        size: (1920.0, 1080.0),
        bars: [0.0; 4],
        cutout: [0.0; 4],
        keyboard: [0.0; 4],
        gestures: [0.0; 4],
    };
    assert_eq!(p.set_window(screen), None);
    let more = p.bar_box(id(&p, "more")).unwrap();
    assert!(
        more.1 >= 54.0 && more.0 + more.2 <= 1920.0 - 96.0,
        "{more:?}"
    );
    let home = p.bar_box(id(&p, "tab-home")).unwrap();
    assert!(
        home.0 >= 96.0 && home.1 + home.3 <= 1080.0 - 54.0,
        "{home:?}"
    );
}

/// A TV's Back with no route to go back from presses a button that answers
/// Escape where a bar shows it.
#[test]
fn a_tvs_back_presses_an_escape_button_a_bar_shows() {
    let source = APP.replace(
        r#"popovertarget="more" aria-label="More""#,
        r#"popovertarget="more" aria-label="More" aria-keyshortcuts="Escape""#,
    );
    let mut p = barred_tv(&source);
    assert!(p.bar_node(id(&p, "more")));
    assert!(p.back_goes());
    assert!(p.system_back(0.));
    let surface = p.surface().expect("Back opened More's menu");
    assert_eq!(surface.kind, crate::presenter::top::SurfaceKind::Menu);
}

/// A page whose root listens for keys holds the bars' targets: from no
/// focus on a screen whose only controls are the bars', an arrow reaches
/// them, not the root.
#[test]
fn a_root_with_a_key_handler_does_not_hold_the_remote_from_the_bars() {
    let source = APP
        .replace(
            "  action share\n",
            "  action heard(k: string)\n    said = said\n  action share\n",
        )
        .replace(
            "    main navigationKey=",
            "    main key=heard navigationKey=",
        );
    assert_ne!(source, APP);
    let mut p = barred_tv(&source);
    tap(&mut p, "tab-other").unwrap();
    p.run_commands(|| Nothing);
    p.set_focus(None, 0.);
    remote(&mut p, "ArrowDown", "ArrowDown");
    assert_eq!(p.focus(), Some(id(&p, "tab-home")));
    remote(&mut p, "ArrowRight", "ArrowRight");
    assert_eq!(p.focus(), Some(id(&p, "tab-other")));
}

/// LLP 1021 D2: a header button the shell's bar draws carries no point, so a
/// popover it opens hangs from the item, and never the point of a click on
/// the page before it.
#[test]
fn a_bar_items_press_carries_no_point_after_a_page_click() {
    let (mut p, _) = barred(
        r#"routes nav
  home "/"
component App
  state at = ""
  action open(e: MouseEvent)
    at = `${e.clientX},${e.clientY}`
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          header display="flex" padding="8px 16px"
            text "Home" role="heading" aria-level=1 flex=1
            button press=open aria-label="More" testId="more"
              image "symbol:more"
          button press=open testId="page" width=200 height=100
            text "Page"
          text at testId="at"
"#,
    );
    p.frame();
    let (x, y, w, h) = p.rect_of(id(&p, "page")).expect("the page's button");
    let (cx, cy) = (x + w / 2., y + h / 2.);
    p.pointer_down(cx, cy, 0.).unwrap();
    p.pointer_up(cx, cy, 1.).unwrap();
    p.run_commands(|| Nothing);
    assert_eq!(text(&p, "at"), format!("{cx},{cy}"));
    touch(&mut p, TOP, Some("more"));
    assert_eq!(text(&p, "at"), "0,0");
}

/// Two tabs; Home's content scroller is a list of 50 rows 100 tall, and
/// Home's press asks for row `target` at the start, or for nothing at -1.
/// "unload" takes the list away and "name-aside" names another list the
/// screen's; Home's press makes the list again and names it the screen's.
const REQUESTING_TABS: &str = r#"routes nav
  tab home "/"
  tab other "/other"
component App
  state ids = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49]
  state target = 30
  state loaded = true
  state scroller = "feed"
  action pick(name: string)
    nav = select(nav, name)
  action home
    nav = select(nav, "home")
    loaded = true
    scroller = "feed"
    if target >= 0
      scrollIntoView("feed", target, block="start")
  action aim(n: number)
    target = n
  action far
    scrollIntoView("feed", 45, block="start", behavior="smooth")
  action unload
    loaded = false
  action aside
    scroller = "aside"
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%" display="flex" flex-direction="column"
      column flex=1 min-height=0 position="relative"
        for t in nav.tabs key = t.name
          column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0
            for e in t.stack key = e.id
              if e.name == "home"
                column navigationKey=`${e.id}` navigationScroll=scroller position="absolute" inset=0 display="flex" flex-direction="column"
                  header display="flex" padding="8px 16px"
                    text "Home" role="heading" aria-level=1 flex=1
                  list id="aside" testId="aside" flex=1 min-height=0
                    for i in ids key=i
                      box height=40
                  if loaded
                    list id="feed" virtualized=true testId="feed" flex=1 min-height=0 estimated-item-height=100
                      for i in ids key=i
                        box height=100
                  button press=aim(-1) testId="aim-nothing" height=1
                    text "aim"
                  button press=far testId="far" height=1
                    text "far"
                  button press=aim(30) testId="aim-row" height=1
                    text "aim row"
                  button press=unload testId="unload" height=1
                    text "unload"
                  button press=aside testId="name-aside" height=1
                    text "aside"
              if e.name == "other"
                column navigationKey=`${e.id}` position="absolute" inset=0
                  header
                    text "Other" role="heading" aria-level=1
      row role="tablist"
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=home testId="tab-home" flex=1
          text "Home"
        button role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other") testId="tab-other" flex=1
          text "Other"
"#;

fn settle(p: &mut Presenter<Nothing>) {
    for _ in 0..16 {
        let now = p.host().now();
        assert!(p.pump(now).is_none());
        if p.dirty() {
            let _ = p.frame();
        }
        p.run_commands(|| Nothing);
    }
}

/// LLP 1070.000 §2.6: the selected tab tapped again scrolls its screen's
/// list to the top, unless the tab's press asked for a row there: the
/// author's `scrollIntoView` wins over the platform's scroll, whether it
/// lands or the port already shows its row, and whether or not the list
/// was the screen's before the press.
#[test]
fn a_reselected_tabs_scroll_to_the_top_gives_way_to_a_request_its_press_made() {
    let (mut p, _) = barred(REQUESTING_TABS);
    settle(&mut p);
    let feed = id(&p, "feed");
    assert_eq!(p.scroll_to(feed, (0.0, 300.0)), Some((0.0, 300.0)));
    settle(&mut p);
    touch(&mut p, BOTTOM, Some("tab-home"));
    settle(&mut p);
    assert_eq!(p.scroll_of(feed).1, 3000.0, "the request lands");
    touch(&mut p, BOTTOM, Some("tab-home"));
    settle(&mut p);
    assert_eq!(p.scroll_of(feed).1, 3000.0, "done at once, it still wins");
    tap(&mut p, "aim-nothing").unwrap();
    touch(&mut p, BOTTOM, Some("tab-home"));
    settle(&mut p);
    assert_eq!(
        p.scroll_of(feed).1,
        0.0,
        "a press that asks for nothing: to the top"
    );
    // The press makes the screen's list and asks for a row in it
    tap(&mut p, "unload").unwrap();
    settle(&mut p);
    tap(&mut p, "aim-row").unwrap();
    touch(&mut p, BOTTOM, Some("tab-home"));
    settle(&mut p);
    let feed = id(&p, "feed");
    assert_eq!(p.scroll_of(feed).1, 3000.0, "a list the press made");
    // The press makes a list already shown the screen's, which took a
    // request before the tap, and asks for nothing
    tap(&mut p, "aim-nothing").unwrap();
    tap(&mut p, "name-aside").unwrap();
    settle(&mut p);
    assert_eq!(p.scroll_to(feed, (0.0, 600.0)), Some((0.0, 600.0)));
    settle(&mut p);
    touch(&mut p, BOTTOM, Some("tab-home"));
    settle(&mut p);
    assert_eq!(
        p.scroll_of(feed).1,
        0.0,
        "a list the press made the screen's, which asked for nothing there"
    );
}

/// A destination tapped again glides its list to the top as the reader's
/// move of it: a smooth request still under way from before the tap gives
/// way, and its corrections do not take the list back.
#[test]
fn a_retapped_tabs_glide_ends_a_request_still_under_way() {
    let (mut p, _) = barred(REQUESTING_TABS);
    settle(&mut p);
    tap(&mut p, "aim-nothing").unwrap();
    let wall = Rc::new(Cell::new(0.0));
    let read = wall.clone();
    p.set_live_clock(Some(Rc::new(move || read.get())));
    let feed = id(&p, "feed");
    tap(&mut p, "far").unwrap();
    for at in [16.0, 32.0, 48.0] {
        wall.set(at);
        p.tick(at);
    }
    let under_way = p.scroll_of(feed).1;
    assert!(under_way > 0.0, "the request is under way: {under_way}");
    touch(&mut p, BOTTOM, Some("tab-home"));
    let mut at = 48.0;
    while at < 2000.0 {
        at += 16.0;
        wall.set(at);
        p.tick(at);
        let _ = p.advance(at);
    }
    assert_eq!(
        p.scroll_of(feed),
        (0.0, 0.0),
        "at the top, the request given way"
    );
}

/// A reload advances the epoch and reads the bars from the new tree.
#[test]
fn a_reload_advances_the_epoch_and_reads_the_bars_again() {
    let (mut p, _) = barred(APP);
    assert_eq!(top(&mut p).title, "Home");
    let epoch = p.host().kernel().epoch();
    let next = APP.replace("text \"Home\" role", "text \"Start\" role");
    p.reload(&crate::test_plan(&next), Nothing).unwrap();
    settle(&mut p);
    assert!(p.host().kernel().epoch() > epoch);
    assert_eq!(text(&p, "home-title"), "Start");
    assert_eq!(top(&mut p).title, "Start");
}

/// A tabpanel the root's tablist holds: the navigation bar stands for the
/// tabs, and the panel's routes stay in the page, shown and pressed.
#[test]
fn a_panel_inside_the_tablist_stays_in_the_page() {
    let (mut p, _) = barred(
        r#"component App
  state selected = "home"
  action push
    selected = "detail"
  action back
    selected = "home"
  view
    main navigationKey=selected navigationBack="back" width="100%" height="100%"
      row role="tablist" testId="tabs"
        button role="tab" aria-controls="panel" testId="tab"
          text "Home"
        column role="tabpanel" id="panel" flex=1
          column navigationKey="home" testId="home"
            header
              text "Home" role="heading"
            button press=push testId="push"
              text "Open"
          column navigationKey="detail" testId="detail"
            header
              button id="back" press=back testId="back"
                text "Back"
              text "Detail" role="heading"
            text "Body" testId="body"
"#,
    );
    assert!(p.bar_plans().1.is_some(), "a navigation bar");
    let tab = id(&p, "tab");
    assert!(p.rect_of(tab).is_none(), "the tab is the bar's");
    let push = id(&p, "push");
    assert_eq!(p.host().route_visibility(push), (false, false));
    assert!(p.rect_of(push).is_some(), "the home route paints");
    tap(&mut p, "push").unwrap();
    let body = id(&p, "body");
    assert_eq!(p.host().route_visibility(body), (false, false));
    assert!(p.rect_of(body).is_some(), "the pushed route paints");
    assert!(p.system_back(0.0));
    p.run_commands(|| Nothing);
    assert_eq!(p.host().route_visibility(push), (false, false));
}

/// A finger on a bar's target ripples in its state layer's shape (LLP
/// 1115.001 D9): nothing at the touch's instant, the wave at rest after
/// 450 ms, the bar told again at each new instant while it moves, and the
/// bar as it was once the wave has left after the lift.
#[test]
fn a_bars_target_ripples_and_is_told_at_each_instant() {
    let (mut p, pictures) = barred(APP);
    p.reader_bars(1.0).expect("the bars are told");
    let last = |pictures: &Rc<RefCell<Vec<Pixmap>>>| pictures.borrow().last().unwrap().clone();
    let rest = last(&pictures);
    let other = id(&p, "tab-other");
    let (_, bottom) = p.bars();
    let target = *(bottom.unwrap().targets.iter())
        .find(|t| t.what == What::Tab(other))
        .unwrap();
    let (x, y, w, h) = target.rect;
    p.clock(1000.);
    p.bar_event(BOTTOM, 0, x + w / 2.0, y + h / 2.0, 1000.);
    p.reader_bars(1.0).expect("pressed");
    assert_eq!(
        last(&pictures).data(),
        rest.data(),
        "nothing at the touch's instant"
    );
    assert!(p.needs_animation_frame(), "the ripple owes frames");
    assert_eq!(p.reader_bars(1.0), None, "the same instant is told once");
    p.clock(1500.);
    p.reader_bars(1.0).expect("a new instant");
    assert_ne!(last(&pictures).data(), rest.data(), "the wave at rest");
    assert!(!p.needs_animation_frame(), "held at rest, nothing moves");
    // Lifted outside the target: it chooses nothing, and the wave leaves.
    p.bar_event(BOTTOM, 2, 1.0, 1.0, 1500.);
    p.bar_event(BOTTOM, 1, 1.0, 1.0, 1500.);
    assert!(p.needs_animation_frame());
    p.clock(1700.);
    p.reader_bars(1.0).expect("leaving");
    p.clock(1900.);
    p.reader_bars(1.0).expect("gone");
    assert_eq!(last(&pictures).data(), rest.data(), "the bar as it was");
    assert!(!p.needs_animation_frame());
    assert_eq!(p.reader_bars(1.0), None);
}

/// A bar measured again while a finger holds one of its targets (here the
/// window turns) has other targets: the held one's ripple goes with it, and
/// the lift that follows leaves nothing pressed.
#[test]
fn a_bar_measured_again_while_held_lets_its_ripple_go() {
    let (mut p, _) = barred(APP);
    p.reader_bars(1.0).expect("the bars are told");
    let other = id(&p, "tab-other");
    let (_, bottom) = p.bars();
    let target = *(bottom.unwrap().targets.iter())
        .find(|t| t.what == What::Tab(other))
        .unwrap();
    let (x, y, w, h) = target.rect;
    p.clock(1000.);
    p.bar_event(BOTTOM, 0, x + w / 2.0, y + h / 2.0, 1000.);
    p.reader_bars(1.0).expect("pressed");
    assert!(p.bars.ripple.is_some());
    let turned = Window {
        size: (916.0, 412.0),
        ..WINDOW
    };
    assert_eq!(p.set_window(turned), None);
    p.reader_bars(1.0).expect("measured again");
    assert!(p.bars.ripple.is_none(), "the held target's ripple is gone");
    p.bar_event(BOTTOM, 1, x + w / 2.0, y + h / 2.0, 1100.);
    p.clock(3000.);
    p.reader_bars(1.0);
    assert!(p.bars.ripple.is_none() && p.bars.pressed.is_none());
    assert!(!p.needs_animation_frame());
}

/// @ref LLP 1123 D9 — a barred route is a content owner: its content reads
/// the room the bars take of it as `var(--exact-safe-area-inset-*)`, and a
/// host with no bars reads the page's insets, 0.
#[test]
fn a_barred_routes_content_reads_the_room_its_bars_take() {
    let source = APP.replace(
        "                  box testId=\"home-footer\"",
        "                  box testId=\"home-inset\" position=\"absolute\" top=0 left=0 height=\"var(--exact-safe-area-inset-top)\" width=\"var(--exact-safe-area-inset-bottom)\"\n                  box testId=\"home-footer\"",
    );
    let inset = |p: &Presenter<Nothing>| {
        let frame = p.host().kernel().node(id(p, "home-inset")).unwrap().frame;
        (frame.height, frame.width)
    };
    let mut bare = boot(&source);
    assert_eq!(bare.after_commit(), None);
    assert_eq!(inset(&bare), (0.0, 0.0), "no shell, no bars");
    let (p, _) = barred(&source);
    let route = id(&p, "route-home");
    let kernel = p.host().kernel();
    let slot = kernel.arena().slot_of(route).unwrap();
    let Some(HostCover::Edges([top, _, bottom, _])) = kernel.arena().cover(slot) else {
        panic!("the bars inset the route");
    };
    assert!(top > 0.0 && bottom > 0.0, "{top} {bottom}");
    assert_eq!(inset(&p), (top, bottom), "the room the route is inset by");
    assert_eq!(kernel.local_insets(route), Some([top, 0.0, bottom, 0.0]));
}

/// @ref LLP 1123 D3, D4 — the bars' room is a route's clearance: a route
/// that opts its top out starts under the top bar, and one whose padding
/// reads the inset is cleared once, not twice.
#[test]
fn a_route_opts_out_of_or_credits_its_bars_room() {
    let list_top = |source: &str| {
        let (p, _) = barred(source);
        let route = id(&p, "route-home");
        let kernel = p.host().kernel();
        let slot = kernel.arena().slot_of(route).unwrap();
        let Some(HostCover::Edges([top, ..])) = kernel.arena().cover(slot) else {
            panic!("the bars inset the route");
        };
        (kernel.node(id(&p, "list")).unwrap().frame.y, top)
    };
    let (cleared, top) = list_top(APP);
    assert_eq!(cleared, top, "below the top bar");
    let home = r#"testId="route-home" position="absolute""#;
    let off = APP.replace(
        home,
        &home.replace("position", r#"-exact-safe-area="top" position"#),
    );
    assert_eq!(list_top(&off).0, 0.0, "under the top bar");
    let reads = APP.replace(
        home,
        &home.replace(
            "position",
            r#"padding-top="var(--exact-safe-area-inset-top)" position"#,
        ),
    );
    assert_eq!(list_top(&reads).0, top, "credited: once");
    let plain = APP.replace(home, &home.replace("position", "padding-top=10 position"));
    assert_eq!(list_top(&plain).0, top + 10.0, "a plain padding adds");
}

/// @ref LLP 1123 D9, LLP 1156.008.001 B5 — a route in a sheet reads the sheet's own
/// clearance (its handle plus any projected sheet bar), unaffected by the page's top inset.
#[test]
fn a_sheets_route_reads_the_sheets_own_inset() {
    let (mut p, _) = barred(SHELF);
    tap(&mut p, "add-book").unwrap();
    let open = p.host().now() + 1000.;
    p.tick(open);
    let _ = p.frame();
    let kernel = p.host.runner_mut().kernel_mut();
    let mut env = kernel.env();
    env.top = 62.0;
    kernel.set_env(env).unwrap();
    let (above, below, foot) = p.host.bars().room.unwrap();
    p.host
        .set_bar_room(Some((above + 1.0, below, foot)))
        .unwrap();
    let kernel = p.host().kernel();
    let form = kernel.find_by_id("add-form")[0];
    let form = kernel.node_by_key(form).unwrap().id;
    let local = kernel.local_insets(form).unwrap();
    assert_eq!(local[0], SHEET_HANDLE + top_height(), "{local:?}");
}

#[test]
fn rtl_bars_follow_their_own_direction_and_hit_the_mirrored_targets() {
    for override_ltr in [false, true] {
        let mut source = APP.replace("main navigationKey", "main direction=\"rtl\" navigationKey");
        if override_ltr {
            source = source
                .replace("header display", "header direction=\"ltr\" display")
                .replace(
                    "row role=\"tablist\"",
                    "row direction=\"ltr\" role=\"tablist\"",
                );
        }
        let (mut p, _) = barred(&source);
        let more = id(&p, "more");
        let home = id(&p, "tab-home");
        let other = id(&p, "tab-other");
        let heading = id(&p, "home-title");
        let (bar, bottom) = p.bars();
        let shown = bar.unwrap();
        let button = shown
            .targets
            .iter()
            .find(|t| t.what == What::Item(more))
            .unwrap()
            .rect;
        let title = shown.texts.iter().find(|t| t.0 == heading).unwrap().1;
        assert_eq!(title.0 > button.0, !override_ltr, "heading and action");
        let bottom = bottom.unwrap();
        let x = |id| {
            bottom
                .targets
                .iter()
                .find(|t| t.what == What::Tab(id))
                .unwrap()
                .rect
                .0
        };
        assert_eq!(x(home) > x(other), !override_ltr, "tab order");
        touch(&mut p, BOTTOM, Some("tab-other"));
        assert_eq!(top(&mut p).title, "Other");
    }
}

#[test]
fn bars_remeasure_when_direction_changes_without_replacing_the_route() {
    let source = APP
        .replace("state said = \"nothing\"", "state said = \"rtl\"")
        .replace("said = \"edited\"", "said = \"ltr\"")
        .replace("main navigationKey", "main direction=said navigationKey");
    let (mut p, _) = barred(&source);
    tap(&mut p, "open").unwrap();
    p.reader_bars(1.).unwrap();
    let up = |p: &mut Presenter<Nothing>| {
        p.bars()
            .0
            .unwrap()
            .targets
            .iter()
            .find(|t| t.what == What::Up)
            .unwrap()
            .rect
            .0
    };
    let right = up(&mut p);
    assert!(right > 300.);
    touch(&mut p, TOP, Some("edit"));
    assert!(p.reader_bars(1.).is_some());
    assert!(up(&mut p) < 10.);
    touch(&mut p, TOP, None);
    assert_eq!(top(&mut p).title, "Home");
}

#[test]
fn modal_sheet_header_projects_inside_sheet_and_leaves_page_bar_untouched() {
    let (mut p, _) = barred(SHELF);
    assert!(tap(&mut p, "add-book").unwrap().contains("\"bar\":\"top\""));
    let open = p.host().now() + 1000.;
    p.tick(open);
    let _ = p.frame();
    assert!(p.top_sheet().is_some());
    // Underlying page's bar stays untouched behind the scrim.
    assert_eq!(top(&mut p).title, "Library");
    // Sheet's own header was projected into RouteBar with `sheet == true` and lifted from page boxes.
    let sheet_bar = p
        .host()
        .bars()
        .routes
        .iter()
        .find(|r| r.sheet)
        .expect("sheet bar");
    assert!(!sheet_bar.pushed);
    assert!(p.bar_node(id(&p, "add-cancel")));
    let cancel_box = p
        .bar_box(id(&p, "add-cancel"))
        .expect("sheet bar button box");
    let (_, sheet_frame) = p.top_sheet().unwrap();
    let page = p.chrome().frame;
    assert!(cancel_box.1 >= page[1] + sheet_frame.1 + SHEET_HANDLE - 0.5);
    // Accessibility exposes the sheet's projected header heading & Cancel button.
    let ax = p.reader_access(1.0, true).unwrap();
    assert!(!ax.is_empty());
    // Pointer touch inside the sheet bar's Cancel button closes the sheet without hitting the page bar.
    let (px, py) = (
        cancel_box.0 + cancel_box.2 / 2.0 - page[0],
        cancel_box.1 + cancel_box.3 / 2.0 - page[1],
    );
    let t = p.host().now();
    assert!(p.pointer_down(px, py, t).unwrap());
    assert!(p.pointer_up(px, py, t + 20.).unwrap());
    p.run_commands(|| Nothing);
    assert!(
        p.top_sheet().is_none(),
        "sheet header Cancel closed the sheet"
    );
}
