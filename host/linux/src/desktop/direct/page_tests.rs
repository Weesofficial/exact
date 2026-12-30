//! A window driven by a real worker, without a display.
use super::display::Travel;
use super::interaction::Amount;
use super::{damage::Region, *};

struct Window {
    host: Model,
    pages: Vec<u8>,
    shown: Option<usize>,
    task: Option<std::thread::JoinHandle<Result<(), String>>>,
}

const SIZE: (u32, u32) = (320, 240);
const PAGES: usize = 3;

impl Window {
    fn open(source: &str, scale: u32) -> Self {
        Self::launch(source, scale, None)
    }

    fn launch(source: &str, scale: u32, data: Option<&std::path::Path>) -> Self {
        let plan = contract::compile(source).unwrap();
        let settings = settings::open(&plan, || data.map(Into::into).ok_or("no home".into()));
        assert!(supports(&plan));
        let (wake, woken) = UnixStream::pair().unwrap();
        let waker = Arc::new(Signal(wake)).into();
        woken
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let (input, events) = mpsc::channel();
        let (frames, pages) = unbounded();
        let desk = desk::Desk::default();
        let font = font(Some(desk.face.clone()));
        let channels = worker::Channels {
            opening: None,
            open_web: Box::new(|_| {}),
            scale: 1,
            whole: true,
            drain_on_close: false,
            #[cfg(feature = "event-streams")]
            streams: String::new(),
            settings,
            seen: Default::default(),
            turns: None,
            entry: LaunchUrl::default(),
            #[cfg(feature = "commands")]
            commands: false,
            #[cfg(feature = "commands")]
            port: None,
            frames,
            input: input.clone(),
            events,
        };
        let symbols = api::Images::symbols(&plan).unwrap();
        let start = worker::work::<false, (), ()>(plan, false, Default::default(), |_| {
            Ok((symbols, (), ()))
        });
        let mut host = Model::new("Test", desk, pages, input, (woken, waker));
        host.resize(SIZE.0, SIZE.1, scale).unwrap();
        let mut window = Self {
            host,
            pages: Vec::new(),
            shown: None,
            task: Some(thread::spawn(move || start(font, channels))),
        };
        window.next();
        window
    }

    /// Wait for the next frame the worker sends.
    fn arrive(&mut self) {
        use std::io::Read;
        self.host.receive().unwrap();
        while self.host.next.is_none() {
            let _ = (&self.host.woken).read(&mut [0; 64]).expect("no frame");
            self.host.receive().unwrap();
        }
    }

    /// Show the next frame the worker sends.
    fn next(&mut self) {
        self.arrive();
        self.host.turn().unwrap();
        self.paint();
    }

    // Paint what changed, and check it against painting everything.
    fn paint(&mut self) -> Option<Region> {
        let (w, h) = self.host.physical().unwrap();
        let bytes = (w * h * 4) as usize;
        if self.pages.len() != bytes * (PAGES + 1) {
            (self.pages, self.shown) = (vec![0; bytes * (PAGES + 1)], None);
        }
        let free = self.shown.map_or(0, |i| (i + 1) % PAGES);
        let region = self.host.write(&mut self.pages, free, self.shown).unwrap();
        if region.as_ref().is_none_or(|r| !r.0.is_empty()) {
            self.shown = Some(free);
        }
        self.host.write(&mut self.pages, PAGES, None).unwrap();
        let shown = self.shown.unwrap() * bytes;
        let (page, whole) = (
            &self.pages[shown..shown + bytes],
            &self.pages[PAGES * bytes..],
        );
        if page != whole {
            let at = page.iter().zip(whole).position(|(a, b)| a != b).unwrap() / 4;
            panic!("stale pixel at {}, {}", at as u32 % w, at as u32 / w);
        }
        self.host.present().unwrap();
        region
    }

    fn click(&mut self, x: f32, y: f32) {
        self.host.press(x, y, true);
        self.host.press(x, y, false);
        self.paint();
        self.next();
    }

    /// The control that says `words`.
    fn find(&self, words: &str) -> Option<Hit> {
        let mut controls = self.host.frame.controls.iter();
        let control = controls.find(|c| c.interactive() && (c.title == words || c.name == words));
        control.map(|c| Hit::Control(c.target))
    }

    /// Press a key by the name that xdotool gives it.
    fn key(&mut self, name: &str) {
        let (held, name) = name.split_once('+').unwrap_or(("", name));
        let symbol = match name {
            "Tab" => 0xff09,
            "Home" => 0xff50,
            "Left" => 0xff51,
            "Up" => 0xff52,
            "Right" => 0xff53,
            "Down" => 0xff54,
            "End" => 0xff57,
            _ => 0x20,
        };
        let key = keyboard::Key {
            symbol,
            text: None,
            shift: held == "shift",
            control: held == "ctrl",
            reserved: false,
        };
        self.host.stroke(key, 0, false);
    }

    fn pixel(&self, x: usize, y: usize) -> u32 {
        let (w, h) = self.host.physical().unwrap();
        let at = (self.shown.unwrap() * (w * h) as usize + y * w as usize + x) * 4;
        u32::from_ne_bytes(self.pages[at..at + 4].try_into().unwrap()) & 0xffffff
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.host.input.send(Action::End);
        let ended = self.task.take().unwrap().join();
        if !thread::panicking() {
            ended.unwrap().unwrap();
        }
    }
}

