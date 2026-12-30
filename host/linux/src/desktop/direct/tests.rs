use super::admit::Choice;
use super::*;

const LIST: &str = r##"component Seats:
  state picked = -1
  action choose(i: number):
    picked = i
  view:
    list(virtualized=true, listStyle="none", estimated-item-height=48, width="100%", height="100%"):
      for tint, n in ["#182332", "#222332", "#2c2332"] key=n:
        button(display="flex", press=choose(n), width="100%", height=48, flex-shrink=0, appearance="none", align-items="center", justify-content="center", background-color=(picked == n ? "#008356" : tint)):
          text(`Seat ${n}`, color="#ffffff", text-align="center", font-size=16)
"##;

#[test]
fn seeded_first_frame_refuses_unknown_inputs_and_geometry() {
    let plan = contract::compile(LIST).unwrap();
    assert!(supports(&plan));
    let first = First::lower(&plan).unwrap();
    assert_eq!(first.size, 16);
    assert_eq!(first.table.height, 48);
    assert_eq!(first.table.rows.at(1).caption, "Seat 1");
    assert_eq!(first.table.fill(1), 0x222332ff);

    let active = contract::compile(&LIST.replace("picked = -1", "picked = 1")).unwrap();
    assert_eq!(First::lower(&active).unwrap().table.fill(1), 0x008356ff);
    let tinted = contract::compile(&LIST.replace("#ffffff", "#12aBcD")).unwrap();
    assert_eq!(First::lower(&tinted).unwrap().ink, 0x12abcdff);
    for (before, after) in [
        ("estimated-item-height=48", "estimated-item-height=47"),
        ("color=\"#ffffff\"", "color=\"#12345680\""),
        ("font-size=16", "font-size=(n == 1 ? 17 : 16)"),
    ] {
        let plan = contract::compile(&LIST.replace(before, after)).unwrap();
        assert!(First::lower(&plan).is_none());
    }
}

#[test]
fn seeded_keyboard_uses_each_shared_keymap_from_the_start() {
    use std::io::{Seek, SeekFrom};
    let fd = rustix::fs::memfd_create("keymap", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
    let mut file = std::fs::File::from(fd);
    let source = br#"xkb_keymap {
        xkb_keycodes "keys" {
            minimum=8; maximum=255; <AC01>=38;
            <AC02>=39; <AC03>=40; <AC04>=41; <AC05>=42; <AC06>=43;
            <AC07>=44; <AC08>=45; <AC09>=46; <AC10>=47; <AC11>=48; <AC12>=49;
        };
        xkb_types "types" {
            type "ONE_LEVEL" { modifiers=none; map[None]=Level1; };
            type "ALT_LEVEL" { modifiers=Mod1; map[None]=Level1; map[Mod1]=Level2; };
        };
        xkb_compatibility "compat" {};
        xkb_symbols "custom" {
            key <AC01> { [ z ] };
            key <AC02> { [ KP_Home ] };
            key <AC03> { [ KP_Left ] };
            key <AC04> { [ KP_Up ] };
            key <AC05> { [ KP_Right ] };
            key <AC06> { [ KP_Down ] };
            key <AC07> { [ KP_Prior ] };
            key <AC08> { [ KP_Next ] };
            key <AC09> { [ KP_End ] };
            key <AC10> { [ KP_Delete ] };
            key <AC11> { [ KP_7 ] };
            key <AC12> { type="ALT_LEVEL", [ e, eacute ] };
        };
    };"#;
    file.write_all(source).unwrap();
    file.write_all(&[0]).unwrap();
    let size = (source.len() + 1) as u32;
    for offset in [u64::from(size), 0, 5] {
        file.seek(SeekFrom::Start(offset)).unwrap();
        let read = |size| keyboard::Keyboard::read(file.try_clone().unwrap().into(), size);
        assert!(read(size - 1).is_none());
        let mut map = read(size).unwrap();
        assert_eq!(map.translate(30).text, Some('z'));
        // These keypad symbols come from the letter row, not physical keypad codes.
        for (code, symbol) in (31..=38).zip(0xff50..=0xff57) {
            assert_eq!(map.translate(code).symbol, symbol);
        }
        assert_eq!(map.translate(39).symbol, 0xffff);
        assert_eq!(map.translate(40).text, Some('7'));
        // A level switch alone still produces text. With Alt it cannot go Back.
        for mask in [0, 1, 4, 5, 8, 9, 12, 64, 68, 72, 128, 132, 136] {
            map.masks(mask, 0, 0, 0);
            for code in [30, 32, 39] {
                assert_eq!(
                    map.translate(code).reserved,
                    mask & (8 | 64) != 0,
                    "mask {mask}, code {code}"
                );
            }
            assert_eq!(
                map.modifiers() == keyboard::ALT,
                mask == 8,
                "back, mask {mask}"
            );
            assert_eq!(
                map.modifiers() == keyboard::CONTROL,
                mask == 4,
                "clipboard, mask {mask}"
            );
        }
        // Alt can also select a printable level. Only unconsumed modifiers
        // reserve the stroke, including when the modifier is latched.
        map.masks(0, 8, 0, 0);
        assert!(map.translate(30).reserved);
        let accented = map.translate(41);
        assert_eq!(accented.text, Some('é'));
        assert!(!accented.reserved);
        map.masks(72, 0, 0, 0);
        assert!(map.translate(41).reserved);
        map.masks(0, 0, 1, 0);
        assert!(map.shift());
        assert!(!map.translate(41).reserved);
        for (locked, bits) in [(2, 64), (16, 128), (18, 192), (5, 0)] {
            map.masks(0, 0, locked, 0);
            assert_eq!(map.locks(), bits, "locked {locked}");
        }
        map.masks(0, 0, 0, 0);
        assert!(!map.shift());
        assert_eq!(file.stream_position().unwrap(), offset);
    }
}

