use super::*;
use crate::answer::{Mail, Mailbox};
use exact_module_schema::local;
use gtk4::prelude::*;
use gtk4::{
    gio,
    glib::{self, Variant},
};
use std::{collections::BTreeSet, fs, process::Command, sync::mpsc};

const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);
const BUS: &str = r#"<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#;

#[test]
fn seeded_linux_portal_replaces_and_withdraws_only_its_session() {
    // The test owns a desktop service name. Never request it on the developer's bus.
    if std::env::var_os("EXACT_PRIVATE_REMINDER_BUS").is_none() {
        // Without service folders, the bus cannot start a portal installed on this machine.
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("bus.conf");
        fs::write(&config, BUS).unwrap();
        let status = Command::new("dbus-run-session")
            .arg("--config-file")
            .arg(&config)
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("EXACT_PRIVATE_REMINDER_BUS", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let context = glib::MainContext::new();
    context.block_on(async {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let node = gio::DBusNodeInfo::for_xml(
            r#"<node><interface name="org.freedesktop.portal.Notification">
            <method name="AddNotification"><arg type="s"/><arg type="a{sv}"/></method>
            <method name="RemoveNotification"><arg type="s"/></method>
            </interface></node>"#,
        )
        .unwrap();
        let info = node
            .lookup_interface("org.freedesktop.portal.Notification")
            .unwrap();
        let (send, calls) = mpsc::channel();
        let delayed = std::cell::RefCell::new(None);
        let _registration = bus
            .register_object("/org/freedesktop/portal/desktop", &info)
            .method_call(move |_, _, _, _, method, args, reply| {
                if args.child_value(0).str().unwrap().ends_with(".denied") {
                    reply.return_dbus_error("org.freedesktop.portal.Error.NotAllowed", "Denied");
                    return;
                }
                let slow = args.child_value(0).str().unwrap().ends_with(".slow");
                send.send((method.to_owned(), args)).unwrap();
                if slow && method == "AddNotification" {
                    // Hold the answer until the client has timed out and withdrawn the post.
                    delayed.replace(Some(reply));
                } else {
                    reply.return_value(None);
                    if slow {
                        delayed.take().unwrap().return_value(None);
                    }
                }
            })
            .build()
            .unwrap();
        gio::spawn_blocking(move || exercise(bus, calls))
            .await
            .unwrap();
    });
}

fn queue(
    services: &mut Services,
    key: u64,
    id: &str,
    title: &str,
    body: Option<&str>,
) -> impl FnOnce() -> Result<(), String> {
    let mail = Arc::new(Mailbox::default());
    let (wake, ready) = mpsc::channel();
    mail.wake_with(Box::new(move || wake.send(()).unwrap()));
    let source = services.exports.keys().next().unwrap().clone();
    let args = Value::record(vec![
        body.map_or(Value::Option(None), |text| Value::some(Value::str(text))),
        Value::str(id),
        Value::Option(None),
        Value::str(title),
    ]);
    services.call(&source, &[args], Answer::to(key, mail.clone()));
    move || {
        ready.recv_timeout(LIMIT).unwrap();
        let [Mail::Called(k, result)]: [Mail; 1] = mail.take().try_into().ok().unwrap() else {
            panic!("expected a module reply")
        };
        assert_eq!(key, k);
        result.map(|_| ()).map_err(|e| e.message)
    }
}

fn exercise(bus: gio::DBusConnection, calls: mpsc::Receiver<(String, Variant)>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let entry = root.join("app.contract");
    let package = exact_pkg_notifications::PACKAGE_ID;
    let manifest = serde_json::json!({
        "app":{"id":"org.example.notes","name":"Notes"},
        "packages":[package], "grants":["notifications.deliver"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        &entry,
        format!(
            r#"use scheduleLocal as post from "{package}"
component App:
  action remind:
    post(id="one", title="Stale")
    post(id="one", title="First")
  action replace:
    post(id="one", title="Second", body="<plain> & café", requestPermission=true)
  view:
    column:
      button "Remind" press=remind testId="post"
      button "Replace" press=replace testId="replace"
"#
        ),
    )
    .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "linux").unwrap()
    else {
        panic!()
    };
    let binding = |source: &[u8]| {
        local::linux_providers(root, &plan, exact_pkg_notifications::schema, source).unwrap()
    };
    let (release, schema) = binding(include_bytes!("notifications.rs"));
    assert!(release.check(&binding(b"changed provider").0).is_err());
    let schema = schema.unwrap();
    let capabilities = release.linux_capabilities(&[&schema]).unwrap();
    let mut changed = release.clone();
    changed.grants.clear();
    assert!(changed.linux_capabilities(&[&schema]).is_err());
    let app = exact_linux_api::providers::describe(root, &plan, false, [0; 32]).unwrap();
    let data = exact_linux_api::encode(&app, &plan).unwrap();
    use sha2::{Digest, Sha256};
    let (_, plan) =
        exact_linux_api::providers::decode(&data, Sha256::digest(&data).into()).unwrap();
    let bytes = serde_json::to_vec(&schema).unwrap();
    let services = |package| {
        let grants = SessionGrants {
            capabilities: capabilities.clone(),
            ..Default::default()
        };
        Services::start(&plan, vec![package], grants, None).unwrap()
    };
    let failure = || {
        Package::with_reminders(&bytes, |package| {
            let mut session = services(package);
            let result = queue(&mut session, 1, "denied", "Denied", None);
            session.flush_reminders();
            result()
        })
        .unwrap_err()
    };
    assert!(failure().starts_with("Unavailable"));
    let name = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&("org.freedesktop.portal.Desktop", 4u32).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .unwrap();
    assert_eq!(name.get::<(u32,)>(), Some((1,)));
    assert!(failure().starts_with("PermissionDenied"));

    let next = |method: &str| {
        let (actual, args) = calls.recv_timeout(LIMIT).unwrap();
        assert_eq!(actual, method);
        args
    };
    let added = |title: &str, body: Option<&str>| {
        let args = next("AddNotification");
        let (id, fields) = args.get::<(String, BTreeMap<String, Variant>)>().unwrap();
        assert_eq!(fields["title"].str(), Some(title));
        assert_eq!(fields.get("body").map(|v| v.str().unwrap()), body);
        id
    };
    let post = |package| {
        let links = exact_linux_api::providers::links(&plan);
        let mut host = crate::Host::<Services, ()>::boot_product(
            plan.clone(),
            "/",
            services(package),
            (),
            (480, 360),
            links,
        )
        .unwrap();
        host.frame().unwrap();
        host.press(host.find("post").unwrap()).unwrap();
        let id = added("First", None);
        host.press(host.find("replace").unwrap()).unwrap();
        assert_eq!(added("Second", Some("<plain> & café")), id);
        (host, id)
    };
    let removed = || next("RemoveNotification").get::<(String,)>().unwrap().0;
    Package::with_reminders(&bytes, |_| Ok(())).unwrap();
    let mut first = String::new();
    Package::with_reminders(&bytes, |package| {
        let (_host, id) = post(package);
        first = id;
        let mut second = String::new();
        Package::with_reminders(&bytes, |package| {
            let (_host, id) = post(package);
            second = id;
            assert_ne!(first, second);
            Ok(())
        })?;
        assert_eq!(removed(), second);
        Ok(())
    })
    .unwrap();
    assert_eq!(removed(), first);

    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        for key in 0..129 {
            let result = queue(&mut session, key, &key.to_string(), "New", None);
            session.flush_reminders();
            if key < 128 {
                result()?;
            } else {
                assert!(result().unwrap_err().contains("Reuse"));
            }
        }
        let reused = queue(&mut session, 129, "0", "Replaced", None);
        session.flush_reminders();
        reused()
    })
    .unwrap();
    let mut ids = (0..128)
        .map(|_| added("New", None))
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 128);
    assert!(ids.contains(&added("Replaced", None)));
    for _ in 0..128 {
        assert!(ids.remove(&removed()));
    }

    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        let good = queue(&mut session, 1, "one", "Good", None);
        let bad = queue(&mut session, 2, "one", "Bad\0", None);
        let body = queue(&mut session, 3, "body", "Bad body", Some("x\0"));
        let blank = queue(&mut session, 4, " ", "Blank", None);
        let distinct = queue(&mut session, 5, " one ", "Other", None);
        session.flush_reminders();
        good()?;
        assert!(bad().is_err() && body().is_err() && blank().is_err());
        distinct()
    })
    .unwrap();
    let good = added("Good", None);
    let distinct = added("Other", None);
    assert_ne!(good, distinct);
    assert_eq!(
        BTreeSet::from([removed(), removed()]),
        BTreeSet::from([good, distinct])
    );

    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        let _slow = queue(&mut session, 1, "slow", "Slow", None);
        let _queued = queue(&mut session, 2, "later", "Later", None);
        session.flush_reminders();
        assert!(next("AddNotification")
            .child_value(0)
            .str()
            .unwrap()
            .ends_with(".slow"));
        Ok(())
    })
    .unwrap();
    assert!(removed().ends_with(".slow"));
    assert!(calls.try_recv().is_err());
}

#[test]
fn seeded_linux_reminder_cleanup_reports_a_stalled_owner() {
    let bytes = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let mut held = None;
    let err = Package::with_reminders(&bytes, |package| {
        held = Some(package);
        Ok(())
    })
    .unwrap_err();
    assert!(err.contains("Timed out withdrawing"));
}
