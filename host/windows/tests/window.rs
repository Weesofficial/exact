use exact_windows::{Display, Frame, Held, Input::*};

#[path = "window/close.rs"]
mod close;
#[cfg(feature = "sheet")]
#[path = "window/fields.rs"]
mod fields;
#[cfg(feature = "global-shortcuts")]
#[path = "window/hotkey.rs"]
mod hotkey;
#[path = "window/navigation.rs"]
mod navigation;
#[path = "window/slider.rs"]
mod slider;
#[path = "window/spare.rs"]
mod spare;

fn boot() -> Display {
    let plan = contract::compile(include_str!("tally.contract")).unwrap();
    Display::boot(
        exact_plan::Plan::decode(&plan.encode()).unwrap(),
        (320, 240),
        96,
    )
    .unwrap()
}

#[path = "window/pointer.rs"]
mod pointer;

const TITLE: &str = "head title=`来場者 ${count}`";

fn tally_with(head: &str) -> String {
    format!(
        "{}\n      {head}\n",
        include_str!("tally.contract").trim_end()
    )
}

#[test]
fn seeded_caption_cannot_depend_on_mount_order() {
    let with = |head| contract::compile(&tally_with(head)).unwrap();
    let mut display = Display::boot(with(TITLE), (320, 240), 96).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert_eq!(display.host.title(), Some("来場者 0"));
    for invalid in [
        "head title=\"A\"\n      head title=\"B\"",
        "if count == 1\n        head title=\"A\"",
        "head title=\"A\" description=\"B\"",
    ] {
        assert!(
            Display::boot(with(invalid), (320, 240), 96).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn seeded_keyboard_record_keeps_the_key_modifiers_and_repeat() {
    let source = r#"component App:
  state result = ""
  action readKey(key: string, e: KeyboardEvent):
    result = `${key} ${e.key} ${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey} ${e.repeat}`
    preventDefault()
  view:
    column keydown=readKey:
      text result testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 96).unwrap();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    for ([shift, control, alt, meta, repeat], flags) in [
        (
            [true, false, false, false, true],
            "true false false false true",
        ),
        (
            [false, true, true, false, false],
            "false true true false false",
        ),
        (
            [false, false, true, true, true],
            "false false true true true",
        ),
        ([false; 5], "false false false false false"),
    ] {
        let held = Held {
            shift,
            control,
            alt,
            meta,
        };
        app.dispatch(Stroke("ArrowDown", held, repeat), |f, _| Ok(f))
            .unwrap();
        assert_eq!(
            app.host.text("result"),
            Some(format!("ArrowDown ArrowDown {flags}"))
        );
    }
}

#[test]
fn seeded_context_request_uses_the_presented_control_without_pressing() {
    let source = r#"component App:
  state result = 0
  action choose(n: number):
    result = n
  view:
    column:
      button "Open" height=48 press=choose(9) contextmenu=choose(1)
      button "Copy" height=48 press=choose(8) contextmenu=choose(2)
      button "Unavailable" height=48 disabled=true contextmenu=choose(3)
      text `Selected: ${result}` testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 192).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let at = |n: usize| {
        let r = app.host.presented().unwrap().controls[n].rect;
        Context(Some((2 * r.x + 12, 2 * r.y + 20)))
    };
    let (second, disabled) = (at(1), at(2));
    app.dispatch(Stroke("Tab", Held::default(), false), show)
        .unwrap();
    app.dispatch(second, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
    app.dispatch(disabled, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
    app.dispatch(Context(None), show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 1"));
    let stale = app.targets().capture(second);
    app.dispatch(Resize((680, 480), 192), show).unwrap();
    app.deliver(stale, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 1"));
    app.dispatch(second, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
}

#[test]
#[cfg(feature = "shortcut-menu")]
fn seeded_shortcut_uses_the_current_selection_exactly_once() {
    let source = r#"component App:
  state selected = "None"
  state result = ""
  action select:
    selected = "Tea"
  action save:
    result = `${result}${selected}`
  action refresh:
    selected = "Water"
  view:
    column:
      button "Open" height=40 press=refresh contextmenu=select contextPopover="actions"
      text `Result: ${result}` testId="result"
      column id="actions" role="menu" popover="auto":
        button `Save ${selected}` press=save popovertarget="actions" popovertargetaction="hide"
        button "Disabled" press=save disabled=true popovertarget="actions" popovertargetaction="hide"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 96).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let request = Context(Some((12, 12)));
    app.dispatch(request, show).unwrap();
    let first = app.host.shortcut().unwrap();
    assert_eq!(
        first.actions,
        [("Save Tea".into(), true), ("Disabled".into(), false)]
    );
    app.host.invoke_shortcut(&first, 1).unwrap();
    app.dispatch(request, show).unwrap();
    let replaced = app.host.shortcut().unwrap();
    for event in [Down(12, 12), Up(12, 12)] {
        app.dispatch(event, show).unwrap();
    }
    app.host.invoke_shortcut(&replaced, 0).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Result: "));
    app.dispatch(request, show).unwrap();
    let live = app.host.shortcut().unwrap();
    app.host.invoke_shortcut(&live, 0).unwrap();
    app.host.invoke_shortcut(&live, 0).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Result: Tea"));

    for unsupported in [
        source.replace("role=\"menu\"", "role=\"group\""),
        source.replace("action select:", "action select:\n    preventDefault()"),
        source.replace("Disabled", &"x".repeat(257)),
        source.replace(
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
        ),
    ] {
        let mut other =
            Display::boot(contract::compile(&unsupported).unwrap(), (640, 480), 96).unwrap();
        other.dispatch(Expose, show).unwrap();
        other.dispatch(request, show).unwrap();
        assert!(other.host.shortcut().is_none(), "opened {unsupported}");
    }
}

#[test]
fn seeded_lost_capture_and_failed_present() {
    let mut display = boot();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let button = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (button.x + 8, button.y + 8);
    for input in [Down(x, y), Cancel, Up(x, y)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    display
        .dispatch(Resize((320, 240), 96), |_, _| panic!("idle repaint"))
        .unwrap();
    let refused = display.dispatch(Resize((640, 300), 96), |_, _| Err("lost surface".into()));
    assert_eq!(refused.unwrap_err(), "lost surface");
    assert_eq!(display.host.presented().unwrap().frame.width, 320);
    assert!(display.host.stale());
}

#[test]
fn seeded_queued_click_never_activates_the_replacement_at_the_same_pixel() {
    let plan = contract::compile(
        r#"component App
  state picked = 0
  action setRow(n: number)
    picked = n
  view
    column
      text `Selected: ${picked}` testId="picked"
      scroll height=80
        for n in [1, 2, 3, 4, 5, 6] key=n
          button `Item ${n}` height=40 press=setRow(n)
"#,
    )
    .unwrap();
    let mut display = Display::boot(plan, (640, 480), 192).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let first = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (2 * (first.x + 10), 2 * (first.y + 10));
    let targets = display.targets();
    let queued = [targets.capture(Down(x, y)), targets.capture(Up(x, y))];
    display.dispatch(Wheel(x, y, 40.0), |f, _| Ok(f)).unwrap();
    for event in queued {
        display.deliver(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Selected: 0"));
    for event in [Down(x, y), Up(x, y)] {
        display.dispatch(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Selected: 2"));
    let expected = display.host.presented().unwrap().frame.clone();
    let mut replay = None;
    display
        .dispatch(Expose, |frame, _| {
            replay = Some(frame.clone());
            Ok(frame)
        })
        .unwrap();
    assert_eq!(replay.as_ref(), Some(&expected));
    assert!(!display
        .dispatch(Close, |_, _| panic!("paint on exit"))
        .unwrap());
}

#[test]
fn seeded_an_action_shows_the_button_it_focuses() {
    let plan = contract::compile(
        r#"component App:
  action seek:
    focus("last")
  view:
    column:
      button "Seek" height=40 press=seek
      scroll height=80:
        column:
          box height=300 flex-shrink=0
          button "Last" id="last" height=40 press=seek
"#,
    )
    .unwrap();
    let mut display = Display::boot(plan, (320, 240), 96).unwrap();
    let press = [Expose, Down(10, 10), Up(10, 10)];
    for input in press {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    let shown = display.host.presented().unwrap();
    assert_eq!(shown.scrollers[0].offset, 260.);
}

#[test]
fn seeded_inactive_editor_is_refused_at_boot() {
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    edit "/edit"
component App:
  state name = ""
  action rename(v: string):
    name = v
  action open:
    nav = push(nav, "/edit")
  view:
    column:
      button "Edit" press=open
      if top(nav).name == "edit":
        input value=name input=rename aria-label="Name"
"#,
    )
    .unwrap();
    refused(plan, "no text field");
}

fn refused(plan: exact_plan::Plan, reason: &str) {
    match Display::boot(plan, (320, 240), 96) {
        Err(error) => assert!(error.contains(reason), "expected {reason} in {error}"),
        Ok(_) => panic!("admitted a plan without {reason}"),
    }
}

#[test]
fn seeded_directory_answer_wakes_only_its_linked_display() {
    use exact_plan::Value;
    use exact_windows::{Answer, Calls, Sources};
    use std::sync::mpsc::{channel, Sender};

    struct Folder(Sender<Answer>);
    impl Calls for Folder {
        fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
            assert_eq!(name, "folder");
            assert!(args.is_empty());
            self.0.send(answer).unwrap();
        }
    }
    impl Sources for Folder {
        const NAMES: &'static [&'static str] = &["folder"];
    }
    let source = r#"type Folder = { name: string }
component App:
  resource root = folder() as shape Folder else empty()
  view:
    text (pending(root) ? "Opening" : root.name) testId="name"
"#;
    let plan = contract::compile(source).unwrap();
    refused(plan.clone(), "folder");
    let (tx, answers) = channel();
    let (waker, wakes) = channel();
    let mut display = Display::with_calls(
        plan.clone(),
        Folder(tx.clone()),
        (320, 240),
        96,
        move || {
            waker.send(()).unwrap();
        },
    )
    .unwrap();
    let show = |f, _| Ok(f);
    display.dispatch(Expose, show).unwrap();
    assert_eq!(display.host.text("name").unwrap(), "Opening");
    let answer = answers.try_recv().unwrap();
    std::thread::spawn(move || answer.give(Ok(Value::record(vec![Value::str("Sketches")]))))
        .join()
        .unwrap();
    wakes.try_recv().expect("worker stayed asleep");
    let mut painted = false;
    display
        .dispatch(Tick, |f, _| {
            painted = true;
            Ok(f)
        })
        .unwrap();
    assert!(painted);
    assert_eq!(display.host.text("name").unwrap(), "Sketches");
    display
        .dispatch(Tick, |_, _| panic!("idle repaint"))
        .unwrap();
    let closed = Display::with_calls(plan, Folder(tx.clone()), (320, 240), 96, || {
        panic!("an answer woke a closed window")
    })
    .unwrap();
    let late = answers.try_recv().unwrap();
    drop(closed);
    late.give(Ok(Value::record(vec![Value::str("Retired")])));
    assert_eq!(display.host.text("name").unwrap(), "Sketches");
    let wrong = contract::compile(&source.replace("folder()", "other()")).unwrap();
    assert!(Display::with_calls(wrong, Folder(tx), (320, 240), 96, || {}).is_err());
    assert!(answers.try_recv().is_err());
}

#[test]
fn seeded_computed_list_estimate_explains_the_required_height() {
    let source = r#"component App:
  state height = 42
  view:
    list virtualized=true estimated-item-height=height height=120:
      for item in ["A", "B"] key=item:
        text item height=42
"#;
    refused(
        contract::compile(source).unwrap(),
        "positive literal height",
    );
    let fixed = source.replace("estimated-item-height=height", "estimated-item-height=42");
    Display::boot(contract::compile(&fixed).unwrap(), (320, 240), 96).unwrap();
}

#[test]
fn seeded_unlinked_sources_and_images_are_refused_at_boot() {
    let source = r#"type Word = { word: string }
component App:
  resource label = lookup() as shape Word else empty()
  view:
    text label.word
"#;
    refused(contract::compile(source).unwrap(), "lookup");
    refused(
        contract::compile(include_str!(
            "../../../apps/web-fixture/requests/scalar.contract"
        ))
        .unwrap(),
        "HTTP",
    );
    refused(
        contract::compile(
            "component App:\n  view:\n    image \"cover.png\" aria-label=\"Cover\"\n",
        )
        .unwrap(),
        "picture",
    );
}

#[test]
fn seeded_monitor_change_preserves_the_tally_and_targets_the_displayed_button() {
    let mut display = boot();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let original = display.host.presented().unwrap().frame.clone();
    let button = display.host.presented().unwrap().controls[0].rect;
    for (dpi, pixels) in [(120, (400, 300)), (144, (480, 360)), (192, (640, 480))] {
        let mut shown = Vec::new();
        display
            .dispatch(Resize(pixels, dpi), |frame, dest| {
                assert!(frame == original, "layout changed at {dpi} DPI");
                shown.push(dest);
                Ok(frame)
            })
            .unwrap();
        assert_eq!(shown, [pixels]);
        display
            .dispatch(Resize(pixels, dpi), |_, _| panic!("unchanged client"))
            .unwrap();
    }
    // The unscaled coordinates are above the button at double density.
    let (x, y) = (button.x + 8, button.y + 8);
    for input in [Down(x, y), Up(x, y), Down(x * 2, y * 2), Up(-1, y * 2)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    for input in [Down(x * 2, y * 2), Up(x * 2, y * 2)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    display
        .dispatch(Resize((0, 0), 96), |_, _| panic!("empty client"))
        .unwrap();
    display
        .dispatch(Resize((640, 480), 96), |f, _| Ok(f))
        .unwrap();
    assert_eq!(display.host.size(), (640, 480));
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
}

#[test]
fn fractional_scale_covers_the_last_pixel_and_refuses_an_unknown_dpi() {
    let plan = contract::compile(include_str!("tally.contract")).unwrap();
    let mut display = Display::boot(plan, (401, 299), 120).unwrap();
    assert_eq!(display.host.size(), (321, 239));
    display
        .dispatch(Expose, |f, dest| {
            assert_eq!(dest, (401, 299));
            Ok(f)
        })
        .unwrap();
    assert!(display
        .dispatch(Resize((400, 300), 0), |_, _| panic!("invalid DPI"))
        .is_err());
    assert_eq!(display.host.size(), (321, 239));
}

#[test]
fn seeded_failed_scale_only_present_can_be_retried() {
    let mut display = boot();
    display.dispatch(Expose, |frame, _| Ok(frame)).unwrap();
    let scaled = || Resize((480, 360), 144);
    let lost = display.dispatch(scaled(), |_, _| Err("lost frame".into()));
    assert_eq!(lost.unwrap_err(), "lost frame");
    let mut retried = false;
    display
        .dispatch(scaled(), |frame, dest| {
            assert_eq!(dest, (480, 360));
            retried = true;
            Ok(frame)
        })
        .unwrap();
    assert!(retried);
}

#[cfg(windows)]
mod desktop;

#[test]
fn seeded_colour_change_repaints_only_its_window_and_rechecks_opaque_panels() {
    let plan = contract::compile(
        r##"component App:
  view:
    column width=32 height=24:
      column position="relative" width=32 height=12:
        box width=16 height=12 background-color="#ff0000" tabindex=0
        box position="absolute" inset=0 z-index=2 background-color="light-dark(#0000ff,#0000ff80)"
      box width=32 height=12 color-scheme="light" background-color="light-dark(#00ff00,#ff0000)"
"##,
    )
    .unwrap();
    let start = || Display::boot(plan.clone(), (32, 24), 96).unwrap();
    let show = |frame, _| Ok(frame);
    let mut a = start();
    let mut b = start();
    a.dispatch(Expose, show).unwrap();
    b.dispatch(Expose, show).unwrap();
    let light = b.host.presented().unwrap();
    assert!(light.controls.is_empty());
    assert_eq!(light.frame.pixel(4, 4), Some(0xff00_00ff));
    a.host.set_dark(true);
    a.dispatch(Tick, show).unwrap();
    let dark = a.host.presented().unwrap();
    assert_eq!(dark.controls.len(), 1);
    assert_eq!(dark.frame.pixel(4, 4), Some(0xff7f_0080));
    assert_eq!(dark.frame.pixel(4, 16), Some(0xff00_ff00));
    assert_eq!(b.host.stage().frame, light.frame);
    a.host.set_dark(true);
    a.dispatch(Tick, |_, _| panic!("unchanged scheme")).unwrap();
    a.host.set_dark(false);
    a.dispatch(Tick, show).unwrap();
    assert_eq!(a.host.presented().unwrap().frame, light.frame);
    assert!(a.host.presented().unwrap().controls.is_empty());
}

#[test]
fn seeded_dark_quads_remain_dark_on_resize_and_expose() {
    let plan = contract::compile(
        r##"component App:
  view:
    column width="100%" height="100%" background-color="light-dark(#ffffff,#123456)":
      box width=8 height=8 background-color="light-dark(#eeeeee,#456789)"
"##,
    )
    .unwrap();
    let mut app = Display::boot(plan, (32, 24), 96).unwrap();
    app.host.set_dark(true);
    let mut paints = 0;
    for event in [Tick, Resize((64, 48), 96), Expose] {
        let captured = app.targets().capture(event);
        app.composed(captured, None, |frame, quads, _| {
            paints += 1;
            assert!(frame.pixels.is_empty());
            assert!(quads.iter().any(|q| q.rgba == 0x123456ff));
            assert!(quads.iter().any(|q| q.rgba == 0x456789ff));
            Ok((frame, quads))
        })
        .unwrap();
    }
    assert_eq!(paints, 3);
}

#[cfg(feature = "script")]
#[test]
fn seeded_script_checks_exports_and_wakes_a_display_for_typed_results() {
    use exact_windows::{Answer, Calls, Script, Sources};
    use std::{sync::mpsc, time::Duration};
    struct App(Script);
    impl Sources for App {
        const NAMES: &'static [&'static str] = &["total"];
    }
    impl Calls for App {
        fn call(&mut self, name: &str, args: &[exact_plan::Value], answer: Answer) {
            self.0.call(name, args, answer);
        }
    }
    let source = r#"component App:
  resource amount = total(6, 7) as shape number
  view:
    text `Total: ${amount}` testId="result"
"#;
    let plan = contract::compile(source).unwrap();
    let module = |s| {
        exact_js_ibex_compile::compile_module("app.ts", s)
            .unwrap()
            .bytes
    };
    let valid = module("export function total(n: number, price: number) { return n * price }");
    assert!(Script::verified(&plan, vec![1, 2, 3], &[]).is_err());
    assert!(Script::verified(&plan, module("export function wrong() {return 42}"), &[]).is_err());
    assert!(Script::verified(&plan, valid.clone(), &["unknown".into()]).is_err());
    assert!(Display::boot(plan.clone(), (420, 320), 96).is_err());
    let app = App(Script::verified(&plan, valid, &[]).unwrap());
    let (send, recv) = mpsc::channel();
    let mut display = Display::with_calls(plan, app, (420, 320), 96, move || {
        let _ = send.send(());
    })
    .unwrap();
    display.dispatch(Expose, |frame, _| Ok(frame)).unwrap();
    while display.host.unanswered() != 0 {
        recv.recv_timeout(Duration::from_secs(10)).unwrap();
        display.dispatch(Tick, |frame, _| Ok(frame)).unwrap();
    }
    assert_eq!(display.host.text("result").as_deref(), Some("Total: 42"));
}

#[test]
fn seeded_keydown_can_suppress_the_default_without_enabling_other_commands() {
    let src = r#"component App:
  state count = 0
  action handle(key: string):
    if key == "Enter":
      count = count + 1
      preventDefault()
  action increment:
    count = count + 10
  view:
    column keydown=handle:
      text `${count}` testId="total"
      button "Increment" press=increment
"#;
    let compile = |body: &str| contract::compile(&src.replace("preventDefault()", body)).unwrap();
    for (body, expected) in [("preventDefault()", "1"), ("", "11")] {
        let mut display = Display::boot(compile(body), (320, 240), 96).unwrap();
        for input in [
            Expose,
            Stroke("Tab", Held::default(), false),
            Stroke("Enter", Held::default(), false),
        ] {
            display.dispatch(input, |f, _| Ok(f)).unwrap();
        }
        assert_eq!(display.host.text("total").as_deref(), Some(expected));
    }
    refused(compile("preventDefault()\n      focus()"), "focus");
    refused(compile("focus(\"total\")\n      blur()"), "blur");
}

#[cfg(feature = "copy-text")]
#[test]
fn seeded_a_loose_or_ungranted_plan_cannot_copy() {
    let plan = contract::compile(
        r#"component App:
  action copy:
    copyText("test")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    refused(plan.clone(), "copyText");
    struct Ungranted;
    impl exact_windows::Calls for Ungranted {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no app sources")
        }
    }
    impl exact_windows::Sources for Ungranted {
        const NAMES: &'static [&'static str] = &[];
        const MANIFEST: Option<&'static str> = Some(r#"{"grants":[]}"#);
    }
    let error = Display::with_calls(plan, Ungranted, (320, 240), 96, || {})
        .err()
        .unwrap();
    assert!(error.contains("clipboard.write"), "{error}");
}

#[cfg(feature = "text-export")]
#[test]
fn seeded_save_file_needs_a_chosen_document_grant_and_text() {
    struct App<const GRANTED: bool>;
    impl<const GRANTED: bool> exact_windows::Calls for App<GRANTED> {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no app sources")
        }
    }
    impl<const GRANTED: bool> exact_windows::Sources for App<GRANTED> {
        const TEXT_EXPORT: bool = true;
        const NAMES: &'static [&'static str] = &[];
        const MANIFEST: Option<&'static str> = Some(if GRANTED {
            r#"{"grants":["fs.write doc:/"]}"#
        } else {
            r#"{"grants":["clipboard.write"]}"#
        });
    }
    let compile = |args| {
        contract::compile(&format!(
            r#"component App:
  action save:
    saveFile("export", {args})
  view:
    button "Export" press=save
"#
        ))
        .unwrap()
    };
    let text = compile(r#"text="茶", suggestedName="Tea.tsv""#);
    let path = compile(r#""app:/tea", "Tea.tsv""#);
    refused(text.clone(), "saveFile");
    let boot = |p, app| Display::with_calls(p, app, (320, 240), 96, || {});
    assert!(boot(path, App::<true>).is_err());
    let error = Display::with_calls(text.clone(), App::<false>, (320, 240), 96, || {})
        .err()
        .unwrap();
    assert!(error.contains("fs.write doc:/"), "{error}");
    let mut display = boot(text, App::<true>).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    display.host.on_text_export(move |name, body| {
        tx.send((name.to_owned(), body.to_owned())).unwrap();
    });
    for input in [Expose, Tick, Stroke("Tab", Held::default(), false)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(rx.try_recv().is_err());
    for input in [Stroke("Enter", Held::default(), false), Tick, Expose] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(rx.try_recv().unwrap(), ("Tea.tsv".into(), "茶".into()));
    assert!(rx.try_recv().is_err());
}

#[cfg(feature = "copy-text")]
#[path = "../src/win32/copies.rs"]
mod copies;

#[cfg(feature = "player")]
use exact_windows::PlaylistNames;

#[cfg(feature = "player")]
#[path = "player/export.rs"]
mod playlist_export;

#[cfg(feature = "text-export")]
#[test]
fn seeded_export_expires_and_writes_one_new_file_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("東京.tsv");
    let text = "茶\t5\t=B1*3\t\n🦊\t\t\t";
    let mut pending = copies::Pending::default();
    let press = Some(pending.interval());
    let name = "Table.tsv";
    assert!(!pending.offer(None, name, text, || true));
    assert!(!pending.offer(press, name, text, || false));
    assert!(pending.offer(press, name, text, || true));
    assert!(!pending.offer(press, name, text, || true));
    pending.cancel();
    assert!(!pending.offer(press, name, text, || true));
    assert!(pending.begin().is_none());
    let press = Some(pending.interval());
    assert!(!pending.offer(press, "../x.tsv", text, || true));
    for bad in ["C:x.tsv", "Table.cmd", "CON.tsv", "a.tsv:out.tsv"] {
        assert!(!pending.offer(press, bad, text, || true));
        assert!(copies::extension(bad).is_none());
    }
    assert!(!pending.offer(press, name, &"x".repeat(65537), || true));
    assert!(!pending.offer(press, name, "a\0b", || true));
    assert!(pending.offer(press, name, text, || true));
    assert_eq!(pending.begin().unwrap(), (name.to_owned(), text.to_owned()));
    assert!(pending.begin().is_none());
    assert!(copies::write_new(&output, "md", text).is_err());
    copies::write_new(&output, "tsv", text).unwrap();
    assert!(copies::write_new(&output, "tsv", "replace").is_err());
    assert_eq!(std::fs::read_to_string(output).unwrap(), text);
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    let json = dir.path().join("Conversation.JSON");
    assert!(pending.busy);
    pending.busy = false;
    assert!(pending.offer(press, "Conversation.json", "{}", || true));
    assert_eq!(pending.begin().unwrap().1, "{}");
    assert!(copies::write_new(&json, "md", "{}").is_err());
    copies::write_new(&json, "json", "{}").unwrap();
    assert!(copies::write_new(&json, "json", "[]").is_err());
    assert_eq!(std::fs::read_to_string(json).unwrap(), "{}");
}

#[cfg(feature = "copy-text")]
#[test]
fn seeded_delayed_copy_dies_on_focus_loss_and_never_replaces_an_earlier_write() {
    let copy = |text: &str| copies::Output::Copy(text.into());
    let mut copies = copies::Pending::default();
    let first = copies.interval();
    assert!(!copies.queue(None, copy("no press"), || true));
    assert!(!copies.queue(Some(first), copy("no wake"), || false));
    assert!(copies.queue(Some(first), copy("early"), || true));
    copies.cancel();
    assert!(!copies.queue(Some(first), copy("late"), || true));
    assert!(copies.take().is_none());
    let next = Some(copies.interval());
    assert!(!copies.queue(next, copy(&"a".repeat(65537)), || true));
    for i in 0..16 {
        assert!(copies.queue(next, copy(&i.to_string()), || true));
    }
    assert!(!copies.queue(next, copy("overflow"), || true));
    for i in 0..16 {
        assert!(matches!(copies.take(), Some(copies::Output::Copy(t)) if t == i.to_string()));
    }
    assert!(copies.take().is_none());
}

#[cfg(feature = "fields")]
mod entry {
    use super::*;

    struct App;
    impl exact_windows::Calls for App {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no application calls")
        }
    }
    impl exact_windows::Sources for App {
        const NAMES: &'static [&'static str] = &[];
        const SINGLE_INPUT: bool = true;
    }
    const SOURCE: &str = r#"component App:
  state query = ""
  action update(value: string):
    query = value
  view:
    column height="100%":
      input value=query input=update placeholder="Filter" aria-label="Filter" maxlength=80 inputmode="search" height=38
      text query testId="result"
      list virtualized=true estimated-item-height=32 flex=1:
        for item in ["Tea", "海🦊", "海"].filter(x => x.includes(query)) key=item:
          text item height=32 testId=item
"#;
    #[test]
    fn seeded_native_replacement_needs_a_linked_unique_editor() {
        let source = r#"component App:
  state query = ""
  action update(value: string):
    query = value
  action fill:
    setRangeText("query", "Tea")
  view:
    column:
      button "Fill" press=fill testId="fill" height=32
      input id="query" value=query input=update aria-label="Filter" maxlength=80 height=38
"#;
        let boot = |source: &str| {
            Display::with_calls(
                contract::compile(source).unwrap(),
                App,
                (360, 200),
                96,
                || {},
            )
        };
        #[cfg(not(feature = "range-text"))]
        assert!(boot(source).err().unwrap().contains("setRangeText"));
        #[cfg(feature = "range-text")]
        {
            for command in ["setRangeText(\"query\", \"second\")", "focus(\"fill\")"] {
                let repeated = source.replace("  view:", &format!("    {command}\n  view:"));
                assert!(boot(&repeated).err().unwrap().contains("one setRangeText"));
            }
            for (source, accepted) in [
                (source.replace("id=\"query\"", "id=\"other\""), false),
                (
                    source.replace("testId=\"fill\"", "id=\"query\" testId=\"fill\""),
                    false,
                ),
                (source.to_owned(), true),
            ] {
                let mut app = boot(&source).unwrap();
                app.dispatch(Expose, |f, _| Ok(f)).unwrap();
                app.host.press(app.host.find("fill").unwrap()).unwrap();
                assert_eq!(app.take_replacement().is_some(), accepted);
                if accepted {
                    app.host.press(app.host.find("fill").unwrap()).unwrap();
                    let (face, shown) = app.input_face().unwrap();
                    let mut draft =
                        exact_windows_editor::Document::new(face.field, shown, "").unwrap();
                    let edit = draft.replace(0..0, "Coffee").unwrap().unwrap();
                    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
                    assert!(app.take_replacement().is_none());
                    assert_eq!(app.host.field_text(face.field.node), "Coffee");
                }
            }
        }
    }

    #[test]
    fn seeded_input_error_names_the_field_and_assignment_order() {
        let source = SOURCE
            .replace("  action update", "  state row = 1\n  action update")
            .replace("query = value", "row = 0\n    query = value");
        let plan = contract::compile(&source).unwrap();
        let error = Display::with_calls(plan, App, (360, 200), 96, || {})
            .err()
            .expect("accepted a reset before the input assignment");
        assert!(
            error.contains("query") && error.contains("first"),
            "{error}"
        );
        let corrected = source.replace("row = 0\n    query = value", "query = value\n    row = 0");
        let plan = contract::compile(&corrected).unwrap();
        Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
    }
    #[test]
    fn seeded_filter_clears_transient_keys_with_an_empty_list_only() {
        let source = SOURCE
            .replace(
                "  action update",
                "  state keys: string[] = [\"a\"]\n  action update",
            )
            .replace("query = value", "query = value\n    keys = []")
            .replace("text query", "text `Selected ${keys.length}`");
        let open = |s: &str| {
            Display::with_calls(contract::compile(s).unwrap(), App, (360, 200), 96, || {})
        };
        let mut app = open(&source).unwrap();
        app.dispatch(Expose, |f, _| Ok(f)).unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("Selected 1"));
        let (face, shown) = app.input_face().unwrap();
        let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
        let edit = draft.replace(0..0, "海").unwrap().unwrap();
        app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("Selected 0"));
        for rhs in ["[value]", "[\"d\"]", "keys.slice(0, 0)"] {
            assert!(open(&source.replace("keys = []", &format!("keys = {rhs}"))).is_err());
        }
        assert!(open(&source.replace("[\"a\"]", "[\"a\"] persist")).is_err());
    }
    #[test]
    fn seeded_field_colours_follow_the_local_scheme_without_remounting() {
        let open = |source: &str| {
            let plan = contract::compile(source).unwrap();
            let mut app = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
            app.dispatch(Expose, |f, _| Ok(f)).unwrap();
            app
        };
        let mut display = open(SOURCE);
        let (face, frame) = display.input_face().unwrap();
        assert_eq!(face.colors, None);
        let mut draft = exact_windows_editor::Document::new(face.field, frame, "").unwrap();
        let edit = draft.replace(0..0, "海🦊").unwrap().unwrap();
        display
            .deliver(display.targets().edit(edit), |f, _| Ok(f))
            .unwrap();
        display.host.set_dark(true);
        display.dispatch(Tick, |f, _| Ok(f)).unwrap();
        let dark = display.input_face().unwrap().0;
        let (paper, ink) = dark.colors.expect("dark field colours");
        assert!(paper < ink);
        assert_eq!(dark.field, face.field);
        assert_eq!(display.host.field_text(face.field.node), "海🦊");
        let local = open(&SOURCE.replace("column height", "column color-scheme=\"dark\" height"));
        assert_eq!(local.input_face().unwrap().0.colors, dark.colors);
        display.host.set_dark(false);
        display.dispatch(Tick, |f, _| Ok(f)).unwrap();
        assert_eq!(display.input_face().unwrap().0.colors, None);
        assert_eq!(display.host.field_text(face.field.node), "海🦊");
    }

    #[test]
    fn seeded_textarea_preserves_rows_and_rejects_invalid_replacements() {
        let source = SOURCE.replace("input value", "textarea value");
        let plan = contract::compile(&source).unwrap();
        let mut display = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
        let show = |f, _| Ok(f);
        display.dispatch(Expose, show).unwrap();
        let (face, shown) = display.input_face().unwrap();
        assert!(face.multiline);
        let targets = display.targets();
        let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
        let edit = draft.replace(0..0, "青\t3\n🦊\t4").unwrap().unwrap();
        for text in ["\0".to_owned(), "\r".to_owned(), "🦊".repeat(41)] {
            let mut invalid = edit.clone();
            invalid.inserted = text;
            assert!(display.deliver(targets.edit(invalid), show).is_err());
            assert_eq!(display.host.field_text(face.field.node), "");
        }
        display.deliver(targets.edit(edit), show).unwrap();
        assert_eq!(display.host.field_text(face.field.node), "青\t3\n🦊\t4");
        let edit = draft.replace(3..4, "\n茶\n").unwrap().unwrap();
        display.deliver(targets.edit(edit), show).unwrap();
        assert_eq!(display.host.field_text(face.field.node), "青\t3\n茶\n🦊\t4");
    }

    #[test]
    fn seeded_preview_checks_field_limits_before_launch() {
        let preview = |source: &str| {
            exact_windows::Program::preview(&contract::compile(source).unwrap().encode(), "/")
        };
        preview(SOURCE).unwrap();
        let named = SOURCE
            .replace(
                "      input value",
                "      let caption = \"Filter\"\n      let limit = 80\n      input value",
            )
            .replace(
                "aria-label=\"Filter\" maxlength=80",
                "aria-label=caption maxlength=limit",
            );
        preview(&named).unwrap();
        for invalid in [
            SOURCE.replace("maxlength=80", "maxlength=0"),
            SOURCE.replace("maxlength=80", "maxlength=5000"),
            SOURCE.replace("maxlength=80", "maxlength=-1"),
            SOURCE.replace("maxlength=80", "maxlength=4294967296"),
            SOURCE
                .replace("maxlength=80", "maxlength=1")
                .replace("query = \"\"", "query = \"🦊\""),
        ] {
            assert!(
                matches!(preview(&invalid), Err(e) if e.contains("maxlength")),
                "{invalid}"
            );
        }
    }

    /// `--check` admits what a launch admits. A window would keep the process alive.
    #[cfg(windows)]
    #[test]
    fn seeded_check_answers_for_a_plan_without_a_window() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("app.plan");
        let check = |source: &str| {
            std::fs::write(&path, contract::compile(source).unwrap().encode()).unwrap();
            let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_exact-windows"));
            let output = command.arg("--check").arg(&path).output().unwrap();
            let reason = String::from_utf8_lossy(&output.stderr).into_owned();
            (output.status.success(), reason)
        };
        assert_eq!(check(SOURCE), (true, String::new()));
        let (admitted, reason) = check(&SOURCE.replace("maxlength=80", "maxlength=0"));
        assert!(!admitted && reason.contains("maxlength"), "{reason}");
    }

    #[test]
    fn seeded_input_rejects_other_writers_and_invalid_limits() {
        let input = SOURCE.lines().find(|s| s.contains("input value")).unwrap();
        for invalid in [
            SOURCE.replace("input value", "textarea value").replace(
                "state query = \"\"",
                "state base = \"sea\"\n  state query = base.toLowerCase()",
            ),
            SOURCE.replace("query = value", "query = value.toLowerCase()"),
            SOURCE.replace("query = value", "query = value\n    query = \"other\""),
            SOURCE
                .replace("  action update", "  state row = 0\n  action update")
                .replace("query = value", "query = value\n    row = value.length"),
            SOURCE
                .replace(
                    "  action update",
                    "  state row = 1 persist\n  action update",
                )
                .replace("query = value", "query = value\n    row = 0"),
            SOURCE.replace("maxlength=80", "maxlength=4097"),
            SOURCE.replace("maxlength=80", "maxlength=0"),
            SOURCE.replace("input=update", "readonly=true"),
            SOURCE.replace(input, &format!("{input}\n{input}")),
            SOURCE
                .replace("  view:", "  action reset:\n    query = \"\"\n  view:")
                .replace(
                    "      text query",
                    "      button \"Reset\" press=reset\n      text query",
                ),
            SOURCE.replace(
                "      text query",
                "      button \"Reset\" press=update(\"\")\n      text query",
            ),
        ] {
            let plan = contract::compile(&invalid).unwrap();
            assert!(
                Display::with_calls(plan, App, (360, 200), 96, || {}).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn seeded_submit_uses_the_current_draft_without_becoming_a_writer() {
        let source = SOURCE
            .replace(
                "  action update",
                "  state term = \"Waiting\"\n  action search:\n    term = query\n  action update",
            )
            .replace("input=update", "submit=search input=update")
            .replace("text query", "text term");
        let open = |s: &str| {
            Display::with_calls(contract::compile(s).unwrap(), App, (360, 200), 96, || {})
        };
        let mut app = open(&source).unwrap();
        assert!(open(&source.replace("term = query", "query = \"\"")).is_err());
        assert!(contract::compile(&source.replace("input value", "textarea value")).is_err());
        let show = |frame, _| Ok(frame);
        app.dispatch(Expose, show).unwrap();
        let (face, shown) = app.input_face().unwrap();
        assert!(face.submit);
        let field = face.field;
        let mut draft = exact_windows_editor::Document::new(field, shown, "").unwrap();
        let targets = app.targets();
        let edit = draft.replace(0..0, "海🦊").unwrap().unwrap();
        let submit = targets.submit(field, shown, edit.revision);
        app.dispatch(FieldFocus(true), show).unwrap();
        let mut pending = None;
        let mut input = Some(submit);
        let event = app
            .sample(targets.edit(edit), &mut pending, || input.take())
            .unwrap();
        app.deliver(event, show).unwrap();
        let submit = pending.unwrap();
        assert!(app.input_face().unwrap().1 > shown);
        let mut replaced = field;
        replaced.generation += 1;
        for invalid in [
            targets.submit(field, shown, 0),
            targets.submit(field, shown, 2),
            targets.submit(field, 0, 1),
            targets.submit(field, u64::MAX, 1),
            targets.submit(replaced, shown, 1),
            exact_windows::Targets::default().submit(field, shown, 1),
        ] {
            app.deliver(invalid, show).unwrap();
        }
        app.dispatch(FieldFocus(false), show).unwrap();
        app.deliver(targets.submit(field, shown, 1), show).unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("Waiting"));
        app.dispatch(FieldFocus(true), show).unwrap();
        app.deliver(submit, show).unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("海🦊"));
        let clear = draft.replace(0..3, "").unwrap().unwrap();
        app.deliver(targets.edit(clear), show).unwrap();
        app.deliver(targets.submit(field, shown, 1), show).unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("海🦊"));
    }

    #[test]
    fn seeded_queued_draft_edits_preserve_every_splice_and_the_next_target() {
        let source = r#"component App:
  state query = ""
  state pressed = false
  action update(value: string):
    query = value
  action choose:
    pressed = true
  view:
    column:
      input value=query input=update aria-label="Filter" maxlength=80 height=38
      button "Choose" press=choose height=28
      text query testId="result"
      if pressed:
        text "Pressed" testId="pressed"
"#;
        let mut app = Display::with_calls(
            contract::compile(source).unwrap(),
            App,
            (360, 200),
            96,
            || {},
        )
        .unwrap();
        let show = |f, _| Ok(f);
        app.dispatch(Expose, show).unwrap();
        let targets = app.targets();
        let (face, shown) = app.input_face().unwrap();
        let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
        let mut edit =
            |range, text: &str| targets.edit(draft.replace(range, text).unwrap().unwrap());
        let first = edit(0..0, "海");
        let mut input = [
            edit(1..1, "🦊"),
            edit(0..1, "茶"),
            edit(3..3, "葉"),
            targets.capture(Down(10, 50)),
            targets.capture(Up(10, 50)),
        ]
        .into_iter();
        let mut pending = None;
        let event = app.sample(first, &mut pending, || input.next()).unwrap();
        let mut frames = 0;
        app.deliver(event, |f, _| {
            frames += 1;
            Ok(f)
        })
        .unwrap();
        assert_eq!(app.host.text("result").as_deref(), Some("茶🦊葉"));
        assert_eq!(app.host.field_text(face.field.node), "茶🦊葉");
        assert!((1..=2).contains(&frames));
        app.deliver(pending.take().unwrap(), show).unwrap();
        app.deliver(input.next().unwrap(), show).unwrap();
        assert!(app.host.find("pressed").is_none());
        for event in [Down(10, 50), Up(10, 50)] {
            app.dispatch(event, show).unwrap();
        }
        assert!(app.host.find("pressed").is_some());
    }

    #[test]
    fn seeded_queued_draft_stops_at_eight_and_keeps_the_first_other_message() {
        let plan = contract::compile(SOURCE).unwrap();
        let mut app = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
        let show = |f, _| Ok(f);
        app.dispatch(Expose, show).unwrap();
        let targets = app.targets();
        let (face, shown) = app.input_face().unwrap();
        let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
        let mut input = (0..9).map(|i| targets.edit(draft.replace(i..i, "a").unwrap().unwrap()));
        let mut pending = None;
        let event = app
            .sample(input.next().unwrap(), &mut pending, || input.next())
            .unwrap();
        app.deliver(event, show).unwrap();
        assert_eq!(app.host.field_text(face.field.node), "aaaaaaaa");
        assert!(pending.is_none());
        app.deliver(input.next().unwrap(), show).unwrap();
        assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaa");

        let next = draft.replace(9..9, "b").unwrap().unwrap();
        let mut marked = draft.replace(10..10, "c").unwrap().unwrap();
        marked.composing = true;
        let mut input = Some(targets.edit(marked));
        let event = app
            .sample(targets.edit(next), &mut pending, || input.take())
            .unwrap();
        app.deliver(event, show).unwrap();
        assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaab");
        let composing = pending.take().unwrap();
        let event = app
            .sample(composing, &mut pending, || {
                panic!("read through composition")
            })
            .unwrap();
        app.deliver(event, show).unwrap();
        assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaabc");
    }

    #[test]
    fn seeded_persistent_input_keeps_one_draft_while_results_change() {
        let plan = contract::compile(SOURCE).unwrap();
        assert!(Display::boot(plan.clone(), (360, 200), 96).is_err());
        let mut display = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
        display.dispatch(Expose, |f, _| Ok(f)).unwrap();
        assert!(display.host.find("Tea").is_some());
        let (face, shown) = display.input_face().unwrap();
        assert_eq!(face.label, "Filter");
        assert!(face.area.w > 20);
        display
            .dispatch(Stroke("Tab", Held::default(), false), |f, _| Ok(f))
            .unwrap();
        assert_eq!(display.host.focus(), Some(face.field.node));
        display
            .dispatch(Stroke("x", Held::default(), false), |f, _| Ok(f))
            .unwrap();
        assert_eq!(display.host.field_text(face.field.node), "");
        let targets = display.targets();
        let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
        let first = draft.replace(0..0, "海").unwrap().unwrap();
        let second = draft.replace(1..1, "🦊").unwrap().unwrap();
        let show = |f, _| Ok(f);
        let mut foreign = first.clone();
        foreign.field.generation += 1;
        display.deliver(targets.edit(foreign), show).unwrap();
        for displayed in [0, u64::MAX] {
            let mut unseen = first.clone();
            unseen.displayed = displayed;
            display.deliver(targets.edit(unseen), show).unwrap();
        }
        display
            .deliver(exact_windows::Targets::default().edit(first.clone()), show)
            .unwrap();
        assert!(display.host.find("Tea").is_some());
        assert!(display.deliver(targets.edit(second.clone()), show).is_err());
        let mut pending = None;
        let mut input = Some(exact_windows::Targets::default().edit(second.clone()));
        let event = display
            .sample(targets.edit(first), &mut pending, || input.take())
            .unwrap();
        display.deliver(event, show).unwrap();
        display.deliver(pending.unwrap(), show).unwrap();
        assert!(display.host.find("Tea").is_none());
        assert!(display.host.find("海").is_some());
        display.deliver(targets.edit(second), show).unwrap();
        assert!(display.host.find("海").is_none());
        assert!(display.host.find("海🦊").is_some());
        let (again, now) = display.input_face().unwrap();
        assert!(now > shown);
        assert_eq!(again.field, face.field);
        assert_eq!(&*again.initial, "");
        assert_eq!(display.host.text("result").as_deref(), Some("海🦊"));
        let clear = draft.replace(0..3, "").unwrap().unwrap();
        let mut too_long = clear.clone();
        too_long.inserted = "🦊".repeat(41);
        assert!(display.deliver(targets.edit(too_long), show).is_err());
        for (span, text) in [(1..2, ""), (0..3, "a\nb"), (0..4, "")] {
            let mut wrong = clear.clone();
            wrong.replaced = span;
            wrong.inserted = text.into();
            assert!(display.deliver(targets.edit(wrong), show).is_err());
        }
        display.deliver(targets.edit(clear), show).unwrap();
        assert!(display.host.find("Tea").is_some());
    }
}

#[cfg(windows)]
#[path = "../src/win32/keys.rs"]
mod keys;

#[cfg(windows)]
#[test]
fn seeded_display_keys_reach_the_app_outside_an_editor() {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let plain = Held::default();
    for key in VK_NUMPAD0..=VK_NUMPAD9 {
        let name = (key - VK_NUMPAD0).to_string();
        assert_eq!(keys::name(WM_KEYDOWN, key, plain), Some(name.as_str()));
        assert_eq!(keys::name(WM_SYSKEYDOWN, key, plain), None);
    }
    for (key, name) in [(VK_DELETE, "Delete"), (VK_F3, "F3")] {
        for shift in [false, true] {
            let held = Held { shift, ..plain };
            assert_eq!(keys::name(WM_KEYDOWN, key, held), Some(name));
            assert_eq!(keys::name(WM_SYSKEYDOWN, key, held), None);
        }
    }
}

#[cfg(windows)]
#[test]
fn seeded_control_shortcuts_forward_every_letter_on_the_display() {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    for key in VK_A..=VK_Z {
        let letter = char::from(key as u8).to_ascii_lowercase().to_string();
        for shift in [false, true] {
            let held = Held { shift, ..ctrl };
            assert_eq!(keys::name(WM_KEYDOWN, key, held), Some(letter.as_str()));
        }
        assert_eq!(keys::name(WM_KEYDOWN, key, plain), None);
        let alt_gr = Held { alt: true, ..ctrl };
        assert_eq!(keys::name(WM_KEYDOWN, key, alt_gr), None);
        assert_eq!(keys::name(WM_SYSKEYDOWN, key, alt_gr), None);
    }
    let alt = Held { alt: true, ..plain };
    assert_eq!(keys::name(WM_SYSKEYDOWN, VK_LEFT, alt), Some("ArrowLeft"));
    assert_eq!(keys::name(WM_SYSKEYDOWN, VK_RIGHT, alt), Some("ArrowRight"));
    for (key, name) in [
        (VK_BROWSER_BACK, "BrowserBack"),
        (VK_BROWSER_FORWARD, "BrowserForward"),
    ] {
        assert_eq!(keys::name(WM_KEYDOWN, key, ctrl), Some(name));
    }
}
