//! Text fields the shell hosts (LLP 1115.001 D8), against a stand-in for
//! Android's reader: a shell on the test's own thread whose field sets a
//! character half its font's size wide and a line one and a quarter of it
//! tall. What is held here is the presenter's side of the boundary: a field
//! measured by the shell during layout and no longer painted, what the
//! reader is told, what its edits, its selection, its focus and its action
//! key do, a field's identity, and that a host with no such shell (desktop
//! Linux) is as it was.
use super::*;
use crate::fields::{FieldFace, FieldMetrics};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The reader's field, stood in for, and how often layout asked it.
#[derive(Default)]
struct Shell {
    asked: AtomicUsize,
}

impl FieldMetrics for Shell {
    fn measure(&self, face: &FieldFace, text: &str, width: Option<f32>) -> [f32; 3] {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let (advance, line) = (face.size / 2.0, face.size * 1.25);
        let (mut rows, mut widest) = (0.0f32, 0.0f32);
        for row in text.split('\n') {
            let wide = row.chars().count() as f32 * advance;
            rows += match width {
                Some(most) if face.multiline && wide > most => (wide / most).ceil(),
                _ => 1.0,
            };
            widest = widest.max(wide);
        }
        [width.unwrap_or(widest), rows * line, face.size]
    }
}

/// A shell that hosts this thread's fields until the guard drops.
fn shell() -> (&'static Shell, impl Drop) {
    let shell: &'static Shell = Box::leak(Box::default());
    (shell, crate::fields::host_here(shell, 1.0))
}

/// A form: a field the app hears every edit, selection, change and submit
/// of, an email, a field the app rewrites in lower case, a numeric
/// password of four, a textarea, and a button that sets a selection.
const FORM: &str = r##"component Form
  state name = ""
  state low = ""
  state sent = ""
  state heard = ""
  action rename(value: string, e: InputEvent)
    name = value
    heard = `${heard}[${value} ${e.selectionStart}-${e.selectionEnd}]`
  action committed(value: string)
    heard = `${heard}{${value}}`
  action picked(e: InputEvent)
    heard = `${heard}<${e.selectionStart}-${e.selectionEnd}>`
  action hush(value: string)
    low = value.toLowerCase()
  action send
    sent = `sent ${name}`
  action jump
    setSelectionRange("name", 1, 2)
  view
    column width=320 height=480 background-color="#ffffff" align-items="flex-start"
      input id="name" testId="name" value=name input=rename change=committed select=picked submit=send enterkeyhint="next" placeholder="Name"
      input testId="email" type="email" autocomplete="email" enterkeyhint="done" submit=send
      input testId="low" value=low input=hush
      input testId="pin" type="password" inputmode="numeric" maxlength=4
      textarea testId="notes" rows=3
      button "Jump" press=jump testId="jump" height=30
      text `${name}|${low}|${sent}|${heard}` testId="log" height=20
"##;

/// Twelve fields with nothing bound to them, in a scroller that shows six.
const LONG: &str = r#"component Long
  derive rows = "0 1 2 3 4 5 6 7 8 9 10 11".split(" ")
  view
    scroll testId="list" width=300 height=200
      for n in rows key=n
        input testId=`f${n}` height=20
"#;

