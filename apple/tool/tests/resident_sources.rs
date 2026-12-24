use exact_apple_tool::{build::resident::Resident, root};

#[test]
fn resident_accepts_hello_and_notes() {
    let mut failures = Vec::new();
    for app in ["hello", "notes"] {
        if let Err(error) = Resident::check("source-check", &root().join("apps").join(app)) {
            failures.push(format!("{app}: {error}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "builds the simulator development host and stamps three app bundles"]
fn prebuilt_apps_share_code_and_refresh_their_plan() {
    use exact_apple_tool::build;
    let out = root().join(format!("target/prebuilt-acceptance-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    build::prebuild_resident().unwrap();
    let mut code = None;
    let mut identifiers = std::collections::BTreeSet::new();
    for app in ["hello", "notes"] {
        let resident =
            Resident::launch("prebuilt", &out.join(app), &root().join("apps").join(app)).unwrap();
        let bytes = unsigned_code(&resident.executable, &out);
        if let Some(expected) = &code {
            assert!(
                &bytes == expected,
                "per-app development compilation changes the host executable"
            );
        }
        code = Some(bytes);
        assert!(identifiers.insert(resident.identifier.clone()));
        let (plan, _) =
            contract::compile_path_mapped(&root().join(format!("apps/{app}/app.contract")))
                .unwrap();
        assert_eq!(
            std::fs::read(resident.bundle.join("hello.plan")).unwrap(),
            plan.encode()
        );
    }
    let outside = out.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::copy(root().join("apps/hello/app.json"), outside.join("app.json")).unwrap();
    for source in [
        "component Outside\n  view\n    text \"First outside plan\"\n",
        include_str!("ratchet_inputs/images.contract"),
    ] {
        std::fs::write(outside.join("app.contract"), source).unwrap();
        let resident =
            Resident::launch("prebuilt", &out.join("external-product"), &outside).unwrap();
        let plist = std::fs::read_to_string(resident.bundle.join("Info.plist")).unwrap();
        assert!(!plist.contains("NSAppTransportSecurity"), "{plist}");
        assert!(
            unsigned_code(&resident.executable, &out) == *code.as_ref().unwrap(),
            "the external app changes host code"
        );
        let (plan, _) = contract::compile_path_mapped(&outside.join("app.contract")).unwrap();
        assert_eq!(
            std::fs::read(resident.bundle.join("hello.plan")).unwrap(),
            plan.encode()
        );
    }
    std::fs::remove_dir_all(out).unwrap();
}

fn unsigned_code(executable: &std::path::Path, out: &std::path::Path) -> Vec<u8> {
    let unsigned = out.join("unsigned-host");
    std::fs::copy(executable, &unsigned).unwrap();
    exact_apple_tool::run(
        "/usr/bin/codesign",
        &["--remove-signature".into(), unsigned.display().to_string()],
    )
    .unwrap();
    std::fs::read(unsigned).unwrap()
}

#[test]
fn resident_names_toolchain_providers_that_need_a_standalone_build() {
    use exact_module_schema::local::{browser, translation, MAPS};

    let packages = root().join("modules/packages");
    for (fixture, package) in [
        ("translation/tests/reader", translation::PACKAGE_ID),
        ("in-app-browser/tests/reader", browser::PACKAGE_ID),
        ("maps/tests/places", MAPS),
    ] {
        let error = Resident::preflight("reader", &packages.join(fixture)).unwrap_err();
        assert!(
            matches!(&error, exact_apple_tool::Failure::ResidentSwift { provider, .. } if provider == package),
            "{error}"
        );
    }
}

#[test]
fn resident_names_app_owned_swift_before_building() {
    let out = root().join(format!(
        "target/prebuilt-swift-refusal-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
        out.join("app.contract"),
        "component App\n  view\n    text \"native\"\n",
    )
    .unwrap();
    std::fs::write(out.join("App.swift"), "import UIKit\n").unwrap();
    let error = Resident::check("swift-check", &out)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("app-owned Swift `App.swift`")
            && error.contains("native development extension"),
        "{error}"
    );
    std::fs::remove_dir_all(out).unwrap();
}

#[test]
#[ignore = "stamps and launches the resident iOS host in interactive mode on an available simulator"]
fn resident_interactive_launches_and_presents() {
    use exact_apple_tool::{
        build, interactive,
        simulator::{self, Seen, Simulator},
    };
    use std::time::{Duration, Instant};

    build::prebuild_resident().unwrap();
    let out = root().join(format!(
        "target/prebuilt-interactive-{}",
        std::process::id()
    ));
    let publication =
        Resident::launch_live("dev-interactive", &out, &root().join("apps/hello")).unwrap();
    let mut device = Simulator::named(&format!("interactive-{}", std::process::id())).unwrap();
    let pin = simulator::pin();
    let sim = interactive::HumanSimulator {
        udid: device.id.clone(),
        name: "Interactive fixture".into(),
        runtime: pin.runtime.into(),
        state: "Booted".into(),
        device_type: pin.device_type.into(),
    };
    let events = device.events().unwrap();
    let pid = interactive::launch_interactive(&sim, &publication, "exact3:///")
        .unwrap()
        .expect("interactive launch returned a PID");
    let until = Instant::now() + Duration::from_secs(15);
    let presented = loop {
        match events.next(until, "resident interactive frame") {
            Ok(Seen::App(row, source)) if source as u32 == pid && row["event"] == "handled" => {
                break Ok(row);
            }
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    simulator::simctl(&["terminate", &sim.udid, &publication.identifier]).unwrap();
    device.delete().unwrap();
    drop(publication);
    std::fs::remove_dir_all(&out).unwrap();
    let presented = presented.unwrap();
    let session = &presented["sessions"][0];
    assert!(
        session["revision"].as_u64().unwrap_or_default() > 0,
        "{session}"
    );
    assert_eq!(session["refusal"], "", "{session}");
}

#[test]
#[ignore = "reads the development resident launch without standalone transport marks"]
fn resident_launch_omits_the_standalone_record() {
    use exact_apple_tool::{
        build,
        simulator::{Seen, Simulator},
    };
    use std::time::{Duration, Instant};

    build::prebuild_resident().unwrap();
    let out = root().join(format!(
        "target/prebuilt-launch-record-{}",
        std::process::id()
    ));
    let publication =
        Resident::launch("dev-interactive", &out, &root().join("apps/notes")).unwrap();
    let mut device = Simulator::named(&format!("interactive-{}", std::process::id())).unwrap();
    device.install(&publication).unwrap();
    let events = device.events().unwrap();
    let (tree, pid) = device
        .launch(
            &publication,
            "resident-launch.json",
            &["--interactive", "--url", "exact3:///"],
        )
        .unwrap();
    let session = &tree["sessions"][0];
    assert!(
        session["revision"].as_u64().unwrap_or_default() > 0,
        "{session}"
    );
    assert_eq!(session["refusal"], "", "{session}");
    let until = Instant::now() + Duration::from_millis(400);
    while let Ok(seen) = events.next(until, "unexpected launch record") {
        if let Seen::App(row, source) = seen {
            assert!(source != pid || row["event"] != "launch", "{row}");
        }
    }
    eprintln!(
        "resident interactive published revision {} with no launch record",
        session["revision"]
    );
    device.stop(pid).unwrap();
    device.delete().unwrap();
    drop(publication);
    std::fs::remove_dir_all(&out).unwrap();
}

#[path = "resident/interactive_http.rs"]
mod interactive_http;
#[path = "resident/stages.rs"]
mod stages;
