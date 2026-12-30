//! Queued input belongs to the visit and account that displayed its controls.
use super::*;
use exact_secrets::OAuthMemoryStore;
use origin::tests::{page, target, wait_for, Pages};
use std::sync::Mutex;

#[cfg(all(feature = "clipboard", feature = "clipboard-rich", feature = "script"))]
#[path = "account_tests/clipboard.rs"]
mod clipboard;

#[test]
fn seeded_https_account_rejects_another_profile_without_swallowing_a_refresh() {
    let reply = |status, body: &str| {
        profile(
            Reply::Response {
                status,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
            },
            "first",
        )
    };
    assert!(matches!(
        reply(401, ""),
        Reply::Response { status: 401, .. }
    ));
    assert!(matches!(
        reply(200, r#"{"subject":"first"}"#),
        Reply::Response { status: 200, .. }
    ));
    for body in [
        r#"{"subject":"other"}"#,
        r#"{"subject":"first","subject":"other"}"#,
        "{}",
        "",
    ] {
        assert!(matches!(reply(200, body), Reply::Failed { .. }));
    }
}

#[test]
fn seeded_account_open_observes_close_and_latest_size() {
    let (send, events) = mpsc::channel();
    let mut seen = appearance::Seen::default();
    send.send(Action::End).unwrap();
    assert!(
        open_at_size::<()>(&events, &mut seen, || panic!("opened after close"))
            .unwrap()
            .is_none()
    );

    send.send(Action::Size(540, 480)).unwrap();
    let result = open_at_size(&events, &mut seen, || {
        send.send(Action::End).unwrap();
        Ok(())
    });
    assert!(result.unwrap().is_none());

    send.send(Action::Wake).unwrap();
    send.send(Action::Screen(true)).unwrap();
    send.send(Action::Size(540, 480)).unwrap();
    let result = open_at_size(&events, &mut seen, || {
        send.send(Action::Appearance(appearance::System {
            dark: true,
            reduced: true,
            ..Default::default()
        }))
        .unwrap();
        send.send(Action::Size(620, 440)).unwrap();
        Ok(())
    });
    assert_eq!(result.unwrap(), Some(((), (620, 440))));
    assert!(seen.full && seen.system.dark && seen.system.reduced);

    send.send(Action::Size(540, 480)).unwrap();
    assert_eq!(
        open_at_size::<()>(&events, &mut seen, || Err("unavailable".into())),
        Err("unavailable".into())
    );
}

#[cfg(all(feature = "tray", feature = "commands"))]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_relaunched_account_app_shows_its_hidden_window() {
    let auth = api::account::AuthConfig {
        grant: api::account::Grant::Password,
        issuer: "https://notes.example".into(),
        authorization_endpoint: String::new(),
        token_endpoint: "https://notes.example/token".into(),
        client_id: "notes".into(),
        scopes: Vec::new(),
        callback_uri: String::new(),
        access_secret: "auth.access_token".into(),
        token_request: None,
    };
    tray::tests::keep_an_account_app(
        "desktop::account::tests::seeded_a_relaunched_account_app_shows_its_hidden_window",
        |window| browser::launch("dev.exact.account", auth, None, |_| window()).unwrap(),
    );
}

fn north(step: &SignInStep) -> Result<Proof, AuthError> {
    granted(step, "north")
}

fn granted(step: &SignInStep, account: &str) -> Result<Proof, AuthError> {
    let SignInStep::Authorize { url } = step else {
        panic!("Notes signs in through the browser")
    };
    let provider = ureq::Agent::config_builder()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .new_agent();
    let reply = provider.get(url).query("account", account).call().unwrap();
    let callback = reply.headers()["Location"].to_str().unwrap();
    Ok(Proof::Callback(callback.to_owned()))
}

fn signed_in(
    source: &str,
    check: impl FnOnce(&Sender<Action>, &mut Pages, Frame, u64, &SharedStore<OAuthMemoryStore>),
) {
    session(
        source,
        #[cfg(feature = "script")]
        None,
        check,
    )
}

/// The manifest of Notes, signing in with a password.
fn password_manifest() -> String {
    let notes = include_str!("../../../../apps/notes/release/app.json");
    let auth = include_str!("../../../../contract/tests/fixtures/account/password-auth.json");
    let mut manifest: serde_json::Value = serde_json::from_str(notes).unwrap();
    manifest["auth"] = serde_json::from_str(auth).unwrap();
    manifest.to_string()
}

fn typed(username: &str, password: &str) -> Result<Proof, AuthError> {
    Ok(Proof::Password(exact_auth_oauth::Credentials {
        username: username.into(),
        password: password.into(),
    }))
}