fn boot(source: &str) -> Presenter<()> {
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(source),
        (),
        (320., 480.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    settle(&mut p);
    p
}

fn settle(p: &mut Presenter<()>) {
    for _ in 0..8 {
        assert!(p.pump(p.host.now()).is_none());
        if p.dirty() {
            let _ = p.frame();
        }
    }
}

fn id(p: &Presenter<()>, name: &str) -> ViewId {
    let k = p.host().kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}

fn log(p: &Presenter<()>) -> String {
    let k = p.host().kernel();
    let node = k.node_by_key(k.find_by_test_id("log")[0]).unwrap();
    node.props.str(PropId::Text).unwrap().to_string()
}

fn tap(p: &mut Presenter<()>, name: &str) {
    let (x, y, w, h) = p.rect_of(id(p, name)).unwrap();
    p.press_at(x + w / 2.0, y + h / 2.0, p.host.now());
    settle(p);
}

/// One field of a statement.
#[derive(Debug)]
struct Told {
    id: ViewId,
    generation: i32,
    flags: i32,
    rect: [f32; 4],
    clip: [f32; 4],
    seq: i32,
    value: String,
    look: Vec<i32>,
    strings: [String; 5],
}

fn string(words: &[i32], at: usize) -> (String, usize) {
    let n = words[at] as usize;
    let bytes: Vec<u8> = (0..n)
        .map(|k| (words[at + 1 + k / 4] as u32 >> (8 * (k % 4))) as u8)
        .collect();
    (String::from_utf8(bytes).unwrap(), at + 1 + n.div_ceil(4))
}

/// A statement's words, read as the reader reads them.
fn read(words: &[i32]) -> Vec<Told> {
    let px =
        |at: usize| -> [f32; 4] { std::array::from_fn(|i| f32::from_bits(words[at + i] as u32)) };
    let mut out = Vec::new();
    let mut at = 1;
    for _ in 0..words[0] {
        let (value, look) = string(words, at + 13);
        let (placeholder, next) = string(words, look + 18);
        let (autocomplete, next) = string(words, next);
        let (family, next) = string(words, next);
        let (axes, next) = string(words, next);
        let (features, end) = string(words, next);
        out.push(Told {
            id: words[at] as ViewId,
            generation: words[at + 1],
            flags: words[at + 2],
            rect: px(at + 4),
            clip: px(at + 8),
            seq: words[at + 12],
            value,
            look: words[look..look + 18].to_vec(),
            strings: [placeholder, autocomplete, family, axes, features],
        });
        at = end;
    }
    assert_eq!(at, words.len(), "the statement is read to its end");
    out
}

#[test]
fn shared_flights_make_native_fields_inert_until_landing() {
    let (_, _guard) = shell();
    let mut p = boot(
        r#"component App
  state open = false
  action toggle
    open = not open
  view
    column
      button "Toggle" press=toggle testId="toggle"
      if open
        column sharedElement="card" width=200 height=100 -exact-layout-transition="1s linear"
          input testId="field" placeholder="Name"
      else
        view sharedElement="card" width=80 height=50 -exact-layout-transition="1s linear"
"#,
    );
    p.brush
        .replace_backend(Box::new(crate::canvas::Recorder::new()));
    p.host_mut().flights.enabled = true;
    p.frame();
    p.tap(id(&p, "toggle")).unwrap();
    p.frame();
    assert_eq!(read(&p.reader_fields(1.).unwrap())[0].flags & 2, 2);
    p.tick(1001.);
    p.frame();
    assert_eq!(read(&p.reader_fields(1.).unwrap())[0].flags & 2, 0);
}

/// The statement as it now stands, whether or not it was told before.
fn told(p: &mut Presenter<()>) -> Vec<Told> {
    p.hosted.last.clear();
    read(&p.reader_fields(1.0).expect("a statement"))
}

/// The keyboard the shell was last asked for: its state and its field.
fn keyboard(p: &mut Presenter<()>) -> Option<(i32, i32)> {
    p.tell_shell();
    let words = p.take_requests()?;
    let (mut at, mut last) = (0, None);
    while at + 3 <= words.len() {
        if words[at] == 6 {
            last = Some((words[at + 3], words[at + 4]));
        }
        at += 3 + words[at + 2] as usize;
    }
    last
}

/// Whether anything but the field's fill shows inside `name`'s content box:
/// the fill is the container's at its start, beside the text.
fn inked(p: &mut Presenter<()>, name: &str) -> bool {
    let (x, y, _, h) = p.rect_of(id(p, name)).unwrap();
    let c = {
        let k = p.host().kernel();
        k.node(id(p, name)).unwrap().field_content_rect().unwrap()
    };
    let pixmap = p.frame();
    let fill = pixmap
        .pixel((x + 8.0) as u32, (y + h / 2.0) as u32)
        .unwrap();
    let mut inked = false;
    for row in (y + c.y) as u32..(y + c.y + c.height) as u32 {
        for col in (x + c.x) as u32..(x + c.x + c.width) as u32 {
            inked |= pixmap.pixel(col, row).unwrap() != fill;
        }
    }
    inked
}

#[test]
fn a_hosted_field_receives_its_numeric_features() {
    struct Faces(std::sync::Mutex<Vec<FieldFace>>);
    impl FieldMetrics for Faces {
        fn measure(&self, face: &FieldFace, _: &str, _: Option<f32>) -> [f32; 3] {
            self.0.lock().unwrap().push(face.clone());
            [80.0, 20.0, 16.0]
        }
    }
    let shell = Box::leak(Box::new(Faces(std::sync::Mutex::new(Vec::new()))));
    let _hosting = crate::fields::host_here(shell, 1.0);
    let mut p = boot(
        r#"component App
  state mode = 0
  action next
    mode = mode + 1
  view
    column font-variant-numeric=(mode < 2 ? "tabular-nums" : "normal") font-feature-settings=(mode == 1 ? "'tnum' 0, 'zero'" : mode == 3 ? "'tnum' 1" : "normal")
      input value="1111"
      textarea value="8888"
      button "Next" press=next testId="next"
"#,
    );
    for expected in ["'tnum' 1", "'tnum' 0, 'zero' 1", "", "'tnum' 1"] {
        let fields = told(&mut p);
        assert_eq!(fields.len(), 2);
        for field in fields {
            assert_eq!(field.strings[4], expected, "the displayed field's features");
        }
        let faces = std::mem::take(&mut *shell.0.lock().unwrap());
        assert!(!faces.is_empty(), "layout must ask with the new features");
        assert!(faces.iter().any(|f| f.multiline));
        assert!(faces.iter().any(|f| !f.multiline));
        for face in faces {
            assert_eq!(face.features, expected, "the measured field's features");
        }
        tap(&mut p, "next");
    }
}

#[test]
fn a_hosted_field_is_measured_by_the_shell_during_layout() {
    let (shell, _hosting) = shell();
    let mut p = boot(FORM);
    assert!(
        shell.asked.load(Ordering::Relaxed) > 0,
        "the boot layout asked the shell's field"
    );
    // Twenty characters of 8 px and a line of 20, in Material's filled
    // field (16 in on every side, 56 tall at least); a textarea's three rows.
    let (_, _, w, h) = p.rect_of(id(&p, "name")).unwrap();
    assert_eq!((w, h), (160.0 + 32.0, 56.0));
    let (_, _, w, h) = p.rect_of(id(&p, "notes")).unwrap();
    assert_eq!((w, h), (160.0 + 32.0, 60.0 + 32.0));
    // The device's font scale is the field's own font's too: 16 by 1.5.
    let device = Device {
        night: false,
        font_scale: 1.5,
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
    settle(&mut p);
    let (_, _, w, h) = p.rect_of(id(&p, "name")).unwrap();
    assert_eq!((w, h), (240.0 + 32.0, 30.0 + 32.0));
    assert_eq!(told(&mut p)[0].look[11], 24f32.to_bits() as i32);
}

#[test]
fn inputmode_keyboard_hint_applies_to_text_inputs_only() {
    let (_shell, _hosting) = shell();
    let mut p = boot(
        r#"component App
  view
    column
      input type="text" inputmode="decimal" testId="amount"
      input type="text" inputmode="numeric" testId="otp"
      input type="text" inputmode="tel" testId="phoneText"
      input type="number" testId="number"
      input type="tel" testId="phone"
      input type="password" inputmode="decimal" testId="passwordDecimal"
      input type="password" inputmode="numeric" testId="passwordNumeric"
      input type="text" testId="plain"
      textarea inputmode="decimal" testId="notes"
"#,
    );
    let fields = read(&p.reader_fields(1.0).unwrap());
    for (name, marked, expected_keyboard) in [
        ("amount", true, 5),
        ("otp", true, 4),
        ("phoneText", true, 3),
        ("number", false, 5),
        ("phone", false, 3),
        ("passwordDecimal", false, 5),
        ("passwordNumeric", false, 4),
        ("plain", false, 0),
        ("notes", true, 5),
    ] {
        let field = fields
            .iter()
            .find(|field| field.id == id(&p, name))
            .unwrap();
        assert_eq!(field.look[0] & KEYBOARD_HINT != 0, marked, "{name}");
        assert_eq!(field.look[1], expected_keyboard, "{name} keyboard");
    }
}

#[test]
fn the_reader_is_told_each_field_its_box_and_its_keyboard() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    let words = p.reader_fields(1.0).expect("the first statement is whole");
    assert_eq!(
        p.reader_fields(1.0),
        None,
        "told once, while nothing changes"
    );
    let fields = read(&words);
    let names = ["name", "email", "low", "pin", "notes"];
    let ids: Vec<ViewId> = names.iter().map(|n| id(&p, n)).collect();
    assert_eq!(fields.iter().map(|f| f.id).collect::<Vec<_>>(), ids);
    // Its content box, inside the container this host paints, unclipped.
    let (x, y, _, _) = p.rect_of(ids[0]).unwrap();
    let name = &fields[0];
    assert_eq!((name.generation, name.flags, name.seq), (0, 1, 0));
    // Under its label (its placeholder): 24 down, 8 above the foot.
    assert_eq!(name.rect, [x + 16.0, y + 24.0, 160.0, 24.0]);
    assert!(name.clip[2] < 0.0, "no clip: {:?}", name.clip);
    assert_eq!(name.value, "");
    // Enter submits and another field follows; the key says Next.
    assert_eq!(&name.look[..6], &[128 | 256, 0, 0, 4, -1, 0]);
    assert_eq!(name.look[11], 16f32.to_bits() as i32, "its font, pixels");
    assert_eq!(name.look[12], 400);
    assert_eq!(
        name.strings,
        [
            "Name".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new()
        ]
    );
    // An email's keyboard, Done, and autofill's hint.
    assert_eq!(&fields[1].look[..4], &[128 | 256, 1, 0, 2]);
    assert_eq!(fields[1].strings[1], "email");
    // A password of four digits; a textarea, which nothing follows.
    assert_eq!(&fields[3].look[..5], &[2 | 256, 4, 0, 0, 4]);
    assert_eq!(fields[4].look[0], 1);
}

#[test]
fn a_hosted_fields_face_belongs_to_its_plan() {
    let (_shell, _hosting) = shell();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/fixtures/fonts");
    let plan = |file: &str| {
        let source = format!(
            r#"font "Field"
  400 = "assets/{file}"
component App
  view
    column width=320 height=200
      input testId="f" font-family="Field"
"#
        );
        contract::compile_path_source(&assets.join("field-font.contract"), &source)
            .unwrap()
            .encode()
    };
    let boot_plan = |plan: &[u8]| {
        let (mut p, error) = Presenter::boot_with_fixture_fonts(
            plan,
            (),
            (320., 480.),
            1.,
            assets.clone(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        settle(&mut p);
        p
    };
    let file = |name: &str| {
        format!(
            "{}#0",
            assets
                .join("assets")
                .join(name)
                .canonicalize()
                .unwrap()
                .display()
        )
    };
    let first = plan("DejaVuSans.ttf");
    let second = plan("DejaVuSans-Bold.ttf");
    let mut original = boot_plan(&first);
    assert_eq!(told(&mut original)[0].strings[2], file("DejaVuSans.ttf"));
    let mut reloaded = boot_plan(&first);
    assert_eq!(
        reloaded.reload_module(&second, (), None, false).unwrap(),
        ReloadResult::Applied(None)
    );
    settle(&mut reloaded);
    assert_eq!(
        told(&mut reloaded)[0].strings[2],
        file("DejaVuSans-Bold.ttf")
    );
    let mut fresh = boot_plan(&second);
    assert_eq!(told(&mut fresh)[0].strings[2], file("DejaVuSans-Bold.ttf"));
    assert_eq!(told(&mut original)[0].strings[2], file("DejaVuSans.ttf"));
}

#[test]
fn a_hosted_fields_text_is_the_shells_to_draw() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.reader_fields(1.0);
    let name = id(&p, "name");
    p.reader_field_edited(name, (0, 1), "hello", (5, 5), 1.0);
    assert_eq!(p.field_text(name), "hello");
    // The label floats as the field fills, in 150 ms.
    let _ = p.frame();
    let now = p.host().now();
    p.clock(now + 200.);
    assert!(
        !inked(&mut p, "name"),
        "nothing of the text is painted here, and its label floats above it"
    );
    assert!(!inked(&mut p, "email"), "nor a placeholder's");
}

#[test]
fn an_edit_is_the_fields_text_and_the_app_answers_it_by_its_number() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let (name, low) = (id(&p, "name"), id(&p, "low"));
    // A finger tapped the field: the presenter hears of the focus.
    p.reader_field_focused(name, 0, true, 1.0);
    assert_eq!(p.focus(), Some(name));
    assert_eq!(
        keyboard(&mut p),
        Some((1, name as i32)),
        "that field's keyboard"
    );
    // The person types (the keyboard still composing it): `input` fires as
    // the text composes, with the caret.
    p.reader_field_edited(name, (0, 1), "ab", (2, 2), 2.0);
    assert_eq!(log(&p), "ab|||[ab 2-2]");
    // The app's commit set the value the field holds. The statement
    // answers edit 1 with that same text, which the reader leaves alone:
    // its composition and its selection stand.
    let after = told(&mut p);
    assert_eq!((after[0].seq, after[0].value.as_str()), (1, "ab"));
    // The same text with the caret elsewhere is no edit to the app.
    p.reader_field_edited(name, (0, 2), "ab", (1, 1), 3.0);
    assert_eq!(log(&p), "ab|||[ab 2-2]");
    assert_eq!(told(&mut p)[0].seq, 2);
    // A range the person selects fires `select`; a caret does not.
    p.reader_field_selected(name, 0, (0, 2), 4.0);
    p.reader_field_selected(name, 0, (2, 2), 5.0);
    assert_eq!(log(&p), "ab|||[ab 2-2]<0-2>");
    // A field whose value the app rewrites: the statement answers the
    // edit with another text, which the reader's field takes.
    p.reader_field_edited(low, (0, 1), "AB", (2, 2), 6.0);
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (1, "ab"));
    p.reader_field_edited(low, (0, 2), "abC", (3, 3), 7.0);
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (2, "abc"));
    // A command's selection is told by its revision, once.
    assert_eq!(&after[0].look[15..], &[0, 0, 0]);
    tap(&mut p, "jump");
    p.run_commands(<()>::default);
    assert_eq!(&told(&mut p)[0].look[15..], &[1, 1, 2]);
    // What a reader says of a generation the presenter moved on from is
    // dropped, and the field starts over.
    p.hosted_renewed(&[name]);
    p.reader_field_edited(name, (0, 3), "stale", (5, 5), 8.0);
    let after = told(&mut p);
    assert_eq!((after[0].generation, after[0].seq), (1, 0));
    let heard = "ab|abc||[ab 2-2]<0-2><1-2>";
    assert_eq!(log(&p), heard, "the command's `select`, and no `input`");
}