#[test]
fn seeded_fields_keep_native_editing_requirements_on_gtk() {
    let field = |tag: &str, choice| {
        let source = format!(
            r##"decoration mark color="#15803d"
component Entry
  state draft = ""
  action edit(s: string)
    draft = s
  view
    {tag} value=draft input=edit aria-label="Draft"
"##
        );
        let plan = contract::compile(&source).unwrap();
        let mut options = Options::default();
        options.choose(&plan, "org.example.entry", choice);
        (options.direct_id.is_some(), options.text_input)
    };
    // A field with no background of its own takes the platform's look.
    let own = r##"input background-color="#ffffff""##;
    for (tag, choice, direct) in [
        ("input", Choice::Direct, true),
        ("input", Choice::Default, false),
        (own, Choice::Default, true),
    ] {
        assert_eq!(field(tag, choice), (direct, direct), "{tag}");
    }
    for tag in [
        r#"input type="password""#,
        "textarea",
        "input readonly=true",
        r#"input autocomplete="off""#,
        "input decorations=TextDecorations(value=draft, spans=[])",
    ] {
        assert_eq!(field(tag, Choice::Direct), (false, false), "{tag}");
    }
    let mut options = Options::default();
    options.prepare_direct(&contract::compile(LIST).unwrap(), "org.example.seats");
    assert_eq!(options.direct_id.as_deref(), Some("org.example.seats"));
    assert!(!options.text_input);
}

#[test]
fn seeded_direct_display_requires_the_shell_and_shared_buffers() {
    use std::io::Read;
    use wayland_client::Connection;

    fn offered(version: u32, buffers: bool, shell: bool, parts: bool) -> bool {
        let (client, mut server) = UnixStream::pair().unwrap();
        let reply = thread::spawn(move || {
            // Reply to get_registry and sync with just the advertised globals.
            let mut requests = [0; 24];
            if server.read_exact(&mut requests).is_err() {
                return server;
            }
            let registry = u32::from_ne_bytes(requests[8..12].try_into().unwrap());
            let callback = u32::from_ne_bytes(requests[20..24].try_into().unwrap());
            let mut response = Vec::new();
            for (id, name, v) in [
                (1u32, "wl_compositor", version),
                (2, "wl_shm", u32::from(buffers)),
                (3, "xdg_wm_base", u32::from(shell)),
                (4, "wl_subcompositor", u32::from(parts)),
            ] {
                if v == 0 {
                    continue;
                }
                let len = name.len() as u32 + 1;
                let padded = len.next_multiple_of(4);
                for n in [registry, (20 + padded) << 16, id, len] {
                    response.extend(n.to_ne_bytes());
                }
                response.extend(name.as_bytes());
                response.resize(response.len() + (padded - len + 1) as usize, 0);
                response.extend(v.to_ne_bytes());
            }
            for n in [callback, 12 << 16, 0] {
                response.extend(n.to_ne_bytes());
            }
            server.write_all(&response).unwrap();
            server
        });
        let display = prepare(Connection::from_socket(client).unwrap());
        let accepted = display.is_some();
        drop(display);
        drop(reply.join().unwrap());
        accepted
    }

    assert!(!offered(3, true, true, true));
    assert!(!offered(4, false, true, true));
    assert!(!offered(4, true, false, true));
    assert!(!offered(4, true, true, false));
    assert!(offered(4, true, true, true));
}

#[test]
fn seeded_fractional_resize_replaces_the_layout_context() {
    for scale in [150, 180, 210] {
        assert!(refresh_labels(scale, scale, true));
        assert!(!refresh_labels(scale, scale, false));
    }
    assert!(refresh_labels(ONE, 2 * ONE, false));
    assert!(!refresh_labels(2 * ONE, 2 * ONE, true));
}