/// A refused password leaves the person outside, a later one opens the account, and leaving
/// the attempt closes its sheet.
#[test]
fn a_password_opens_the_account_and_its_sheet_ends_with_the_attempt() {
    let fixture = fixture::notebook_with(fixture::NOTES, &password_manifest(), &[]).unwrap();
    let store = SharedStore::new(OAuthMemoryStore::new());
    let (channels, mut pages) = origin::tests::channels(
        Default::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let input = channels.input.clone();
    let (opened, sheets) = mpsc::channel();
    let (answer, answers) = mpsc::channel();
    let answers = Mutex::new(answers);
    let authorize: Authorize = Arc::new(move |step, cancel| {
        assert!(matches!(step, SignInStep::Password));
        opened.send(cancel.clone()).unwrap();
        let answers = answers.lock().unwrap();
        answers.recv_timeout(Duration::from_secs(8)).unwrap()
    });
    let config = fixture.config;
    let worker = std::thread::spawn(move || {
        let font = text::Font {
            row: 20.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: Some(pango::FontDescription::from_string("Sans 12")),
        };
        run(
            config,
            &store,
            authorize,
            font,
            channels,
            (540, 480),
            false,
            Answers::default(),
        )
    });
    let send = |action| input.send(action).unwrap();
    let mut shown = page(&mut pages);
    let mut press = |shown: &mut Frame, name: &str, next: &str| {
        send(Action::Presented(shown.receipt.id));
        send(Action::Press(target(shown, name).unwrap()));
        *shown = wait_for(&input, &mut pages, |f| target(f, next).is_some());
    };
    let sheet = || sheets.recv_timeout(Duration::from_secs(8)).unwrap();

    press(&mut shown, "Sign in", "Cancel sign in");
    let first = sheet();
    assert!(!first.is_cancelled());
    press(&mut shown, "Cancel sign in", "Sign in");
    assert!(first.is_cancelled(), "the sheet outlived its attempt");
    answer
        .send(typed("north", exact_auth_test_idp::PASSWORD))
        .unwrap();

    answer.send(typed("north", "guess")).unwrap();
    press(&mut shown, "Sign in", "Sign in");
    assert!(target(&shown, "New note").is_none());
    sheet();
    answer
        .send(typed("north", exact_auth_test_idp::PASSWORD))
        .unwrap();
    press(&mut shown, "Sign in", "Profile north");
    sheet();
    assert!(target(&shown, "New note").is_some());
    let served = fixture.provider.served();
    assert!(served.iter().all(|r| r.path != "/oauth/authorize"));
    let grants = served.iter().filter(|r| r.path == "/oauth/token");
    assert_eq!(grants.map(|r| r.status).collect::<Vec<_>>(), [400, 200]);
    send(Action::End);
    worker.join().unwrap().unwrap();
}

/// [`password_manifest`], for a service that takes JSON.
fn json_manifest() -> String {
    let mut manifest: serde_json::Value = serde_json::from_str(&password_manifest()).unwrap();
    manifest["auth"]["tokenRequest"] = serde_json::json!({
        "format": "json",
        "headers": {"apikey": "public-key"},
        "usernameField": "email",
        "subjectField": "user.id",
    });
    manifest.to_string()
}

/// Sign-in, renewal and the profile go to the addresses that the app declares, by either grant
/// and in the service's own request format.
#[test]
fn an_account_opens_at_the_declared_endpoints() {
    let code = include_str!("../../../../apps/notes/release/app.json").to_owned();
    for (manifest, browser) in [(code, 1), (password_manifest(), 0), (json_manifest(), 0)] {
        let fixture = fixture::notebook_at("/auth/v1", fixture::NOTES, &manifest, &[]).unwrap();
        let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
        let authorize: Authorize = Arc::new(|step, _| match step {
            SignInStep::Password => typed("north", exact_auth_test_idp::PASSWORD),
            step => north(step),
        });
        let (input, mut pages, ended) = window_of(&fixture, &store, authorize, false, |_| {});
        let outside = page(&mut pages);
        input.send(Action::Presented(outside.receipt.id)).unwrap();
        let sign_in = Action::Press(target(&outside, "Sign in").unwrap());
        input.send(sign_in).unwrap();
        wait_for(&input, &mut pages, |f| target(f, "Profile north").is_some());
        input.send(Action::End).unwrap();
        ended().unwrap();
        // The next launch renews the access that ended.
        fixture.provider.expire_access();
        let no_login: Authorize = Arc::new(|_, _| panic!("repeated sign-in"));
        let (input, mut pages, ended) = window_of(&fixture, &store, no_login, false, |_| {});
        wait_for(&input, &mut pages, |f| target(f, "Profile north").is_some());
        input.send(Action::End).unwrap();
        ended().unwrap();
        assert_eq!(fixture.provider.refreshes(), 1);
        let served = fixture.provider.served();
        let served: Vec<_> = served
            .iter()
            .map(|r| (r.method.as_str(), r.path.as_str(), r.status))
            .collect();
        let asked = [
            ("GET", "/auth/v1/oauth/authorize", 302),
            ("POST", "/auth/v1/oauth/token", 200),
            ("GET", "/auth/v1/api/me", 200),
            ("GET", "/auth/v1/api/me", 401),
            ("POST", "/auth/v1/oauth/token", 200),
            ("GET", "/auth/v1/api/me", 200),
        ];
        assert_eq!(served, asked[1 - browser..]);
    }
}

/// A stream carries the token of the account on the screen. What the last account's connection
/// still sends reaches nobody. The connection ends when its `when` turns false, and none opens
/// while the records of the account cannot.
#[cfg(feature = "event-streams")]
#[test]
fn a_stream_follows_the_account_and_drops_the_last_ones_events() {
    use crate::desktop::screen::tests::facts;
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let declared = format!(
        r#"source edits(scheme: string, motion: string) -> Profile:
  url "http://{}/edits/{{scheme}}/{{motion}}"
  header "Authorization" "Bearer {{secret:auth.access_token}}"

collection notes"#,
        server.local_addr().unwrap()
    );
    let source = facts::with_viewport(fixture::NOTES, "Notes")
        .replacen("collection notes", &declared, 1)
        .replacen(
            "  resource wall",
            r#"  state log = ""
  state paused = false
  resource event = edits(seen.prefersColorScheme, seen.prefersReducedMotion ? "less" : "all") when account.state == "signed-in" && !paused as shape Profile else empty(subject="")
  resource wall"#,
            1,
        )
        .replacen(
            "  action typeDraft",
            "  action record:\n    log = log + event.subject + \"|\"\n  action pause:\n    paused = !paused\n  action typeDraft",
            1,
        )
        .replacen(
            "    column gap=8:\n",
            "    column gap=8:\n      button `Heard ${log}`\n      button `Paused ${paused}` press=pause\n",
            1,
        );
    let fixture = fixture::notebook(&source).unwrap();
    let issuer = fixture.config.auth.issuer.clone();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let accounts = Mutex::new(vec!["south", "north"]);
    let authorize: Authorize = Arc::new(move |step, _| {
        let account = accounts.lock().unwrap().pop().unwrap();
        granted(step, account)
    });
    let streams =
        |channels: &mut worker::Channels| channels.streams = "event record - - 60000 0 0".into();
    let (input, mut pages, ended) = window_of(&fixture, &store, authorize, false, streams);
    let agent = reads::agent();
    // The provider says whose token the connection carries.
    let connect = |account: &str, path: &str| {
        let (mut stream, _) = server.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let lines = BufReader::new(&stream).lines().map(Result::unwrap);
        let lines: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
        assert_eq!(lines[0], format!("GET /edits/{path} HTTP/1.1"));
        let bearer = lines.iter().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("authorization").then_some(value)
        });
        let profile = agent.get(format!("{issuer}/api/me"));
        let reply = profile.header("Authorization", bearer.unwrap()).call();
        let body = reply.unwrap().body_mut().read_to_vec().unwrap();
        assert!(api::account::profile_matches(&body, account), "{account}");
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
        stream.write_all(head.as_bytes()).unwrap();
        stream
    };
    let event = |text: &str| format!("data: {{\"subject\":\"{text}\"}}\n\n");
    let send = |action| input.send(action).unwrap();
    let mut shown = page(&mut pages);
    let mut until = |shown: &Frame, press: Option<&str>, next: &str| {
        send(Action::Presented(shown.receipt.id));
        if let Some(name) = press {
            send(Action::Press(target(shown, name).unwrap()));
        }
        wait_for(&input, &mut pages, |f| target(f, next).is_some())
    };
    send(Action::Appearance(appearance::System {
        dark: true,
        reduced: true,
        ..Default::default()
    }));
    shown = until(&shown, Some("Sign in"), "Profile north");
    let mut first = connect("north", "dark/less");
    for text in ["one", "two"] {
        first.write_all(event(text).as_bytes()).unwrap();
    }
    shown = until(&shown, None, "Heard one|two|");
    let closed = |mut stream: std::net::TcpStream| {
        // A socket that a shutdown cut off can read as reset.
        let reset = |e: std::io::Error| e.kind() == std::io::ErrorKind::ConnectionReset;
        let end = stream.read(&mut [0]);
        assert!(end.map_or_else(reset, |n| n == 0), "it stayed open");
    };
    shown = until(&shown, Some("Paused false"), "Paused true");
    closed(first);
    shown = until(&shown, Some("Paused true"), "Paused false");
    let mut first = connect("north", "dark/less");
    shown = until(&shown, Some("Sign out"), "Sign in");
    let _ = first.write_all(event("late").as_bytes());
    closed(first);
    shown = until(&shown, Some("Sign in"), "Profile south");
    let mut second = connect("south", "dark/less");
    second.write_all(event("three").as_bytes()).unwrap();
    until(&shown, None, "Heard three|");

    // The first window still has the records open.
    let no_login: Authorize = Arc::new(|_, _| panic!("repeated browser login"));
    let (other, mut pages, leaving) = window_of(&fixture, &store, no_login, false, streams);
    let refusal = page(&mut pages).refusal.unwrap();
    send(Action::End);
    ended().unwrap();
    other.send(Action::Retry(refusal.id)).unwrap();
    let mut third = connect("south", "light/all");
    third.write_all(event("four").as_bytes()).unwrap();
    wait_for(&other, &mut pages, |f| target(f, "Heard four|").is_some());
    other.send(Action::End).unwrap();
    leaving().unwrap();
}