#[test]
fn a_presenter_edit_tells_the_hosted_field_where_to_put_the_caret() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let name = id(&p, "name");
    for (value, end) in [("Fern", 4), ("🍃ab", 4), ("", 0)] {
        let packet = |p: &mut Presenter<()>| told(p).into_iter().find(|f| f.id == name).unwrap();
        let rev = packet(&mut p).look[15];
        p.type_text(name, value).unwrap();
        let field = packet(&mut p);
        assert_eq!(field.value, value);
        assert_eq!(field.look[15], rev + 2);
        assert_eq!(&field.look[16..], &[end, end]);
    }
}

#[test]
fn an_input_handler_can_replace_the_value_before_the_reader_takes_the_caret() {
    let (_shell, _hosting) = shell();
    let mut p = boot(&FORM.replace("name = value", "name = `!${value}`"));
    p.serve_requests();
    p.reader_fields(1.);
    let name = id(&p, "name");
    p.type_text(name, "Fern").unwrap();
    let field = told(&mut p).into_iter().find(|f| f.id == name).unwrap();
    assert_eq!(field.value, "!Fern");
    assert_eq!(&field.look[16..], &[5, 5]);
}

/// LLP 1115.000 §5, ruling 6: the app hears `input` at every change, the
/// composing text included, and a value it writes meanwhile is held, the
/// last one, until the composition ends.
#[test]
fn a_value_the_app_writes_while_a_field_composes_is_held_until_it_ends() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let low = id(&p, "low");
    p.reader_field_focused(low, 0, true, 1.0);
    // The keyboard marks "A": the reader says the field composes, then
    // the edit. The app hears it and writes "a", which is not told: the
    // statement answers the edit with the field's own text, so the reader
    // replaces nothing and the composition stands.
    p.reader_field_composing(low, 0, true, "A");
    p.reader_field_edited(low, (0, 1), "A", (1, 1), 2.0);
    assert!(log(&p).starts_with("|a|"), "the app heard it: {}", log(&p));
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (1, "A"));
    // Each change of the marked text is heard, and each value held.
    p.reader_field_edited(low, (0, 2), "AB", (2, 2), 3.0);
    assert!(log(&p).starts_with("|ab|"), "{}", log(&p));
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (2, "AB"));
    // The keyboard commits the word with a space: the composition ended,
    // said before the edit that ended it. The app hears that text, and
    // the statement then says the value the app shows, the last it wrote.
    p.reader_field_composing(low, 0, false, "AB ");
    p.reader_field_edited(low, (0, 3), "AB ", (3, 3), 4.0);
    assert!(log(&p).starts_with("|ab |"), "{}", log(&p));
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (3, "ab "));
    // The next word composes, and its composition is cancelled as it
    // stands (the keyboard put away): no edit follows, and the held value
    // is told all the same.
    p.reader_field_composing(low, 0, true, "ab C");
    p.reader_field_edited(low, (0, 4), "ab C", (4, 4), 5.0);
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (4, "ab C"));
    p.reader_field_composing(low, 0, false, "ab C");
    let after = told(&mut p);
    assert_eq!((after[2].seq, after[2].value.as_str()), (4, "ab c"));
    // A field renewed for another item composes nothing, and what the
    // reader says of the generation before is dropped.
    p.reader_field_composing(low, 0, true, "ab cD");
    p.hosted_renewed(&[low]);
    p.reader_field_composing(low, 0, true, "stale");
    let after = told(&mut p);
    assert_eq!((after[2].generation, after[2].value.as_str()), (1, "ab c"));
}