#[test]
fn a_reader_of_a_painted_page_gets_the_place_in_an_own_list_box() {
    let window = Window::open(
        r##"component App
  view
    column
      column role="listbox" aria-label="Days" aria-multiselectable=true aria-roledescription="day picker"
        for day in range(4).slice(1) key=day
          text `Day ${day}` role="option" aria-posinset=day aria-setsize=200
"##,
        1,
    );
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    let named = |name: &str| {
        let mut nodes = update.nodes.iter();
        &nodes.find(|(_, n)| n.label() == Some(name)).unwrap().1
    };
    let days = named("Days");
    assert!(days.is_multiselectable());
    assert_eq!(days.role_description(), Some("day picker"));
    // AT-SPI adds 1 to the position and reads the size from the list box.
    assert_eq!(days.size_of_set(), Some(200));
    assert_eq!(named("Day 3").position_in_set(), Some(2));
}

#[test]
fn a_reader_of_a_painted_list_gets_each_row_and_the_total_from_the_list() {
    let years = (0..10).map(|i| format!(r#""Year {i}""#));
    let source = r##"component App
  state picked = -1
  action choose(n: number)
    picked = n
  view
    list virtualized=true listStyle="none" estimated-item-height=48 width="100%" height="100%"
      for year, i in [YEARS] key=i
        button display="flex" press=choose(i) width="100%" height=48 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : "#445566")
          text year color="#fff" font-size=14 text-align="center"
"##;
    let years = years.collect::<Vec<_>>().join(", ");
    let window = Window::open(&source.replace("YEARS", &years), 1);
    let list = &window.host.frame.controls[0];
    assert!(list.port.as_ref().unwrap().program.is_some());
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    let mut nodes = update.nodes.iter();
    let (row, year) = nodes.find(|(_, n)| n.label() == Some("Year 1")).unwrap();
    assert_eq!(year.position_in_set(), Some(1));
    // AT-SPI gives the size of an element to everything inside it.
    let mut sized = update
        .nodes
        .iter()
        .filter(|(_, n)| n.size_of_set().is_some());
    let (_, list) = sized.next().unwrap();
    assert_eq!(list.role(), accesskit::Role::List);
    assert_eq!(list.size_of_set(), Some(10));
    assert!(list.children().contains(row) && sized.next().is_none());
}

#[test]
fn a_reader_gets_no_total_where_the_sets_of_one_container_differ() {
    let window = Window::open(
        r##"component App
  view
    column
      text "Alone" role="option" aria-posinset=1 aria-setsize=9
      column role="listbox" aria-label="Mixed"
        text "Two" role="option" aria-posinset=1 aria-setsize=2
        text "Five" role="option" aria-posinset=1 aria-setsize=5
        text "Two again" role="option" aria-posinset=2 aria-setsize=2
      column role="listbox" aria-label="Known and unknown"
        text "Known" role="option" aria-posinset=1 aria-setsize=2
        text "Unknown" role="option" aria-posinset=2 aria-setsize=-1
"##,
        1,
    );
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    assert!(update.nodes.iter().all(|(_, n)| n.size_of_set().is_none()));
}

const CARDS: &str = r##"component App
  state liked = false
  state wide = false
  action like
    liked = !liked
  action widen
    wide = !wide
  view
    column width="100%" height="100%" background-color="#f0f0f4"
      row width="100%" height=40 gap=8 padding=8 box-sizing="border-box" background-color="#ffffff"
        button appearance="none" press=like width=60 height=24 border-radius=12 background-color=(liked ? "#cc2244" : "#dddddd")
          text (liked ? "Liked" : "Like") font-size=12 color=(liked ? "#ffffff" : "#222222")
        button appearance="none" press=widen width=60 height=24 background-color="#dde8ff"
          text "Widen" font-size=12 color="#113355"
      scroll flex=1 min-height=0 width="100%"
        column width="100%" padding=10 gap=10 box-sizing="border-box"
          for n in [0, 1, 2, 3, 4, 5, 6, 7] key=n
            column width=(wide ? "100%" : "80%") padding=10 gap=6 border-radius=12 border-style="solid" border-width=1 border-color="#c0c0cc" background-color="#ffffff" box-sizing="border-box"
              text `Card ${n} title` font-size=15 font-weight=700 color="#111111"
              text "Some words that wrap onto a second line in a narrow card" font-size=12 line-height=1.5 color="#445566"
              row height=20 width=80 border-radius=10 overflow="hidden" opacity=0.6 background-color="#335577"
                view width=40 height=20 background-color="#ff8800"
"##;

#[test]
fn seeded_partial_painting_leaves_the_pixels_of_a_full_repaint() {
    // The second scale rounds the window to a wider buffer.
    for scale in [ONE, ONE * 5 / 4, 2 * ONE] {
        let mut window = Window::open(CARDS, scale);
        window.click(30., 20.);
        window.click(100., 20.);
        for y in [7., 60., 200., 1000., -300., -2000.] {
            let travel = Travel {
                pixels: y,
                ..Travel::default()
            };
            window.host.wheel(100., 150., travel);
            window.paint();
        }
        window.host.bars = None;
        window.paint();
        window.host.resize(280, 200, scale).unwrap();
        window.next();
    }
}

#[test]
fn seeded_a_click_repaints_its_button_alone() {
    let source = CARDS.replace(
        "action like\n    liked = !liked",
        "action like(e: MouseEvent)\n    liked = e.offsetX == 22 && e.offsetY == 12 && e.detail == 1",
    );
    let mut window = Window::open(&source, ONE);
    assert_eq!(window.pixel(12, 20), 0xdddddd);
    window.host.press(30., 20., true);
    window.host.press(30., 20., false);
    while window.host.ack.is_none() {
        window.host.receive().unwrap();
        window.host.turn().unwrap();
        thread::yield_now();
    }
    let region = window.paint().unwrap();
    assert_eq!(region.0, [Rect::new(8, 8, 60, 24)]);
    assert_eq!(window.pixel(12, 20), 0xcc2244);
}

#[test]
fn seeded_labels_select_by_drag_and_by_repeated_clicks() {
    let mut window = Window::open(CARDS, ONE);
    let (x, y) = (24., 68.);
    window.host.press(x, y, true);
    window.host.extend_selection(300., y);
    window.host.press(300., y, false);
    assert_eq!(window.host.selected_text(), Some("Card 0 title"));
    window.paint();
    // The drag began with one click. A second takes the word, a third the label.
    for expected in [Some("Card"), Some("Card 0 title"), None] {
        window.host.press(x, y, true);
        window.host.press(x, y, false);
        assert_eq!(window.host.selected_text(), expected);
        window.paint();
    }
    // Text inside a button belongs to the button.
    assert!(window.host.selectable(30., 20.).is_none());
}

const FORM: &str = r##"component App
  state title = ""
  state tab = 0
  state noted = false
  action retitle(v: string)
    title = v
  action first
    tab = 0
  action second
    tab = 1
  action note
    noted = true
    focus("name")
  view
    column width="100%" background-color="#ffffff"
      input id="name" aria-label="Name" value=title input=retitle width=200 height=30 background-color="#eeeeee"
      row role="tablist" width="100%" height=30
        button role="tab" appearance="none" press=first width=60 height=30 background-color=(tab == 0 ? "#112233" : "#ddeeff")
          text "One"
        button role="tab" appearance="none" press=second width=60 height=30 background-color=(tab == 1 ? "#112233" : "#ddeeff")
          text "Two"
      view width="100%" height=300 background-color="#556677"
      button appearance="none" press=note width=60 height=30 background-color="#ccddee"
        text "Note"
      text (noted ? "Noted just now" : "Waiting") height=20 width="100%"
"##;

#[test]
fn seeded_a_page_taller_than_its_window_scrolls_to_what_takes_the_focus() {
    let mut window = Window::open(FORM, ONE);
    assert_eq!(window.pixel(10, 5), 0xeeeeee);
    window.host.scroll_by(10., 100., Amount::Pixels(2000.));
    window.paint();
    let end = 410 - SIZE.1 as usize;
    assert_eq!(window.pixel(100, 359 - end), 0x556677);
    assert_eq!(window.pixel(2, 361 - end), 0xccddee);
    // The label's text changes with the press, so its selection ends.
    let label = (10., (400 - end) as f32);
    for down in [true, false, true, false] {
        window.host.press(label.0, label.1, down);
    }
    assert_eq!(window.host.selected_text(), Some("Waiting"));
    window.paint();
    let clicks = window.host.selection;
    window.host.press(10., (375 - end) as f32, true);
    window.host.selection = clicks;
    window.host.press(10., (375 - end) as f32, false);
    window.next();
    assert_eq!(window.host.selected_text(), None);
    assert!(window.host.editor.is_some());
    assert_eq!(window.pixel(10, 5), 0xeeeeee);
}

#[test]
fn an_action_measures_an_element_where_the_scrolled_page_shows_it() {
    let source = r##"component App
  state tall = true
  state seen = "Nothing"
  action measure
    seen = `At ${frame("measure").y}`
  action shrink
    tall = false
  view
    column width="100%"
      view width="100%" height=(tall ? 300 : 0)
      button id="measure" appearance="none" press=measure width=60 height=30
        text "Measure"
      button appearance="none" press=shrink width=60 height=30
        text "Shrink"
      text seen height=20 width="100%"
"##;
    let mut window = Window::open(source, ONE);
    let says = |window: &Window, text: &str| {
        let titles: Vec<_> = window
            .host
            .frame
            .controls
            .iter()
            .map(|c| &c.title)
            .collect();
        assert!(titles.iter().any(|title| *title == text), "{titles:?}");
    };
    window.host.scroll_by(10., 100., Amount::Pixels(2000.));
    window.paint();
    let end = 380 - SIZE.1 as i32;
    window.click(10., (310 - end) as f32);
    says(&window, &format!("At {}", 300 - end));
    // The page now fits its window, which shows it from its start.
    window.click(10., (340 - end) as f32);
    window.click(10., 10.);
    says(&window, "At 0");
}

#[test]
fn seeded_arrow_keys_choose_the_next_tab() {
    let mut window = Window::open(FORM, ONE);
    let stroke = |symbol| keyboard::Key {
        symbol,
        text: None,
        shift: false,
        control: false,
        reserved: false,
    };
    const TAB: u32 = 0xff09;
    const RIGHT: u32 = 0xff53;
    window.host.stroke(stroke(TAB), 0, false);
    window.host.stroke(stroke(TAB), 0, false);
    window.paint();
    assert_eq!(window.pixel(70, 35), 0xddeeff);
    for expected in [0x112233, 0xddeeff] {
        window.host.stroke(stroke(RIGHT), 0, false);
        window.next();
        assert_eq!(window.pixel(70, 35), expected);
    }
}

const PINNED: &str = r##"component App
  state picked = -1
  action pick(n: number)
    picked = n
  view
    scroll width="100%" height="100%"
      column width="100%"
        view position="sticky" top=0 width="100%" height=20 background-color="#aa0000"
        view position="sticky" top=0 width="100%" height=20 background-color=(picked == 0 ? "#0000aa" : "#aaaa00")
        for n in [0, 1, 2, 3, 4, 5, 6, 7] key=n
          button appearance="none" press=pick(n) width="100%" height=60 background-color="#00aa00"
            text `Row ${n}`
"##;

#[test]
fn seeded_a_pinned_heading_stays_over_the_rows_that_pass_it() {
    let mut window = Window::open(PINNED, ONE);
    window.host.scroll_by(10., 100., Amount::Pixels(70.));
    window.paint();
    // The later of two headings at the same place is the one that shows.
    assert_eq!(window.pixel(300, 10), 0xaaaa00);
    assert_eq!(window.pixel(300, 60), 0x00aa00);
}

#[test]
fn a_fixed_box_and_its_children_do_not_extend_the_page() {
    let source = r#"component App
  view
    column width="100%" height=3000
      view position="fixed" top=4000 width=80 height=40
        view width=80 height=40 background-color="red"
"#;
    let window = Window::open(source, ONE);
    let page = &window.host.frame.controls[0];
    assert_eq!(page.port.as_ref().unwrap().extent.1, 3000);
}

#[test]
fn a_fixed_box_inherits_the_opacity_of_the_root() {
    let source = r#"component App
  view
    column width="100%" height="100%" opacity=0.5
      view width=40 height=40 background-color="red"
      view position="fixed" right=0 bottom=0 width=40 height=40 background-color="red"
"#;
    let window = Window::open(source, ONE);
    assert_eq!(window.pixel(300, 220), window.pixel(20, 20));
}

// The outer page is taller than the window, so it scrolls too.
const FIXED: &str = r##"component App
  state picked = -1
  action pick(n: number)
    picked = n
  view
    column width="100%"
      scroll width="100%" height=200 opacity=0.5
        column width="100%"
          for n in range(40) key=n
            button appearance="none" press=pick(n) width="100%" height=60 background-color="#00aa00"
              text `Row ${n}`
          view position="fixed" right=20 bottom=10 width=80 height=40 background-color="#aa0000"
            button appearance="none" press=pick(100) width=40 height=40 background-color="#0000aa"
              text "Add"
      view width="100%" height=400 background-color="#eeeeee"
      text (picked == 100 ? "Added" : `Picked ${picked}`)
"##;

#[test]
fn seeded_a_fixed_button_stays_and_takes_its_press_while_the_rows_scroll() {
    let mut window = Window::open(FIXED, ONE);
    // The scroller is at half opacity, so its fixed box fades as one over the page.
    let (blue, red) = (window.pixel(255, 225), window.pixel(290, 225));
    assert_eq!((blue, red), (0x7777cc, 0xcc7777));
    let has = |w: &Window, title: &str| w.host.frame.controls.iter().any(|c| c.title == title);
    let seen = |w: &mut Window, by: (f32, f32)| {
        w.host.scroll_by(10., by.0, Amount::Pixels(by.1));
        w.paint();
        (w.pixel(255, 225), w.pixel(290, 225))
    };
    assert_eq!(seen(&mut window, (100., 600.)), (blue, red));
    window.click(255., 225.);
    assert!(has(&window, "Added"));
    // A press beside it reaches the row below it.
    window.click(100., 185.);
    assert!(has(&window, "Picked 13"));
    // The page that it is written in scrolls below it too.
    assert_eq!(seen(&mut window, (230., 300.)), (blue, red));
    let page = window.host.frame.controls[0].target;
    let over_button = window.host.scroll_by(255., 225., Amount::Pixels(-60.));
    assert_eq!(over_button, Some(page));
    assert_eq!(window.host.top(page), 240);
}

#[test]
fn seeded_a_click_lands_on_what_the_page_showed_before_it_scrolled() {
    let mut window = Window::open(PINNED, ONE);
    window.host.scroll_by(10., 100., Amount::Pixels(60.));
    window.click(10., 70.);
    assert_eq!(window.pixel(300, 10), 0x0000aa);
}

#[test]
fn seeded_input_belongs_to_the_page_on_display() {
    let mut window = Window::open(CARDS, ONE);
    window.host.press(30., 20., true);
    window.host.press(30., 20., false);
    window.paint();
    window.arrive();
    let liked = |host: &Model| host.frame.controls.iter().any(|c| c.title == "Liked");
    assert!(!liked(&window.host));
    window.host.turn().unwrap();
    assert!(liked(&window.host));
}

#[test]
fn seeded_click_count_belongs_to_a_completed_target() {
    let source = FORM
        .replace("action first", "action first(e: MouseEvent)")
        .replace("action second", "action second(e: MouseEvent)");
    let mut window = Window::open(&source, ONE);
    let (tx, rx) = mpsc::channel();
    let host = &mut window.host;
    let worker = std::mem::replace(&mut host.input, tx);
    for (down, up) in [
        (58., 58.),
        (58., 58.),
        (58., 58.),
        (58., 58.),
        (61., 61.),
        (61., 58.),
        (61., 61.),
    ] {
        host.press(down, 40., true);
        host.press(up, 40., false);
    }
    host.input = worker;
    let counts: Vec<_> = rx
        .try_iter()
        .filter_map(|a| match a {
            Action::Click(_, release) => Some(release.detail),
            _ => None,
        })
        .collect();
    assert_eq!(counts, [1, 2, 3, 4, 1, 1]);
}

#[test]
fn seeded_click_in_a_scrolled_page() {
    let source = FORM.replace(
        "action note\n    noted = true",
        "action note(e: MouseEvent)\n    noted = e.offsetY == 15 && e.clientY == 205",
    );
    let mut window = Window::open(&source, ONE);
    window.host.scroll_by(10., 100., Amount::Pixels(2000.));
    window.paint();
    window.click(10., 205.);
    assert!(window
        .host
        .frame
        .controls
        .iter()
        .any(|c| c.title == "Noted just now"));
}

#[test]
fn seeded_a_read_only_window_announces_that_settings_will_not_be_saved() {
    let source = CARDS.replace("liked = false", "liked = false persist");
    let data = tempfile::tempdir().unwrap();
    let first = Window::launch(&source, ONE, Some(data.path()));
    assert_eq!(first.host.title(), "Test");
    assert_eq!(first.host.accessible_window().label(), Some("Test"));
    let warning = "Settings won’t be saved in this window";
    for dir in [Some(data.path()), None] {
        let other = Window::launch(&source, ONE, dir);
        assert_eq!(other.host.title(), warning);
        assert_eq!(other.host.accessible_window().label(), Some(warning));
    }
}

#[test]
fn seeded_a_relaunched_window_paints_the_saved_state_first() {
    let source = CARDS.replace("liked = false", "liked = false persist");
    assert_ne!(source, CARDS);
    let data = tempfile::tempdir().unwrap();
    let mut window = Window::launch(&source, ONE, Some(data.path()));
    let plain = window.pixel(38, 10);
    window.click(38., 20.);
    let liked = window.pixel(38, 10);
    assert_ne!(plain, liked);
    drop(window);
    let window = Window::launch(&source, ONE, Some(data.path()));
    assert_eq!(window.pixel(38, 10), liked);
}

const SECTION: &str = r##"component App
  state open = false
  state draft = ""
  action changed(e: ToggleEvent)
    open = e.newState == "open"
  state saved = false
  action edit(value: string)
    draft = value
  action shut
    open = false
  action save(value: string)
    saved = value == "a"
  view
    column width="100%" height="100%" background-color="#ffffff"
      button appearance="none" press=shut width=60 height=30 background-color=(saved ? "#112233" : "#ccddee")
        text "Shut" font-size=12
      details open=open toggle=changed width="100%"
        summary display="flex" height=30 background-color=(open ? "#22aa44" : "#aa2244")
          text "Note" font-size=12
        input value=draft input=edit change=save aria-label="Draft" width="100%" height=30 background-color="#eeeeee"
"##;

#[test]
fn seeded_a_section_that_closes_returns_the_focus_and_keeps_its_draft() {
    let mut window = Window::open(SECTION, ONE);
    let key = |symbol, text| keyboard::Key {
        symbol,
        text,
        shift: false,
        control: false,
        reserved: false,
    };
    let (open, closed) = (0x22aa44, 0xaa2244);
    assert_eq!(window.pixel(200, 45), closed);
    window.click(200., 45.);
    assert_eq!(window.pixel(200, 45), open);
    let summary = window.host.focused;
    // A held key opens and closes it once.
    window.host.stroke(key(0x20, Some(' ')), 0, false);
    window.next();
    assert_eq!(window.pixel(200, 45), closed);
    window.host.stroke(key(0x20, Some(' ')), 0, true);
    window.host.stroke(key(0xff0d, None), 0, false);
    window.next();
    assert_eq!(window.pixel(200, 45), open);

    window.host.press(100., 75., true);
    window.host.press(100., 75., false);
    window.host.stroke(key(97, Some('a')), 0, false);
    window.next();
    let field = window.host.editor.as_ref().unwrap().target;
    // The state closes the section while its field has the focus.
    let shut = window.host.frame.controls.iter().find(|c| c.name == "Shut");
    let shut = shut.unwrap().target;
    window.host.input.send(Action::Press(shut)).unwrap();
    window.next();
    assert_eq!(window.pixel(200, 45), closed);
    assert_eq!(window.host.focused, summary);
    assert!(window.host.editor.is_none());
    // The edit ends with the focus, and the app hears of the change.
    assert_eq!(window.pixel(57, 2), 0xccddee);
    window.next();
    assert_eq!(window.pixel(57, 2), 0x112233);

    window.host.stroke(key(0xff0d, None), 0, false);
    window.next();
    window.host.focus(Some(Hit::Control(field)));
    let editor = window.host.editor.as_mut().unwrap();
    assert_eq!(editor.value, "a");
    assert!(editor.replay(false), "the undo is lost");
    assert_eq!(editor.value, "");
}

#[test]
fn seeded_an_app_hears_that_the_desktop_fills_the_display() {
    let source = r##"type Window = { fullscreen: bool }
component App
  resource window = exactViewport() as shape Window
  view
    column width="100%" height="100%" background-color=(window.fullscreen ? "#cc2244" : "#dddddd")
      text "Page"
"##;
    let mut window = Window::open(source, ONE);
    for (full, color) in [(true, 0xcc2244), (false, 0xdddddd)] {
        window.host.fill(full).unwrap();
        window.next();
        assert_eq!(window.pixel(200, 100), color);
    }
}

#[test]
fn seeded_an_action_closes_the_direct_window() {
    let source = r##"component App
  action leave:
    close()
  view
    button press=leave appearance="none" width="100%" height="100%" background-color="#dddddd"
      text "Leave"
"##;
    let mut window = Window::open(source, ONE);
    window.host.press(100., 100., true);
    window.host.press(100., 100., false);
    window.paint();
    while !window.host.closed {
        use std::io::Read;
        let _ = (&window.host.woken)
            .read(&mut [0; 64])
            .expect("the window stays open");
        window.host.receive().unwrap();
        if window.host.next.is_some() {
            window.host.turn().unwrap();
            window.paint();
        }
    }
}

const CHIP: &str = r##"component App
  state at = "none"
  action point(inside: bool, e: HoverEvent)
    at = inside ? `${e.x} ${e.y} ${e.width} ${e.height}` : "none"
  view
    column width="100%" height="100%" background-color="#ffffff" padding=20
      text width=130 line-height="30px" font-size=16 color="#000000"
        text "One two "
        text hover=point background-color="#ccddee" border="2px solid #112233" padding="0 6px"
          Star()
          text " three four five"
      text at testId="at"
component Star
  view
    image "symbol:star-fill" width=12 height=10 color="#cc0000" aria-label="Starred"
"##;

#[test]
fn a_run_paints_and_reports_its_box_in_each_line_with_its_symbol() {
    for scale in [ONE, 2 * ONE] {
        let mut window = Window::open(CHIP, scale);
        let times = (scale / ONE) as usize;
        let text = |window: &Window| {
            let controls = &window.host.frame.controls;
            let c = controls
                .iter()
                .find(|c| c.meta.test_id.as_deref() == Some("at"));
            c.unwrap().title.clone()
        };
        let (w, h) = SIZE;
        let first = |window: &Window, wanted: u32| {
            let at = |i: usize| (i % w as usize, i / w as usize);
            let places = (0..(w * h) as usize).map(at);
            let mut found = places.filter(|&(x, y)| window.pixel(x * times, y * times) == wanted);
            found.next().unwrap()
        };
        let mut controls = window.host.frame.controls.iter();
        assert!(controls.any(|c| c.name == "One two Starred three four five"));
        let enter = |window: &mut Window, at| {
            let before = window.host.hovered.clone();
            window.host.enter(at);
            if window.host.hovered != before {
                window.next();
            }
        };
        let star = first(&window, 0xcc0000);
        let mut boxes = Vec::new();
        for y in 20..140 {
            enter(&mut window, Some((24., y as f32)));
            if window.host.hovered.is_empty() {
                continue;
            }
            let at = text(&window);
            if !boxes.contains(&at) {
                boxes.push(at);
            }
        }
        assert!(
            boxes.len() >= 2 && !boxes.contains(&"none".into()),
            "{boxes:?}"
        );
        let read = |at: &String| -> [usize; 4] {
            let sides: Vec<_> = at.split(' ').map(|n| n.parse().unwrap()).collect();
            sides.try_into().unwrap()
        };
        for at in boxes.iter().map(read) {
            let [x, y, width, height] = at;
            let edge = |x: usize, y: usize| window.pixel(x * times, y * times);
            assert_eq!(edge(x + width / 2, y), 0x112233, "{at:?}");
            assert_eq!(edge(x + width / 2, y + height - 1), 0x112233, "{at:?}");
            assert_eq!(edge(x + width / 2, y + 3), 0xccddee, "{at:?}");
        }
        enter(&mut window, Some((star.0 as f32, star.1 as f32)));
        assert!(
            !window.host.hovered.is_empty(),
            "the symbol lies in its element"
        );
        enter(&mut window, None);
        assert_eq!(text(&window), "none");
        for _ in 0..3 {
            window.host.press(24., 24., true);
            window.host.press(24., 24., false);
        }
        let copied = window.host.copy_selection();
        assert_eq!(copied.as_deref(), Some("One two  three four five"));
    }
}

#[test]
fn an_action_scrolls_the_page_and_a_named_scroller() {
    let source = r##"component App
  action page
    scrollBy(0, 60)
  action named
    scrollBy("inner", 0, 90000)
  view
    column width="100%" height="100%"
      button appearance="none" press=page width="100%" height=40 background-color="#0000aa"
        text "Page"
      button appearance="none" press=named width="100%" height=40 background-color="#0000aa"
        text "Named"
      scroll document width="100%" height=120
        scroll id="inner" width="100%" height=60 flex-shrink=0
          view width="100%" height=100 background-color="#00aa00"
        view width="100%" height=200 background-color="#aa0000"
"##;
    let mut window = Window::open(source, 1);
    let tops = |window: &Window| {
        let ports = window
            .host
            .frame
            .controls
            .iter()
            .filter(|c| c.port.is_some());
        ports.map(|c| window.host.top(c.target)).collect::<Vec<_>>()
    };
    assert_eq!(tops(&window), [0, 0]);
    window.click(10., 20.);
    assert_eq!(tops(&window), [60, 0]);
    window.click(10., 60.);
    assert_eq!(tops(&window), [60, 40]);
    window.click(10., 20.);
    window.click(10., 20.);
    assert_eq!(tops(&window), [140, 40]);
}

#[test]
fn a_scroll_command_ends_only_the_fling_of_a_scroller_it_moves() {
    let page = r##"component App
  action named
    COMMAND
  view
    column width="100%" height="100%"
      button appearance="none" press=named width="100%" height=40 background-color="#0000aa"
        text "Named"
      scroll id="upper" width="100%" height=60
        view width="100%" height=5000 background-color="#00aa00"
      scroll id="lower" width="100%" height=60
        view width="100%" height=300 background-color="#aa0000"
        view id="target" width="100%" height=20 background-color="#aa0000"
        list id="rows" virtualized=true listStyle="none" width="100%" height=100 flex-shrink=0 estimated-item-height=20
          for n in range(60) key=n
            text `Row ${n}` height=20
        view width="100%" height=5000 background-color="#aa0000"
"##;
    let commands = [
        r#"scrollBy("lower", 0, 10)"#,
        r#"scrollIntoView("target")"#,
        r#"scrollIntoView("rows", 30)"#,
    ];
    let cases = commands.map(|command| [(command, 60., true), (command, 120., false)]);
    for (command, y, coasts) in cases.into_iter().flatten() {
        let mut window = Window::open(&page.replace("COMMAND", command), 1);
        for time in [0, 16, 32] {
            window.host.drag(10., y, 20., time);
        }
        window.host.release(32);
        assert!(window.host.fling.is_some());
        // The pointer would end the fling itself, so press the button from the keyboard.
        let controls = window.host.frame.controls.iter();
        let mut buttons = controls.filter(|c| c.interactive() && c.port.is_none());
        let button = buttons.next().unwrap().target;
        window.host.activate(Hit::Control(button));
        window.paint();
        window.next();
        assert_eq!(window.host.fling.is_some(), coasts, "{command} at {y}");
    }
}

#[test]
fn a_keyed_reveal_moves_the_list_to_its_row() {
    let source = r##"component App
  action start
    scrollIntoView("rows", 30, block="start", offset=7)
  action near
    scrollIntoView("rows", 10, block="nearest")
  action enter
    scrollIntoView("rows", 20, block="start", offset=7)
    focus("row-20")
  action past
    scrollIntoView("rows", 40, block="start")
    scrollBy("rows", 0, 5)
  view
    column width="100%" height="100%"
      button appearance="none" press=start width="100%" height=40 background-color="#0000aa"
        text "Start"
      button appearance="none" press=near width="100%" height=40 background-color="#0000aa"
        text "Near"
      button appearance="none" press=enter width="100%" height=40 background-color="#0000aa"
        text "Enter"
      button appearance="none" press=past width="100%" height=40 background-color="#0000aa"
        text "Past"
      list id="rows" virtualized=true listStyle="none" width="100%" height=60 estimated-item-height=30
        for n in range(60) key=n
          button appearance="none" id=`row-${n}` press=start width="100%" height=30
            text `Row ${n}`
"##;
    let mut window = Window::open(source, 1);
    let top = |window: &Window| {
        let mut controls = window.host.frame.controls.iter();
        let list = controls.find(|c| c.port.is_some()).unwrap();
        window.host.top(list.target)
    };
    assert_eq!(top(&window), 0);
    window.click(10., 20.);
    assert_eq!(top(&window), 30 * 30 + 7);
    window.click(10., 60.);
    assert_eq!(top(&window), 10 * 30);
    // The asked place wins over the smaller move that shows the focused button whole.
    window.click(10., 100.);
    assert_eq!(top(&window), 20 * 30 + 7);
    assert!(window.host.focused.is_some());
    // A later command of the same action moves on from the row.
    window.click(10., 140.);
    assert_eq!(top(&window), 40 * 30 + 5);
}

#[test]
fn a_reveal_follows_its_block_through_nested_scrollers() {
    let source = r##"component App
  action start
    scrollIntoView("target")
  action center
    scrollIntoView("target", block="center")
  action keyed
    scrollIntoView("rows", 30, block="end")
  view
    column width="100%" height="100%"
      button appearance="none" press=start width="100%" height=40 background-color="#0000aa"
        text "Start"
      button appearance="none" press=center width="100%" height=40 background-color="#0000aa"
        text "Center"
      button appearance="none" press=keyed width="100%" height=40 background-color="#0000aa"
        text "Keyed"
      scroll width="100%" height=60
        view width="100%" height=300 background-color="#00aa00"
        view id="target" width="100%" height=20 background-color="#aa0000"
        view width="100%" height=300 background-color="#00aa00"
        list id="rows" virtualized=true listStyle="none" width="100%" height=100 flex-shrink=0 estimated-item-height=20
          for n in range(60) key=n
            text `Row ${n}` height=20
"##;
    let mut window = Window::open(source, 1);
    let mut tops = |y: f32| {
        window.click(10., y);
        let controls = window.host.frame.controls.iter();
        let ports = controls.filter(|c| c.port.is_some());
        ports.map(|c| window.host.top(c.target)).collect::<Vec<_>>()
    };
    assert_eq!(tops(20.), [300, 0]);
    assert_eq!(tops(60.), [280, 0]);
    // The row ends the list, which ends at 720 in the scroller around it.
    assert_eq!(tops(100.), [720 - 60, 31 * 20 - 100]);
}

#[test]
fn group_recovery_on_wayland() {
    let mut window = Window::open(recovery::EXAMPLE, 1);
    window.host.window_focus(true);
    let target = |host: &Model, title: &str| {
        host.frame
            .controls
            .iter()
            .find(|c| c.meta.test_id.as_deref() == Some(title))
            .unwrap()
            .target
    };
    for (from, to) in recovery::MOVES {
        if from == "File 6" {
            let files = target(&window.host, "files");
            window.host.scroll_to(files, 1000.);
            window.paint();
            assert!(window.host.top(files) > 0);
        }
        let hit = Hit::Control(target(&window.host, from));
        window.host.focus(Some(hit));
        window.host.activate(hit);
        window.next();
        assert_eq!(
            window.host.focused,
            Some(Hit::Control(target(&window.host, to))),
            "{from}"
        );
    }
    assert_eq!(window.host.top(target(&window.host, "tools")), 0);

    let bold = Hit::Control(target(&window.host, "bold"));
    window.host.focus(Some(bold));
    window.host.activate(bold);
    window.host.window_focus(false);
    window.next();
    assert_eq!(window.host.focused, None);
}

#[test]
fn a_hidden_control_outside_a_group_keeps_the_focus() {
    let source = r#"component App:
  state unread = false
  action hide:
    unread = true
  view:
    column:
      button "Hide" testId="hide" aria-hidden=unread press=hide
      button "Other"
"#;
    let mut window = Window::open(source, 1);
    window.host.window_focus(true);
    let controls = &window.host.frame.controls;
    let hide = controls
        .iter()
        .find(|c| c.meta.test_id.as_deref() == Some("hide"))
        .unwrap();
    let hit = Hit::Control(hide.target);
    window.host.focus(Some(hit));
    window.host.activate(hit);
    window.next();
    assert!(window.host.frame.controls.iter().any(|c| c.hidden));
    assert_eq!(window.host.focused, Some(hit));
}

#[test]
fn keys_move_in_groups_on_wayland() {
    let mut window = Window::open(crate::desktop::groups::EXAMPLE, 1);
    window.host.window_focus(true);
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    let side = update.nodes.iter().find(|(_, n)| n.label() == Some("Side"));
    let upright = Some(accesskit::Orientation::Vertical);
    assert_eq!(side.unwrap().1.orientation(), upright);
    let mut links = update.nodes.iter();
    let link = links.find(|(_, n)| n.label() == Some("Left page"));
    assert_eq!(link.unwrap().1.role(), accesskit::Role::Link);
    window.host.focus(window.find("Before"));
    for (at, &(name, words)) in crate::desktop::groups::KEYS.iter().enumerate() {
        window.key(name);
        while name == "space" && window.find("Beta").is_some() {
            window.next();
        }
        let focused = window.host.focused;
        assert_eq!(focused, window.find(words), "{name} to {words}, step {at}");
    }
}

#[test]
fn a_toolbar_that_turns_has_the_other_arrows_on_wayland() {
    let mut window = Window::open(crate::desktop::groups::TURNS, 1);
    window.host.window_focus(true);
    window.key("Tab");
    window.key("Down");
    assert_eq!(window.host.focused, window.find("Two"));
    window.host.hover(20., 20.);
    window.next();
    for (key, name) in [("Down", "Two"), ("Right", "One")] {
        window.key(key);
        assert_eq!(window.host.focused, window.find(name), "{key} to {name}");
    }
}

#[test]
fn an_app_without_a_group_searches_for_none_on_wayland() {
    let source = r#"component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button "Add" press=add
      row role="ROLE":
        button "Other"
      text n
"#;
    for (role, searches) in [("group", false), ("toolbar", true)] {
        let mut window = Window::open(&source.replace("ROLE", role), 1);
        window.host.window_focus(true);
        for key in ["Tab", "space", "Tab", "Left", "Down", "Tab"] {
            window.key(key);
            if key == "space" {
                window.next();
            }
        }
        assert_eq!(window.host.scans.get() > 0, searches, "{role}");
    }
}

#[test]
fn a_root_list_with_built_in_keys_moves_by_its_controls_on_wayland() {
    let source = r##"component App
  state picked = -1
  action choose(n: number)
    picked = n
  view
    list virtualized=true role="ROLE" listStyle="none" estimated-item-height=48 width="100%" height="100%"
      for year, i in ["Year 0", "Year 1", "Year 2", "Year 3", "Year 4", "Year 5", "Year 6", "Year 7"] key=i
        button display="flex" press=choose(i) width="100%" height=48 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : "#445566")
          text year color="#fff" font-size=14 text-align="center"
"##;
    // The buttons of the grid are in no cell, so each is a Tab stop and the arrows stay.
    let toolbar = ["Year 0", "Year 1", "Year 2", "Year 2", "Year 1"];
    let grid = ["Year 0", "Year 0", "Year 0", "Year 0", "Year 0"];
    for (role, years) in [("toolbar", toolbar), ("grid", grid)] {
        let mut window = Window::open(&source.replace("ROLE", role), 1);
        window.host.window_focus(true);
        for (key, year) in ["Tab", "Right", "Right", "Down", "Left"].iter().zip(years) {
            window.key(key);
            let focused = window.host.focused;
            assert_eq!(focused, window.find(year), "{role}: {key} to {year}");
        }
    }
}

#[test]
fn a_toolbar_whose_controls_were_all_off_starts_again_on_wayland() {
    let source = r#"component App:
  state busy = false
  action turn:
    busy = !busy
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold" disabled=busy
        button "Italic" disabled=busy
      button "Turn" press=turn
"#;
    let mut window = Window::open(source, 1);
    window.host.window_focus(true);
    window.host.focus(window.find("Italic"));
    window.key("Tab");
    assert_eq!(window.host.focused, window.find("Turn"));
    for _ in 0..2 {
        window.key("space");
        window.next();
    }
    window.key("shift+Tab");
    assert_eq!(window.host.focused, window.find("Bold"));
}