#[cfg(feature = "commands")]
#[test]
fn seeded_direct_admission_follows_the_window_policy() {
    let plan = contract::compile("component Entry:\n  view:\n    text \"Welcome\"\n").unwrap();
    let mut plain = Options::default();
    plain.prepare_direct(&plan, "org.example.seats");
    assert_eq!(plain.direct_id.as_deref(), Some("org.example.seats"));
    let mut menu = Options {
        commands: Some(commands::Policy::read(&plan)),
        ..Default::default()
    };
    menu.prepare_direct(&plan, "org.example.seats");
    assert!(menu.direct_id.is_none());
}

#[test]
fn seeded_a_close_guard_opens_through_gtk() {
    let source = |guard: &str| {
        format!(
            "component App:\n  action before:\n    preventDefault()\n  view:\n    column{guard}:\n      text \"Draft\"\n"
        )
    };
    for (guard, direct) in [("", true), (" beforeunload=before", false)] {
        let plan = contract::compile(&source(guard)).unwrap();
        assert_eq!(supports(&plan), direct, "{guard}");
    }
}

#[test]
fn seeded_a_hover_action_that_takes_the_pointer_opens_through_gtk() {
    for (record, direct) in [("HoverEvent", true), ("PointerEvent", false)] {
        let source = format!("component App:\n  state on = false\n  action over(inside: bool, e: {record}):\n    on = inside\n  view:\n    column hover=over:\n      text (on ? \"In\" : \"Out\")\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(supports(&plan), direct, "{record}");
    }
}

#[test]
fn seeded_a_virtualized_strip_opens_through_gtk() {
    for (display, direct) in [("block", true), ("flex", false)] {
        let source = format!("component App:\n  view:\n    list virtualized=true height=90 display=\"{display}\":\n      for i in range(2000) key=i:\n        text `${{i}}` height=40\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(supports(&plan), direct, "{display}");
    }
}

#[test]
fn seeded_maxlength_keeps_a_painted_field_in_the_direct_window() {
    let source = |limit: &str| {
        format!(
            r##"component Draft
  state value = ""
  action edit(next: string)
    value = next
  view
    input value=value input=edit {limit} background-color="#ffffff" aria-label="Draft"
"##
        )
    };
    for limit in ["", "maxlength=5"] {
        let plan = contract::compile(&source(limit)).unwrap();
        let mut options = Options::default();
        options.choose(&plan, "org.example.draft", Choice::Default);
        assert!(options.direct_id.is_some(), "{limit}");
    }
}

#[test]
fn seeded_routes_use_the_window_visit() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/notes/app.contract");
    let plan = contract::compile_path(&path).unwrap();
    let mut options = Options::default();
    options.choose(&plan, "com.exact.notes", Choice::Default);
    assert!(options.direct_id.is_none());
    options.choose(&plan, "com.exact.notes", Choice::Direct);
    assert_eq!(options.direct_id.as_deref(), Some("com.exact.notes"));
    assert_eq!(options.text_input, options.direct_id.is_some());
    assert!(interaction::current_back(Some(8), 8));
    assert!(!interaction::current_back(Some(9), 8));
    assert!(!interaction::current_back(None, 8));
}

#[test]
fn seeded_dialog_retains_native_presentation() {
    let page = r#"component Page:
  view:
    column:
      text "Home"
"#;
    let dialog = r#"      dialog id="confirm" width=220 height=120:
        text "Confirm"
"#;
    let routes = "routes nav:\n  home \"/\":\n    note \"/note\"\n\n";
    for prefix in ["", routes] {
        let plan = |body: &str| contract::compile(&format!("{prefix}{page}{body}")).unwrap();
        assert!(supports(&plan("")));
        assert!(supports(&plan(
            "      scroll document height=90:\n        text \"Long\"\n"
        )));
        assert!(!supports(&plan(dialog)));
        for command in ["requestFullscreen", "exitFullscreen"] {
            let action = format!("component Page:\n  action turn:\n    {command}()\n");
            let plan = format!("{prefix}{page}").replacen("component Page:\n", &action, 1);
            assert!(!supports(&contract::compile(&plan).unwrap()), "{command}");
        }
    }
}

#[test]
fn an_app_that_reads_the_turn_of_its_display_opens_with_gtk() {
    let page = |field: &str, kind: &str| {
        let source = format!(
            "type Screen = {{ {field}: {kind} }}\ncomponent App:\n  resource screen = exactViewport() as shape Screen\n  view:\n    text `${{screen.{field}}}`\n"
        );
        contract::compile(&source).unwrap()
    };
    assert!(supports(&page("width", "number")));
    assert!(!supports(&page("orientationType", "string")));
    assert!(!supports(&page("orientationAngle", "number")));
}