#[test]
fn the_action_key_does_what_it_says() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let (name, email, low) = (id(&p, "name"), id(&p, "email"), id(&p, "low"));
    p.reader_field_focused(name, 0, true, 1.0);
    p.reader_field_edited(name, (0, 1), "Ann", (3, 3), 2.0);
    // Next: Enter commits and submits, then the next field has the focus
    // and the keyboard.
    p.reader_field_action(name, 0, field_action::NEXT, 3.0);
    assert_eq!(log(&p), "Ann||sent Ann|[Ann 3-3]{Ann}");
    assert_eq!(p.focus(), Some(email));
    assert_eq!(keyboard(&mut p), Some((1, email as i32)));
    // Done: submits and leaves the field, which puts the keyboard away.
    p.reader_field_action(email, 0, field_action::DONE, 4.0);
    assert_eq!(p.focus(), None);
    assert_eq!(keyboard(&mut p), Some((0, 0)));
    // Tab is the page's own: the next stop, and back.
    p.reader_field_focused(email, 0, true, 5.0);
    p.reader_field_action(email, 0, field_action::TAB, 6.0);
    assert_eq!(p.focus(), Some(low));
    p.reader_field_action(low, 0, field_action::BACKTAB, 7.0);
    assert_eq!(p.focus(), Some(email));
    // A hardware keyboard's Enter with no action of its own leaves the
    // focus where it is.
    p.reader_field_action(email, 0, field_action::ENTER, 8.0);
    assert_eq!(p.focus(), Some(email));
}