/// Notes with a greeting and a time in the languages of `TABLES`.
fn translated() -> fixture::Notebook {
    let greeting = r#"    column gap=8:
      button t("greeting", name="Exact")
      button formatTime(54000000, 0, "short")
      button `Opened at ${openedAt}`
"#;
    let notes = "component Notes:\n";
    let opened = format!("{notes}  state openedAt = formatTime(54000000, 0, \"short\")\n");
    let source =
        fixture::NOTES
            .replacen(notes, &opened, 1)
            .replacen("    column gap=8:\n", greeting, 1);
    let manifest = include_str!("../../../../apps/notes/release/app.json");
    fixture::notebook_with(&source, manifest, crate::desktop::language::tests::TABLES).unwrap()
}

/// Signing in opens a second engine, which takes the same languages and clock as the page outside.
#[test]
fn an_account_opens_in_the_second_language() {
    crate::desktop::language::tests::abroad(
        "account::tests::an_account_opens_in_the_second_language",
        || {
            let fixture = translated();
            let config = fixture.config;
            let (mut channels, mut pages) = origin::tests::channels(
                Default::default(),
                #[cfg(feature = "commands")]
                true,
            );
            channels.seen.system.hours = Some(language::Hours::Twelve);
            let input = channels.input.clone();
            let worker = std::thread::spawn(move || {
                let font = text::Font {
                    row: 20.,
                    edges: 0.,
                    slider: 0.,
                    round: true,
                    theme: None,
                };
                run(
                    config,
                    &SharedStore::new(OAuthMemoryStore::new()),
                    Arc::new(|step, _| north(step)),
                    font,
                    channels,
                    (540, 480),
                    false,
                    Answers::default(),
                )
            });
            let outside = page(&mut pages);
            assert!(target(&outside, "Hallo, Exact").is_some());
            assert!(target(&outside, "Opened at 03:00 PM").is_some());
            input.send(Action::Presented(outside.receipt.id)).unwrap();
            let sign_in = Action::Press(target(&outside, "Sign in").unwrap());
            input.send(sign_in).unwrap();
            let inside = wait_for(&input, &mut pages, |f| target(f, "New note").is_some());
            assert!(target(&inside, "Hallo, Exact").is_some());
            assert!(target(&inside, "Opened at 03:00 PM").is_some());
            input.send(Action::Presented(inside.receipt.id)).unwrap();
            let unset = appearance::System::default();
            input.send(Action::Appearance(unset)).unwrap();
            wait_for(&input, &mut pages, |f| target(f, "15:00").is_some());
            input.send(Action::End).unwrap();
            worker.join().unwrap().unwrap();
        },
    );
}

/// The sheet sends what was typed once both fields hold text, names the service that receives
/// it, and answers that the person cancelled however else it ends.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn the_password_sheet_answers_once_and_names_its_service() {
    let parent = Window::new();
    parent.present();
    let open = || {
        let (reply, answers) = mpsc::channel();
        let cancel = Cancellable::new();
        let service = "https://notes.example";
        let sheet = password::show(&parent, "Notes", service, cancel.clone(), reply);
        (sheet, cancel, answers)
    };
    fn find<T: IsA<gtk4::Widget>>(root: &gtk4::Widget, found: &mut Vec<T>) {
        let mut child = root.first_child();
        while let Some(widget) = child {
            match widget.clone().downcast::<T>() {
                Ok(widget) => found.push(widget),
                Err(widget) => find(&widget, found),
            }
            child = widget.next_sibling();
        }
    }
    fn all<T: IsA<gtk4::Widget>>(window: &Window) -> Vec<T> {
        let mut found = Vec::new();
        find(window.upcast_ref(), &mut found);
        found
    }
    // Activating the default button shows the press before it clicks, so the loop runs until
    // the answer arrives.
    let answered = |answers: mpsc::Receiver<_>| {
        let context = glib::MainContext::default();
        let ended = Rc::new(Cell::new(false));
        let end = ended.clone();
        glib::timeout_add_local_once(Duration::from_secs(5), move || end.set(true));
        loop {
            if let Ok(answer) = answers.try_recv() {
                return answer;
            }
            assert!(!ended.get(), "the sheet did not answer");
            context.iteration(true);
        }
    };

    let (sheet, _, answers) = open();
    assert!(sheet.is_modal());
    let labels = all::<gtk4::Label>(&sheet);
    assert!(labels
        .iter()
        .any(|l| l.text() == "Sent to https://notes.example"));
    let submit = sheet.default_widget().unwrap();
    let user = all::<gtk4::Entry>(&sheet).remove(0);
    let secret = all::<gtk4::PasswordEntry>(&sheet).remove(0);
    for field in [user.upcast_ref::<gtk4::Widget>(), secret.upcast_ref()] {
        assert!(gtk4::test_accessible_has_relation(
            field,
            gtk4::AccessibleRelation::LabelledBy
        ));
    }
    user.set_text("alice");
    assert!(!submit.is_sensitive());
    secret.set_text("open sesame");
    assert!(submit.is_sensitive());
    // The Return key activates the text inside the entry.
    let text = user.delegate().and_downcast::<gtk4::Text>().unwrap();
    text.emit_activate();
    let answer = answered(answers);
    let Ok(Proof::Password(typed)) = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(
        (typed.username, typed.password),
        ("alice".into(), "open sesame".into())
    );
    assert!(!sheet.is_visible());

    // The Cancel button, the window's own close and the end of the attempt.
    for end in 0..3 {
        let (sheet, cancel, answers) = open();
        match end {
            0 => all::<gtk4::Button>(&sheet)
                .iter()
                .find(|b| b.label().as_deref() == Some("Cancel"))
                .unwrap()
                .emit_clicked(),
            1 => sheet.close(),
            _ => cancel.cancel(),
        }
        let answer = answered(answers);
        assert!(matches!(answer, Err(AuthError::AccessDenied)), "{answer:?}");
        assert!(!sheet.is_visible());
    }
    parent.close();
}