/// LLP 1115.000 D9.2: a textarea's action key (its `enterkeyhint`) is
/// Enter to its `key` handlers, and a new line unless one prevents it.
#[test]
fn a_textareas_action_key_is_enter_then_a_new_line() {
    let (_shell, _hosting) = shell();
    let mut p = boot(
        r#"component Chat
  state draft = ""
  state sent = ""
  action edit(v: string)
    draft = v
  action keyed(k: string, e: KeyboardEvent)
    if k == "Enter" and not e.shiftKey and draft == "send"
      preventDefault()
      sent = draft
  view
    column width=320 height=480
      textarea testId="composer" value=draft input=edit key=keyed enterkeyhint="send"
      text `${draft}|${sent}` testId="log" height=20
"#,
    );
    p.serve_requests();
    p.reader_fields(1.0);
    let composer = id(&p, "composer");
    p.reader_field_focused(composer, 0, true, 1.0);
    p.reader_field_edited(composer, (0, 1), "abc", (3, 3), 2.0);
    p.reader_field_selected(composer, 0, (1, 2), 2.5);
    // Not prevented: a new line for the selection, which the reader's
    // field takes with the caret after it, and the keyboard stays.
    p.reader_field_action(composer, 0, field_action::SEND, 3.0);
    assert_eq!(log(&p), "a\nc|");
    let after = told(&mut p);
    assert_eq!((after[0].seq, after[0].value.as_str()), (1, "a\nc"));
    assert_eq!(&after[0].look[15..], &[1, 2, 2]);
    assert_eq!(p.focus(), Some(composer));
    // Prevented: the handler sends, and nothing is typed.
    p.reader_field_edited(composer, (0, 2), "send", (4, 4), 4.0);
    p.reader_field_action(composer, 0, field_action::SEND, 5.0);
    assert_eq!(log(&p), "send|send");
    assert_eq!(p.focus(), Some(composer));
}

#[test]
fn a_touch_in_a_hosted_field_is_the_fields() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    let name = id(&p, "name");
    let (x, y, w, h) = p.rect_of(name).unwrap();
    assert_eq!(
        p.reader_under(x + w / 2.0, y + h / 2.0, 1.0)[2],
        name as i32
    );
    let (x, y, w, h) = p.rect_of(id(&p, "jump")).unwrap();
    assert_eq!(
        p.reader_under(x + w / 2.0, y + h / 2.0, 1.0)[2],
        0,
        "a button"
    );
}

#[test]
fn a_field_keeps_its_identity_while_its_node_lives() {
    let (_shell, _hosting) = shell();
    let mut p = boot(LONG);
    let (list, first) = (id(&p, "list"), id(&p, "f0"));
    let before = told(&mut p);
    assert_eq!(before.len(), 12);
    assert_eq!((before[0].id, before[0].flags & 1), (first, 1));
    assert_eq!(
        before[0].clip,
        [0.0, 0.0, 300.0, 200.0],
        "its scroller's port"
    );
    let at = before[0].rect;
    p.reader_field_edited(first, (0, 1), "kept", (2, 2), 1.0);
    // Its row scrolls out of the port: the field is still the reader's,
    // the same one, with the text typed into it.
    assert_eq!(p.scroll_to(list, (0.0, 150.0)), Some((0.0, 150.0)));
    settle(&mut p);
    let out = told(&mut p);
    assert_eq!((out[0].id, out[0].generation, out[0].seq), (first, 0, 1));
    assert_eq!(out[0].value, "kept");
    if out[0].flags & 1 != 0 {
        assert_eq!(out[0].rect[1], at[1] - 150.0, "above the port");
    }
    // And back: where it was.
    p.scroll_to(list, (0.0, 0.0));
    settle(&mut p);
    let back = told(&mut p);
    assert_eq!((back[0].generation, back[0].seq), (0, 1));
    assert_eq!((back[0].rect, back[0].value.as_str()), (at, "kept"));
    assert_eq!(p.field_selection(first).start, 2, "and its caret");
    // Its node renewed for another row's item (LLP 1078): another field.
    p.hosted_renewed(&[first]);
    let renewed = told(&mut p);
    assert_eq!((renewed[0].generation, renewed[0].seq), (1, 0));
    assert_eq!(renewed[0].value, "", "nothing of the last item's text");
    // A field whose node is gone leaves the statement.
    assert_eq!(renewed.len(), 12);
}

#[test]
fn desktop_linux_hosts_nothing_and_paints_its_fields() {
    // No shell on this thread: the host every other test of this crate runs.
    assert!(crate::fields::hosting().is_none());
    let mut p = boot(FORM);
    p.serve_requests();
    let name = id(&p, "name");
    assert_eq!(p.reader_fields(1.0), None, "no field is told");
    let (x, y, w, h) = p.rect_of(name).unwrap();
    assert_eq!(p.reader_under(x + w / 2.0, y + h / 2.0, 1.0)[2], 0);
    // A press focuses it, and the keyboard asked is this host's own.
    tap(&mut p, "name");
    assert_eq!(p.focus(), Some(name));
    assert_eq!(keyboard(&mut p), Some((1, 0)));
    // What a reader would say of a field is nobody's here.
    p.reader_field_edited(name, (0, 1), "nobody", (6, 6), 1.0);
    assert_eq!(p.field_text(name), "");
    // Keys type into it, one at a time, and its text is painted.
    p.key(Some('h'), false, 2.0);
    p.key(Some('i'), false, 3.0);
    assert_eq!(log(&p), "hi|||[h 1-1][hi 2-2]");
    assert!(inked(&mut p, "name"), "the painter draws the field's text");
}

#[test]
#[cfg(not(windows))]
fn scroll_end_distinguishes_field_navigation_from_keyboard_insets() {
    let (_shell, _hosting) = shell();
    for displayed in [false, true] {
        let mut p = boot(
            r#"component App
  state order = ""
  action moved(x: number, y: number)
    order = `${order}s`
  action ended
    order = `${order}e`
  view
    main viewport-fit="cover" width="100%" height="100%" display="flex" flex-direction="column"
      scroll testId="port" flex=1 width="100%" scroll=moved scrollend=ended
        input testId="first" height=40
        box height=600
        input testId="last" height=40
"#,
        );
        let window = Window {
            size: (320., 480.),
            ..Window::default()
        };
        assert_eq!(p.set_window(window), None);
        let acknowledge = |p: &mut Presenter<()>| {
            if displayed {
                let frame = p.display_frame().unwrap();
                assert!(p.display_complete(&frame));
            }
        };
        acknowledge(&mut p);
        p.reader_fields(1.);
        let (port, first, last) = (id(&p, "port"), id(&p, "first"), id(&p, "last"));
        p.reader_field_focused(first, 0, true, 0.);
        p.reader_field_action(first, 0, field_action::NEXT, 0.);
        assert_eq!(p.focus(), Some(last));
        assert!(p.scroll_of(port).1 > 0.);
        acknowledge(&mut p);
        p.pump(0.);
        assert_eq!(
            p.host.runner().slot("order"),
            Some(&exact_runner::Value::str("se"))
        );
        let before = p.scroll_of(port);
        let typing = Window {
            keyboard: [0., 0., 200., 0.],
            ..window
        };
        assert_eq!(p.set_window(typing), None);
        acknowledge(&mut p);
        acknowledge(&mut p);
        assert!(p.scroll_of(port).1 > before.1);
        p.pump(0.);
        assert_eq!(
            p.host.runner().slot("order"),
            Some(&exact_runner::Value::str("ses"))
        );
        assert_eq!(p.timer_due_ms(), None);
        p.reader_field_action(last, 0, field_action::PREVIOUS, 0.);
        assert_eq!(p.focus(), Some(first));
        assert_eq!(p.scroll_of(port).1, 0.);
        acknowledge(&mut p);
        p.pump(0.);
        assert_eq!(
            p.host.runner().slot("order"),
            Some(&exact_runner::Value::str("sesse"))
        );
        assert_eq!(p.window(), Some(&typing));
    }
}

#[test]
fn a_hosted_field_accepts_agent_arrows_without_painted_geometry() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    let notes = id(&p, "notes");
    p.set_focus(Some(notes), 0.);
    for name in ["a", "b", "c", "ArrowLeft", "X"] {
        p.type_key(notes, name, name, true, false).unwrap();
        p.type_key(notes, name, name, false, false).unwrap();
    }
    assert!(!p.brush.field_text.contains_key(&notes));
    assert_eq!(p.field_text(notes), "abXc");
    for (name, at) in [("ArrowRight", 4), ("Home", 0), ("End", 4)] {
        p.type_key(notes, name, name, true, false).unwrap();
        p.type_key(notes, name, name, false, false).unwrap();
        assert_eq!(p.field_selection(notes).start, at, "{name}");
    }
    p.hold_modifier("ShiftLeft", true);
    p.type_key(notes, "ArrowLeft", "ArrowLeft", true, false)
        .unwrap();
    p.type_key(notes, "ArrowLeft", "ArrowLeft", false, false)
        .unwrap();
    p.hold_modifier("ShiftLeft", false);
    assert_eq!(
        (p.field_selection(notes).start, p.field_selection(notes).end),
        (3, 4)
    );
}

#[test]
fn a_hosted_field_keeps_scalar_steps_for_agent_edits() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    for name in ["name", "notes"] {
        let field = id(&p, name);
        p.type_text(field, "e\u{301}").unwrap();
        for (key, at) in [("ArrowLeft", 1), ("Home", 0)] {
            p.type_key(field, key, key, true, false).unwrap();
            p.type_key(field, key, key, false, false).unwrap();
            assert_eq!(p.field_selection(field).start, at, "{name} {key}");
        }
        p.type_key(field, "Delete", "Delete", true, false).unwrap();
        p.type_key(field, "Delete", "Delete", false, false).unwrap();
        assert_eq!(p.field_text(field), "\u{301}", "{name}");
    }
}

#[test]
fn a_finger_on_a_hosted_field_puts_android_back_in_touch_mode() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    (p.brush.touch_mode, p.brush.pointer_modality) = (true, false);
    p.set_pointer_kind(crate::presenter::PointerKind::Touch);
    let field = id(&p, "name");
    p.reader_field_input(field, 0, 1);
    p.reader_field_focused(field, 0, true, 1.0);
    assert!(p.brush.pointer_modality);
    // The app moving the focus from the field shows no ring there.
    let jump = id(&p, "jump");
    assert!(p.set_focus(Some(jump), 2.0).is_none());
    assert_eq!(p.brush.ringless, Some(jump));
    p.reader_field_input(field, 0, 2);
    assert!(
        !p.brush.pointer_modality,
        "hardware input leaves touch mode"
    );
    p.reader_field_focused(field, 0, true, 3.0);
    assert!(
        !p.brush.pointer_modality,
        "a focus report preserves modality"
    );
    p.reader_field_input(field, 0, 1);
    assert!(
        p.brush.pointer_modality,
        "a touch in an already focused field"
    );
    p.reader_field_input(field, 0, 0);
    assert!(p.brush.pointer_modality, "the IME keeps touch mode");
    p.reader_field_input(field, 1, 2);
    assert!(
        p.brush.pointer_modality,
        "stale field input changes nothing"
    );
}