fn session(
    source: &str,
    #[cfg(feature = "script")] script: Option<&str>,
    check: impl FnOnce(&Sender<Action>, &mut Pages, Frame, u64, &SharedStore<OAuthMemoryStore>),
) {
    let fixture::Notebook {
        config,
        provider: _provider,
        data: _data,
    } = fixture::notebook(source).unwrap();
    let (channels, mut pages) = origin::tests::channels(
        Default::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let input = channels.input.clone();
    let (started, active) = mpsc::channel();
    let (allow, waiting) = mpsc::channel();
    let waiting = Mutex::new(waiting);
    let authorize: Authorize = Arc::new(move |step, _| {
        started.send(()).unwrap();
        waiting
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap();
        north(step)
    });
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    #[cfg(feature = "script")]
    let program = script.map(|source| {
        use exact_plan::collection::{Admission, CollectionPlan};
        let plan =
            CollectionPlan::decode_with_account(&config.envelope, Admission::Open, config.read)
                .unwrap()
                .into_plan();
        let module = exact_js_ibex_compile::compile_module("app.ts", source)
            .unwrap()
            .bytes;
        (plan, module)
    });
    let worker_store = store.clone();
    let handle = std::thread::spawn(move || {
        let font = text::Font {
            row: 20.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: Some(pango::FontDescription::from_string("Sans 12")),
        };
        let mut channels = channels;
        let (store, size) =
            open_at_size(&channels.events, &mut channels.seen, || Ok(worker_store))?.unwrap();
        run(
            config,
            &store,
            authorize,
            font,
            channels,
            size,
            false,
            Answers {
                #[cfg(feature = "script")]
                script: program,
                ..Default::default()
            },
        )
    });
    let send = |action| input.send(action).unwrap();
    send(Action::Wake);
    send(Action::Size(540, 480));
    let initial = page(&mut pages);
    let sign_in = target(&initial, "Sign in").unwrap();
    send(Action::Presented(initial.receipt.id));
    send(Action::Press(sign_in));
    active.recv_timeout(Duration::from_secs(8)).unwrap();
    send(Action::Size(530, 470));
    let held = page(&mut pages);
    assert!(target(&held, "Cancel sign in").is_some());
    assert!(target(&held, "Sign in").is_none());
    send(Action::Press(sign_in));
    allow.send(()).unwrap();

    let blank = page(&mut pages);
    assert!(matches!(blank.screen, Screen::Waiting));
    assert!(blank.controls.is_empty());
    assert!(blank.background.is_none());
    assert!(held.screen.expired());
    let next = page(&mut pages);
    let field = target(&next, "New note").expect("first account screen has its rows");
    assert_ne!(field.visit, sign_in.visit);
    send(Action::Presented(held.receipt.id));
    // The profile's reply paints this page once more. A check names the frame that it answers, so
    // it starts from the last one.
    let next = match target(&next, "Profile north") {
        Some(_) => next,
        None => {
            send(Action::Presented(next.receipt.id));
            wait_for(&input, &mut pages, |f| target(f, "Profile north").is_some())
        }
    };
    send(Action::Presented(next.receipt.id));
    #[cfg(feature = "script")]
    if script.is_some() {
        allow.send(()).unwrap();
    }
    check(&input, &mut pages, next, sign_in.visit, &store);
    send(Action::End);
    handle.join().unwrap().unwrap();
}

/// Timers run on the page before sign-in and on the page of the account.
#[test]
fn timers_run_before_and_after_sign_in() {
    let source = fixture::NOTES
        .replacen(
            "  action typeDraft",
            "  state welcome = \"Wait\"
  state beats = 0
  task greet mount:
    after(20, greeted)
  task beat when signedIn && beats < 3:
    every(20, beaten)
  action greeted:
    welcome = signedIn ? \"Inside\" : \"Outside\"
  action beaten:
    beats = beats + 1
  action typeDraft",
            1,
        )
        .replacen(
            "    column gap=8:\n",
            "    column gap=8:\n      button `${welcome} ${beats}`\n",
            1,
        );
    let fixture = fixture::notebook(&source).unwrap();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let authorize: Authorize = Arc::new(|step, _| north(step));
    let (input, mut pages, ended) = window_of(&fixture, &store, authorize, false, |_| {});
    let outside = wait_for(&input, &mut pages, |f| target(f, "Outside 0").is_some());
    input.send(Action::Presented(outside.receipt.id)).unwrap();
    let sign_in = Action::Press(target(&outside, "Sign in").unwrap());
    input.send(sign_in).unwrap();
    wait_for(&input, &mut pages, |f| target(f, "Inside 3").is_some());
    input.send(Action::End).unwrap();
    ended().unwrap();
}

/// The wall clock is read in a wake of an app that reads a date, and in no other.
#[test]
fn a_timer_reads_the_wall_clock_only_for_an_app_that_reads_a_date() {
    let ticking = fixture::NOTES.replacen(
        "  action typeDraft",
        "  state beats = 0
  task beat mount:
    every(20, beaten)
  action beaten:
    beats = beats + 1
  action typeDraft",
        1,
    );
    let undated = ticking
        .replace("  resource wall = exactTime() as shape Clock\n", "")
        .replace("wall.epochAtZero + ", "");
    for (source, dated) in [(ticking, true), (undated, false)] {
        let fixture = fixture::notebook(&source).unwrap();
        let store = SharedStore::new(OAuthMemoryStore::new());
        let (mut channels, _pages) = origin::tests::channels(
            Default::default(),
            #[cfg(feature = "commands")]
            true,
        );
        let mut session = start(
            fixture.config,
            &store,
            Arc::new(|step, _| north(step)),
            crate::desktop::screen::tests::facts::font(),
            &mut channels,
            (540, 480),
            false,
            Answers::default(),
        )
        .unwrap();
        assert_eq!(session.timed, dated);
        assert_eq!(session.wall.deadline(None), Some(1000.));
        // The window has been open for five seconds.
        session.wall.origin -= Duration::from_secs(5);
        assert!(session.deadline().is_some_and(|due| due < 5000.));
        session.wake(5000.).unwrap();
        let engine = session.door.engine_ref().unwrap();
        assert!(matches!(engine.slot("beats"), Some(exact_plan::Value::Number(n)) if *n > 0.));
        let next = session.wall.deadline(None).unwrap();
        assert_eq!(next > 1000., dated, "the next read is due at {next}");
    }
}

#[test]
fn seeded_submit_only_writes_the_current_account_field() {
    let source = fixture::NOTES.replace("input=typeDraft", "input=typeDraft submit=add");
    signed_in(&source, |input, pages, list, retired, _| {
        let field = target(&list, "New note").unwrap();
        let send = |a| input.send(a).unwrap();
        send(Action::Editor(field, 1, true, None));
        send(Action::Edit(field, 1, "Birch".into()));
        send(Action::Submit(
            Target {
                visit: retired,
                ..field
            },
            1,
        ));
        send(Action::Editor(field, 1, false, None));
        send(Action::Editor(field, 2, true, None));
        send(Action::Submit(field, 1));
        send(Action::Size(520, 460));
        let draft = wait_for(input, pages, |f| f.size == (520, 460));
        assert!(note_ids(&draft).is_empty());
        send(Action::Presented(draft.receipt.id));
        send(Action::Submit(field, 2));
        let saved = wait_for(input, pages, |f| {
            target(f, "Birch").is_some() && target(f, "Adding…").is_none()
        });
        assert_eq!(note_ids(&saved).len(), 1);
        assert!(target(&saved, "Profile north").is_some());
    });
}

#[test]
fn seeded_pending_paint_cannot_strand_or_edit_a_replacement_account() {
    signed_in(
        fixture::NOTES,
        |input, pages, next, retired_visit, store| {
            let send = |action| input.send(action).unwrap();
            let field = target(&next, "New note").unwrap();
            let retired = Target {
                visit: retired_visit,
                ..field
            };
            send(Action::Edit(retired, 1, "previous draft".into()));
            send(Action::Size(510, 460));
            loop {
                let frame = page(pages);
                let draft = frame.controls.iter().find(|c| c.target == field).unwrap();
                assert!(draft.meta.value.as_deref().unwrap_or("").is_empty());
                if frame.size == (510, 460) {
                    break;
                }
                send(Action::Presented(frame.receipt.id));
            }
            // Retire an already signed-in editor while its final paint is still outstanding.
            store.backend().set_locked(true);
            send(Action::Wake);
            let cleared = page(pages);
            assert!(matches!(cleared.screen, Screen::Waiting));
            assert!(next.screen.expired());
            let locked = page(pages);
            assert!(target(&locked, "Sign in").is_some());
            assert!(target(&locked, "New note").is_none());
            assert!(target(&locked, "Profile north").is_none());
        },
    );
}

fn note_ids(frame: &Frame) -> Vec<&str> {
    frame
        .controls
        .iter()
        .filter_map(|c| c.meta.test_id.as_deref()?.strip_prefix("open-"))
        .collect()
}

fn open_first(input: &Sender<Action>, pages: &mut Pages, list: &Frame) -> Frame {
    let send = |action| input.send(action).unwrap();
    assert!(list.back.is_none());
    send(Action::Edit(
        target(list, "New note").unwrap(),
        1,
        "first".into(),
    ));
    send(Action::Press(target(list, "Add note").unwrap()));
    let row = wait_for(input, pages, |f| {
        target(f, "first").is_some() && target(f, "Adding…").is_none()
    });
    send(Action::Presented(row.receipt.id));
    send(Action::Press(target(&row, "first").unwrap()));
    wait_for(input, pages, |f| target(f, "Title").is_some())
}

#[test]
fn seeded_an_account_window_gets_the_scroll_commands() {
    use crate::host::Aimed;
    let source = fixture::NOTES
        .replace(
            "  action add:",
            r#"  action down:
    scrollBy("rows", 0, 40)
    scrollIntoView("rows", 30, block="end")
  action add:"#,
        )
        .replace(
            r#"button "Add note" press=add testId="add""#,
            r#"button "Down" press=down
          list id="rows" virtualized=true listStyle="none" height=100 flex-shrink=0 estimated-item-height=20:
            for n in range(40) key=n:
              text `Row ${n}` height=20"#,
        );
    signed_in(&source, |input, pages, shown, _, _| {
        input.send(Action::Presented(shown.receipt.id)).unwrap();
        let down = target(&shown, "Down").unwrap();
        input.send(Action::Press(down)).unwrap();
        let moved = wait_for(input, pages, |f| !f.aim.is_empty());
        let [(first, Aimed::ScrollBy(by)), (second, Aimed::ScrollWithin(aim))] = moved.aim[..]
        else {
            panic!("{:?}", moved.aim);
        };
        assert_eq!((first, by), (second, [0., 40.].map(f32::to_bits)));
        assert_eq!(aim.within.map(f64::from_bits), [31. * 20. - 100.; 2]);
        assert!(target(&moved, "Row 30").is_some());
    });
}

#[test]
fn seeded_back_cannot_pop_a_later_visit_to_the_same_note() {
    signed_in(fixture::NOTES, |input, pages, list, retired, _| {
        let send = |action| input.send(action).unwrap();
        let present = |frame: &Frame| send(Action::Presented(frame.receipt.id));
        let press = |frame: &Frame, name| send(Action::Press(target(frame, name).unwrap()));
        let detail = open_first(input, pages, &list);
        let mut wait = |ready: fn(&Frame) -> bool| wait_for(input, pages, ready);
        let keys = note_ids(&detail);
        assert_eq!(keys.len(), 1);
        let old = detail.back.expect("Back from an open note");
        present(&detail);
        send(Action::Edit(
            target(&detail, "Title").unwrap(),
            2,
            "edited".into(),
        ));
        press(&detail, "Save");
        let saved = wait(|f| target(f, "edited").is_some() && target(f, "Done").is_some());
        assert_eq!(saved.back, Some(old));
        send(Action::Back(old));
        present(&saved);
        let home = wait(|f| target(f, "New note").is_some());
        assert!(home.back.is_none());
        assert!(target(&home, "first").is_none());
        present(&home);
        press(&home, "edited");
        let reopened = wait(|f| target(f, "Title").is_some());
        assert_eq!(reopened.url, detail.url);
        let current = reopened.back.unwrap();
        assert_ne!(current, old);
        // Both inputs wait behind the paint of the replacement editor.
        send(Action::Back(retired));
        send(Action::Back(old));
        send(Action::Size(520, 480));
        present(&reopened);
        let still_open = wait(|f| f.size == (520, 480));
        assert_eq!(still_open.back, Some(current));
        assert!(target(&still_open, "Title").is_some());
        present(&still_open);
        send(Action::Back(current));
        let list = wait(|f| target(f, "New note").is_some());
        assert!(list.back.is_none());
        assert!(target(&list, "edited").is_some());
        assert_eq!(note_ids(&list), keys);
    });
}

#[test]
fn seeded_repeated_dialog_back_cannot_leave_the_editor() {
    let source = fixture::NOTES
        .replace(
            "  action home:",
            r#"  action ask:
    showModal("confirm")
  action home:"#,
        )
        .replace(
            "          if !pending(saved):",
            r#"          button "Ask" press=ask
          dialog id="confirm" width="12rem" padding=8:
            text "Confirm"
          if !pending(saved):"#,
        );
    signed_in(&source, |input, pages, list, _, _| {
        let send = |action| input.send(action).unwrap();
        let editor = open_first(input, pages, &list);
        send(Action::Presented(editor.receipt.id));
        send(Action::Press(target(&editor, "Ask").unwrap()));
        let dialog = wait_for(input, pages, |f| f.dialog.is_some());
        let back = dialog.back.unwrap();
        assert_ne!(Some(back), editor.back);
        send(Action::Back(back));
        send(Action::Back(back));
        send(Action::Size(520, 480));
        send(Action::Presented(dialog.receipt.id));
        let shown = wait_for(input, pages, |f| f.size == (520, 480));
        assert!(shown.dialog.is_none());
        assert_eq!(shown.back, editor.back);
        assert!(target(&shown, "Title").is_some());
    });
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_commands_expire_with_the_account() {
    let source = fixture::NOTES.replace(
        "press=add",
        r#"press=add -exact-menu="file" aria-keyshortcuts="Meta+S""#,
    );
    signed_in(&source, |input, pages, list, retired, store| {
        let send = |a| input.send(a).unwrap();
        let field = target(&list, "New note").unwrap();
        let save = target(&list, "Add note").unwrap();
        let old = Target {
            visit: retired,
            ..save
        };
        let key = commands::Chord::authored("Control+S").unwrap();
        assert!(list.commands.owns(save, Some(&key)));
        send(Action::Edit(field, 1, "Elm".into()));
        send(Action::Command(old, Some(key.clone())));
        send(Action::Command(old, None));
        send(Action::Size(520, 440));
        let draft = wait_for(input, pages, |f| f.size == (520, 440));
        assert!(note_ids(&draft).is_empty());
        send(Action::Presented(draft.receipt.id));
        send(Action::Edit(field, 2, "Pine".into()));
        send(Action::Command(save, None));
        let saved = wait_for(input, pages, |f| {
            target(f, "Pine").is_some() && target(f, "Adding…").is_none()
        });
        assert_eq!(note_ids(&saved).len(), 1);
        store.backend().set_locked(true);
        send(Action::Wake);
        let blank = page(pages);
        assert!(matches!(blank.screen, Screen::Waiting));
        assert!(!blank.commands.owns(save, None));
        assert!(saved.screen.expired());
        send(Action::Command(save, Some(key)));
        send(Action::Command(save, None));
        let locked = page(pages);
        assert!(target(&locked, "Sign in").is_some());
        assert!(target(&locked, "Pine").is_none());
    });
}

#[cfg(all(feature = "commands", feature = "tray"))]
#[test]
fn seeded_a_status_item_leaves_with_the_account_and_returns() {
    let item = r#"column gap=8:
      button "Notes" -exact-menu="status" title=(signedIn ? "Signed in" : "Signed out") popovertarget="item"
      column id="item" popover="auto" role="menu" position="absolute":
        button "Leave" press=leave"#;
    let source = fixture::NOTES.replacen("column gap=8:", item, 1).replacen(
        "  view:",
        "  action leave:\n    close()\n  view:",
        1,
    );
    signed_in(&source, |input, pages, list, _, store| {
        let send = |a| input.send(a).unwrap();
        let tip = |f: &Frame| f.status.first().map(|item| item.status.tip.clone());
        assert_eq!(tip(&list).as_deref(), Some("Signed in"));
        store.backend().set_locked(true);
        send(Action::Wake);
        // The panel drops the item with the screen, so that nobody presses a retired row.
        let blank = page(pages);
        assert!(matches!(blank.screen, Screen::Waiting));
        assert_eq!(tip(&blank), None);
        let locked = wait_for(input, pages, |f| target(f, "Sign in").is_some());
        assert_eq!(tip(&locked).as_deref(), Some("Signed out"));
        send(Action::Presented(locked.receipt.id));
        // The next screen numbers its nodes as the last one did, so only the screen tells a
        // click that was on its way from a new one.
        let row = |f: &Frame| f.status[0].status.menu[0].clone().unwrap();
        assert_eq!(row(&list), row(&locked));
        let press = |f: &Frame| Action::Status(f.status[0].era, row(f).node, row(f).generation);
        send(press(&list));
        send(Action::Size(530, 450));
        let still = wait_for(input, pages, |f| f.closes || f.size == (530, 450));
        assert!(
            !still.closes,
            "a click for the last account closed the window"
        );
        send(Action::Presented(still.receipt.id));
        send(press(&still));
        wait_for(input, pages, |f| f.closes);
    });
}

#[test]
fn seeded_an_account_app_asks_for_the_full_screen_and_closes_its_window() {
    let source = fixture::NOTES
        .replacen(
            "column gap=8:",
            "column gap=8:\n      button \"Fill\" press=fill\n      button \"Leave\" press=leave",
            1,
        )
        .replacen(
            "  view:",
            "  action fill:\n    requestFullscreen()\n  action leave:\n    close()\n  view:",
            1,
        );
    signed_in(&source, |input, pages, list, _, _| {
        let press = |name| {
            let press = Action::Press(target(&list, name).unwrap());
            input.send(press).unwrap();
        };
        press("Fill");
        wait_for(input, pages, |f| f.fill == Some(true));
        press("Leave");
        wait_for(input, pages, |f| f.closes);
    });
}

#[test]
fn each_page_of_an_account_reads_what_the_window_reports() {
    use crate::desktop::screen::tests::facts;
    let source = facts::with_viewport(fixture::NOTES, "Notes").replacen(
        "column gap=8:",
        &format!("column gap=8:\n      {}", facts::SHOW),
        1,
    );
    signed_in(&source, |input, pages, _, _, store| {
        let send = |action| input.send(action).unwrap();
        send(Action::Size(540, 480));
        facts::follow(input, pages, "540x480 browser:false light false");
        // The second size waits behind a frame that is never shown.
        send(Action::Size(700, 510));
        wait_for(input, pages, |f| f.size == (700, 510));
        send(Action::Size(620, 440));
        store.backend().set_locked(true);
        send(Action::Wake);
        // The page outside has an engine of its own.
        let outside = wait_for(input, pages, |f| {
            let facts = "620x440 browser:false dark true";
            target(f, "Sign in").is_some() && target(f, facts).is_some()
        });
        send(Action::Presented(outside.receipt.id));
    });
}

#[path = "collection_tests.rs"]
mod collection;

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_links_retire_pending_browser_approval_on_lock() {
    use origin::tests::{approval, click};
    let source = fixture::NOTES.replace(
        "          if !pending(saved):",
        r#"          link href="https://example.com/help" aria-label="Help":
            text "Help"
          if !pending(saved):"#,
    );
    signed_in(&source, |input, pages, list, _, store| {
        let send = |a| input.send(a).unwrap();
        let editor = open_first(input, pages, &list);
        send(Action::Presented(editor.receipt.id));
        let grant = approval(input, &editor);
        let (queued, mut reply) = click(&editor, "Help");
        store.backend().set_locked(true);
        send(Action::Wake);
        assert!(matches!(page(pages).screen, Screen::Waiting));
        let locked = page(pages);
        assert!(editor.screen.expired());
        grant.submit(|_| panic!("Retired account opened a browser"));
        send(Action::Presented(locked.receipt.id));
        send(queued);
        send(Action::Size(510, 460));
        let next = wait_for(input, pages, |f| f.size == (510, 460));
        assert!(target(&next, "Sign in").is_some());
        assert!(reply.try_recv().is_err());
    });
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_markdown_retires_the_editor_before_a_late_edit() {
    let source = fixture::NOTES.replace(
        "input value=title",
        r#"textarea markup="markdown" value=title"#,
    );
    signed_in(&source, |input, pages, list, _, store| {
        let send = |a| input.send(a).unwrap();
        let editor = open_first(input, pages, &list);
        let body = editor.controls.iter().find(|c| c.name == "Title").unwrap();
        assert!(body.multiline && body.meta.markup_markdown);
        send(Action::Presented(editor.receipt.id));
        send(Action::Edit(body.target, 1, "**draft**".into()));
        let draft = wait_for(input, pages, |f| {
            f.controls.iter().any(|c| c.title == "**draft**")
        });
        store.backend().set_locked(true);
        send(Action::Wake);
        let blank = page(pages);
        assert!(matches!(blank.screen, Screen::Waiting));
        assert!(draft.screen.expired());
        send(Action::Edit(body.target, 2, "late".into()));
        send(Action::Press(target(&draft, "Save").unwrap()));
        send(Action::Size(511, 470));
        let locked = wait_for(input, pages, |f| f.size == (511, 470));
        assert!(target(&locked, "Sign in").is_some());
        assert!(target(&locked, "Title").is_none());
        assert!(note_ids(&locked).is_empty());
    });
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_hover_stays_with_its_account() {
    let source = fixture::NOTES
        .replace("  state draftText", "  state trace = \"\"\n  state draftText")
        .replace("  action typeDraft", "  action over(inside: bool):\n    trace = trace + (inside ? \"+\" : \"-\")\n  action typeDraft")
        .replace("    column gap=8:", "    column gap=8:\n      text `Trace ${trace}`")
        .replace("input value=draft ", "input hover=over value=draft ");
    signed_in(&source, |input, pages, list, retired, _| {
        let field = target(&list, "New note").unwrap();
        let stale = Target {
            visit: retired,
            ..field
        };
        for (t, entered) in [(stale, true), (field, true), (stale, false), (field, false)] {
            input
                .send(Action::Hover(t, entered.then_some([0.; 4]), None))
                .unwrap();
        }
        input.send(Action::Size(520, 460)).unwrap();
        let frame = wait_for(input, pages, |f| f.size == (520, 460));
        assert!(target(&frame, "Trace +-").is_some());
    });
}

#[test]
fn seeded_field_group_only_sees_the_live_account_visit() {
    let source = fixture::NOTES
        .replace("  state draftText", "  state trace = \"\"\n  state draftText")
        .replace("  action typeDraft", "  action visit(tag: string, e: FocusEvent):\n    trace = trace + tag + e.target\n  action typeDraft")
        .replace("    column gap=8:", "    column gap=8 focusin=visit(\"+\") focusout=visit(\"-\"):\n      text `Trace ${trace}`")
        .replace("input value=draft ", "input id=\"draft\" value=draft ");
    signed_in(&source, |input, pages, next, retired, _| {
        let field = target(&next, "New note").unwrap();
        let stale = Target {
            visit: retired,
            ..field
        };
        for (target, serial, entered) in [
            (stale, 1, true),
            (field, 2, true),
            (stale, 2, false),
            (field, 1, false),
            (field, 2, false),
        ] {
            input
                .send(Action::Editor(target, serial, entered, None))
                .unwrap();
        }
        input.send(Action::Size(520, 460)).unwrap();
        let log = wait_for(input, pages, |f| f.size == (520, 460));
        assert!(target(&log, "Trace +draft-draft").is_some());
    });
}

#[cfg(feature = "commands")]
#[test]
fn seeded_text_commands_ignore_a_retired_account() {
    let source = fixture::NOTES
        .replace(
            "  action typeDraft",
            "  action choose:\n    setRangeText(\"note\", \"Oak\")\n  action typeDraft",
        )
        .replace("input value=draft ", "input id=\"note\" value=draft ")
        .replace(
            "    column gap=8:",
            "    column gap=8:\n      button \"Choose\" press=choose",
        );
    signed_in(&source, |input, pages, list, retired, _| {
        let press = target(&list, "Choose").unwrap();
        let field = target(&list, "New note").unwrap();
        input
            .send(Action::Press(Target {
                visit: retired,
                ..press
            }))
            .unwrap();
        input.send(Action::Size(520, 460)).unwrap();
        let resized = wait_for(input, pages, |f| f.size == (520, 460));
        assert!(resized.aim.is_empty());
        input.send(Action::Presented(resized.receipt.id)).unwrap();
        input.send(Action::Press(press)).unwrap();
        let command = wait_for(input, pages, |f| !f.aim.is_empty());
        use crate::host::Aimed;
        use exact_core_engine::EditorCommand;
        let [(node, Aimed::Edit(EditorCommand::Replace(edit)))] = command.aim.as_slice() else {
            panic!("expected one replacement");
        };
        assert_eq!(*node, field.node);
        assert_eq!(edit.text, "Oak");
    });
}

#[cfg(feature = "script")]
#[test]
fn the_script_before_sign_in_knows_the_window_on_its_first_call() {
    use crate::desktop::screen::tests::facts;
    let fixture = fixture::notebook(&facts::script_source(fixture::NOTES, "Notes")).unwrap();
    let store = SharedStore::new(OAuthMemoryStore::new());
    let font = facts::font();
    let window = WindowState {
        size: (540, 480),
        facts: WindowFacts {
            dark: true,
            reduced: true,
            full: true,
            pointers: 0,
            screen: 0,
            page: [0.; 2],
        },
        hours: None,
    };
    let open = opener(
        font,
        Rc::new(Cell::new(window)),
        #[cfg(feature = "event-streams")]
        String::new(),
    );
    let mut door = AccountDoor::open(fixture.config, &store, open, Arc::new(|| {})).unwrap();
    facts::check_first_call(door.take_outbound().calls);
}

#[cfg(feature = "script")]
#[test]
fn seeded_account_script_restarts_for_the_same_login_and_keeps_the_saved_note() {
    let source = fixture::NOTES
        .replace("  action typeDraft", "  resource preview = heading(draft) when signedIn as shape string else empty()\n  action typeDraft")
        .replace("          input value=draft", "          text preview\n          input value=draft");
    let module = r#"
        let previous = "";
        export function heading(s: string): string {
            if (s !== "") previous = s;
            return previous ? "Preview " + previous : "Fresh";
        }"#;
    session(&source, Some(module), |input, pages, next, _, _| {
        let send = |action| input.send(action).unwrap();
        let field = target(&next, "New note").unwrap();
        send(Action::Edit(field, 1, "Fir".into()));
        let preview = wait_for(input, pages, |f| target(f, "Preview Fir").is_some());
        send(Action::Presented(preview.receipt.id));
        send(Action::Press(target(&preview, "Add note").unwrap()));
        let saved = wait_for(input, pages, |f| {
            target(f, "Fir").is_some() && target(f, "Adding…").is_none()
        });
        send(Action::Presented(saved.receipt.id));
        send(Action::Press(target(&saved, "Sign out").unwrap()));
        let outside = wait_for(input, pages, |f| target(f, "Sign in").is_some());
        assert!(saved.screen.expired());
        assert!(target(&outside, "Preview Fir").is_none());
        send(Action::Presented(outside.receipt.id));
        send(Action::Press(target(&outside, "Sign in").unwrap()));
        let again = wait_for(input, pages, |f| {
            ["Fresh", "Profile north", "Fir"]
                .map(|name| target(f, name))
                .iter()
                .all(Option::is_some)
        });
        assert_ne!(target(&again, "New note").unwrap().visit, field.visit);
    });
}

/// Another window of the same app. The last value waits for its end.
fn window_of(
    fixture: &fixture::Notebook,
    store: &Arc<SharedStore<OAuthMemoryStore>>,
    authorize: Authorize,
    dev: bool,
    prepare: impl FnOnce(&mut worker::Channels),
) -> (Sender<Action>, Pages, impl FnOnce() -> Result<(), String>) {
    answering(fixture, store, authorize, dev, prepare, Answers::default())
}

fn answering(
    fixture: &fixture::Notebook,
    store: &Arc<SharedStore<OAuthMemoryStore>>,
    authorize: Authorize,
    dev: bool,
    prepare: impl FnOnce(&mut worker::Channels),
    answers: Answers,
) -> (Sender<Action>, Pages, impl FnOnce() -> Result<(), String>) {
    let cfg = &fixture.config;
    let config = DoorConfig {
        second_client: None,
        auth: cfg.auth.clone(),
        envelope: cfg.envelope.clone(),
        read: cfg.read,
        base: cfg.base.clone(),
        grants: cfg.grants.clone(),
        url: cfg.url.clone(),
        silent: cfg.silent,
    };
    let (mut channels, pages) = origin::tests::channels(
        Default::default(),
        #[cfg(feature = "commands")]
        true,
    );
    prepare(&mut channels);
    let input = channels.input.clone();
    let store = store.clone();
    let (finished, result) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let outcome = run(
            config,
            &store,
            authorize,
            text::Font {
                row: 20.,
                edges: 0.,
                slider: 0.,
                round: true,
                theme: Some(pango::FontDescription::from_string("Sans 12")),
            },
            channels,
            (540, 480),
            dev,
            answers,
        );
        finished.send(outcome).unwrap();
    });
    let join = move || {
        let outcome = result.recv_timeout(Duration::from_secs(8)).unwrap();
        handle.join().unwrap();
        outcome
    };
    (input, pages, join)
}

/// A retry opens the partition, or the page outside once the person has signed out in another
/// window. Both take the person's languages.
#[test]
fn seeded_retry_only_opens_the_refused_partition_after_release() {
    crate::desktop::language::tests::abroad(
        "account::tests::seeded_retry_only_opens_the_refused_partition_after_release",
        retry_after_release,
    );
}

fn retry_after_release() {
    let fixture = translated();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let launch = |authorize, dev| window_of(&fixture, &store, authorize, dev, |_| {});
    let (owner, mut first, running) = launch(Arc::new(|step, _| north(step)), false);
    let sign_in = page(&mut first);
    owner.send(Action::Presented(sign_in.receipt.id)).unwrap();
    owner
        .send(Action::Press(target(&sign_in, "Sign in").unwrap()))
        .unwrap();
    let list = wait_for(&owner, &mut first, |f| target(f, "New note").is_some());
    owner.send(Action::Presented(list.receipt.id)).unwrap();
    let detail = open_first(&owner, &mut first, &list);
    owner.send(Action::Presented(detail.receipt.id)).unwrap();

    let no_login: Authorize = Arc::new(|_, _| panic!("repeated browser login"));
    let (_input, _pages, development) = launch(no_login.clone(), true);
    assert!(development().unwrap_err().contains("cannot open"));

    let (other, mut pages, retrying) = launch(no_login.clone(), false);
    let prompt = |pages: &mut Pages| {
        let frame = page(pages);
        assert!(frame.controls.is_empty());
        frame
            .refusal
            .expect("offer recovery before showing any editor")
            .id
    };
    let id = prompt(&mut pages);
    other.send(Action::Retry(id)).unwrap();
    let next = prompt(&mut pages);
    assert_ne!(id, next);
    owner.send(Action::End).unwrap();
    running().unwrap();

    other.send(Action::Size(510, 470)).unwrap();
    other.send(Action::Retry(id)).unwrap();
    other.send(Action::Retry(next)).unwrap();
    let restored = wait_for(&other, &mut pages, |f| target(f, "first").is_some());
    assert_eq!(restored.size, (510, 470));
    assert!(target(&restored, "Hallo, Exact").is_some());

    let (late, mut refused, leaving) = launch(no_login, false);
    let id = prompt(&mut refused);
    other.send(Action::Presented(restored.receipt.id)).unwrap();
    let sign_out = Action::Press(target(&restored, "Sign out").unwrap());
    other.send(sign_out).unwrap();
    wait_for(&other, &mut pages, |f| target(f, "Sign in").is_some());
    late.send(Action::Retry(id)).unwrap();
    let outside = wait_for(&late, &mut refused, |f| target(f, "Sign in").is_some());
    assert!(target(&outside, "Hallo, Exact").is_some());
    late.send(Action::End).unwrap();
    leaving().unwrap();
    other.send(Action::End).unwrap();
    retrying().unwrap();
}