/// A person's input to the focused field is later than a `focus()` still
/// waiting for its node to land, and supersedes it.
#[test]
fn input_to_a_hosted_field_supersedes_a_focus_waiting_for_landing() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let field = id(&p, "name");
    p.reader_field_focused(field, 0, true, 1.0);
    assert_eq!(p.focus(), Some(field));
    let email = id(&p, "email");
    let waiting = p.host().kernel().node(email).map(|n| n.key);
    p.host_mut().flights.focus = waiting;
    p.reader_field_input(field, 1, 1);
    assert_eq!(p.host().flights.focus, waiting, "stale field input");
    p.reader_field_input(field, 0, 1);
    assert_eq!(p.host().flights.focus, None);
}

/// A hosted edit is told after the platform's field made it: its
/// `beforeinput` runs first, and one it prevents never reaches the app, so
/// the next statement answers the edit with the text from before, which
/// the reader's field takes. A caret the person moves is a `selectionchange`.
#[test]
fn a_hosted_edit_asks_beforeinput_and_a_caret_move_is_a_selectionchange() {
    let (_shell, _hosting) = shell();
    let mut p = boot(
        r#"component Guarded
  state body = "ab"
  state heard = ""
  action before(e: InputEvent)
    heard = `${heard}(${e.inputType} ${match e.data { case some(data) => data, case none => "null" }} ${e.cancelable})`
    if e.data == some("x")
      preventDefault()
  action edited(value: string)
    body = value
  action moved(e: InputEvent)
    heard = `${heard}<${e.selectionStart}-${e.selectionEnd}>`
  view
    column width=320 height=480
      input testId="field" value=body beforeinput=before input=edited selectionchange=moved
      text heard testId="log" height=20
"#,
    );
    p.serve_requests();
    p.reader_fields(1.0);
    let field = id(&p, "field");
    p.reader_field_focused(field, 0, true, 1.0);
    p.run_commands(<()>::default);
    let heard = log(&p);
    p.reader_field_edited(field, (0, 1), "abc", (3, 3), 2.0);
    p.run_commands(<()>::default);
    assert_eq!(p.field_text(field), "abc");
    assert_eq!(log(&p), format!("{heard}(insertText c true)<3-3>"));
    p.reader_field_edited(field, (0, 2), "abxc", (3, 3), 3.0);
    p.run_commands(<()>::default);
    assert_eq!(
        p.field_text(field),
        "abc",
        "a prevented edit reaches no one"
    );
    let after = told(&mut p);
    assert_eq!((after[0].seq, after[0].value.as_str()), (2, "abc"));
    p.reader_field_edited(field, (0, 3), "ac", (1, 1), 4.0);
    p.run_commands(<()>::default);
    assert_eq!(p.field_text(field), "ac");
    let heard = format!(
        "{heard}(insertText c true)<3-3>(insertText x true)(deleteContentBackward null true)<1-1>"
    );
    assert_eq!(log(&p), heard);
    // The caret moves with the text unchanged, told either way.
    p.reader_field_selected(field, 0, (0, 0), 5.0);
    p.run_commands(<()>::default);
    p.reader_field_edited(field, (0, 4), "ac", (2, 2), 6.0);
    p.run_commands(<()>::default);
    assert_eq!(log(&p), format!("{heard}<0-0><2-2>"));
}

#[test]
fn rtl_hosted_fields_carry_direction_and_physical_alignment() {
    let (_shell, _guard) = shell();
    for direction in ["rtl", "ltr"] {
        let source = format!(
            r#"component App
  view
    column direction="{direction}"
      input value="hello" testId="start"
      input value="hello" direction="ltr" testId="own"
      input value="hello" text-align="left" testId="left"
"#
        );
        let mut p = boot(&source);
        let fields = told(&mut p);
        let rtl = direction == "rtl";
        assert_eq!(fields[0].look[0] & 512 != 0, rtl);
        assert_eq!(fields[0].look[5], if rtl { 2 } else { 0 });
        assert_eq!(fields[1].look[0] & 512, 0);
        assert_eq!(fields[1].look[5], 0);
        assert_eq!(fields[2].look[0] & 512 != 0, rtl);
        assert_eq!(fields[2].look[5], 0);
    }
}

/// Replacing the host can retain view ids, so hosted fields advance their
/// generation, clear pending composition, and reject old-tree callbacks while
/// still emitting an empty statement when the new tree has no fields.
#[test]
fn reloading_a_host_advances_hosted_field_generations_and_clears_composing() {
    let (_shell, _hosting) = shell();
    let mut p = boot(FORM);
    p.serve_requests();
    p.reader_fields(1.0);
    let name = id(&p, "name");
    p.reader_field_focused(name, 0, true, 1.0);
    p.reader_field_edited(name, (0, 1), "before", (6, 6), 2.0);
    tap(&mut p, "jump");
    p.run_commands(<()>::default);
    let before = told(&mut p);
    assert_eq!(
        (before[0].id, before[0].generation, before[0].seq),
        (name, 0, 1)
    );
    assert_eq!(&before[0].look[15..], &[1, 1, 2]);
    // Reload the same component so `RetainedViews` keeps `name`'s ViewId.
    let next_plan =
        crate::test_plan(&FORM.replace("placeholder=\"Name\"", "placeholder=\"Updated\""));
    assert_eq!(
        p.reload_module(&next_plan, (), None, false).unwrap(),
        ReloadResult::Applied(None)
    );
    settle(&mut p);
    assert_eq!(
        id(&p, "name"),
        name,
        "reload retains the hosted field's ViewId"
    );
    // In-flight callbacks from the old tree carry generation 0 and are dropped.
    p.reader_field_composing(name, 0, true, "stale");
    p.reader_field_edited(name, (0, 2), "stale", (5, 5), 3.0);
    p.reader_field_focused(name, 0, true, 3.0);
    p.reader_field_selected(name, 0, (0, 5), 3.0);
    p.reader_field_action(name, 0, field_action::NEXT, 3.0);
    assert!(!p.hosted_composing());
    assert_eq!(p.field_text(name), "before");
    // Without clearing `hosted.last`, the bumped generation emits a statement
    // so the shell renews its EditText and resets seq/selection.
    let words = p
        .reader_fields(1.0)
        .expect("generation bump emits statement");
    let after = read(&words);
    assert_eq!(
        (
            after[0].id,
            after[0].generation,
            after[0].seq,
            after[0].value.as_str()
        ),
        (name, 1, 0, "before")
    );
    assert_eq!(&after[0].look[15..], &[0, 0, 0]);
    // Callbacks carrying the new generation are accepted.
    p.reader_field_composing(name, 1, true, "wip");
    assert!(p.hosted_composing());
    p.reader_field_edited(name, (1, 1), "wip", (3, 3), 4.0);
    assert_eq!(p.field_text(name), "wip");
    // Direct `replaced()` clears any active composition and bumps generation again.
    p.replaced();
    assert!(!p.hosted_composing());
    let words = p.reader_fields(1.0).expect("second bump emits statement");
    let after = read(&words);
    assert_eq!(
        (after[0].generation, after[0].seq, after[0].value.as_str()),
        (2, 0, "wip")
    );
    // Reloading to a tree with no fields still tells the shell to release them.
    let empty_plan = crate::test_plan("component Empty\n  view\n    text \"done\"\n");
    assert_eq!(
        p.reload_module(&empty_plan, (), None, false).unwrap(),
        ReloadResult::Applied(None)
    );
    settle(&mut p);
    assert_eq!(p.reader_fields(1.0), Some(vec![0]));
}

/// Explicit `color="inherit"` / `color="unset"` on native fields overrides
/// `FieldText` and `GrayText` across hosted `EditText`, Material value fields
/// (`select`), and disabled painted fields.
#[test]
fn native_fields_honor_explicit_color_inherit_and_unset() {
    if !crate::presenter::control::material_tests::material_process() {
        return;
    }
    const SOURCE: &str = r##"component App
  view
    column width=320 height=600 background-color="#ffffff" color="#cc0000"
      input value="IIIIIIII" disabled=true font-size=24 testId="off-def"
      input value="IIIIIIII" disabled=true color="inherit" font-size=24 testId="off-inh"
      input value="IIIIIIII" disabled=true color="unset" font-size=24 testId="off-uns"
      select value="a" font-size=24 testId="sel-def"
        option value="a" "IIIIIIII"
      select value="a" disabled=true font-size=24 testId="sel-off-def"
        option value="a" "IIIIIIII"
      select value="a" color="inherit" font-size=24 testId="sel-inh"
        option value="a" "IIIIIIII"
      select value="a" disabled=true color="inherit" font-size=24 testId="sel-off-inh"
        option value="a" "IIIIIIII"
      select value="a" color="unset" font-size=24 testId="sel-uns"
        option value="a" "IIIIIIII"
"##;
    let mut painted = boot(SOURCE);
    let shot = painted.frame();
    let mut has_red = |name: &str| {
        let view = id(&painted, name);
        let (x, y, w, h) = painted.rect_of(view).unwrap();
        let (x0, y0) = (x.max(0.0) as u32, y.max(0.0) as u32);
        let (x1, y1) = (
            ((x + w) as u32).min(shot.width()),
            ((y + h) as u32).min(shot.height()),
        );
        (y0..y1).any(|py| {
            (x0..x1).any(|px| {
                let c = shot.pixel(px, py).unwrap();
                c.red() > c.blue().saturating_add(60)
            })
        })
    };
    assert!(
        !has_red("off-def"),
        "omitted color on disabled input uses GrayText"
    );
    assert!(
        has_red("off-inh"),
        "disabled input with color=inherit keeps ancestor ink"
    );
    assert!(
        has_red("off-uns"),
        "disabled input with color=unset keeps ancestor ink"
    );
    assert!(
        !has_red("sel-def"),
        "omitted color on Material select uses FieldText"
    );
    assert!(
        !has_red("sel-off-def"),
        "omitted color on disabled Material select uses GrayText"
    );
    assert!(
        has_red("sel-inh"),
        "Material select with color=inherit keeps ancestor ink"
    );
    assert!(
        has_red("sel-off-inh"),
        "disabled Material select with color=inherit keeps ancestor ink"
    );
    assert!(
        has_red("sel-uns"),
        "Material select with color=unset keeps ancestor ink"
    );
    drop(has_red);
    drop(painted);

    // Hosted Android `EditText` ink words.
    let (_shell, _hosting) = shell();
    let mut hosted = boot(
        r##"component App
  view
    column width=320 height=480 color="#cc0000"
      input value="a" testId="h-def"
      input value="b" disabled=true testId="h-off-def"
      input value="c" color="inherit" testId="h-inh"
      input value="d" disabled=true color="inherit" testId="h-off-inh"
      input value="e" color="unset" testId="h-uns"
"##,
    );
    let fields = told(&mut hosted);
    let _roles = hosted.host.runner().bind_roles();
    let role_argb = |name: &str| {
        let c = crate::paint::rgba(ColorValue::Role(roles::role(name).unwrap()).resolve(false));
        argb(c)
    };
    let red = argb([0xcc, 0x00, 0x00, 0xff]);
    assert_eq!(fields[0].look[6], role_argb("FieldText"));
    assert_eq!(fields[1].look[6], role_argb("GrayText"));
    assert_eq!(fields[2].look[6], red);
    assert_eq!(fields[3].look[6], red);
    assert_eq!(fields[4].look[6], red);
}
