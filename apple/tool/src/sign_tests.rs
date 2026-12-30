use super::*;
use std::fs;

#[test]
fn seeded_signing_inventory_checks_frameworks_and_swift_libraries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let framework = root.join("Frameworks/Kit.framework");
    fs::create_dir_all(&framework).unwrap();
    let app = root.join("App");
    fs::write(&app, "binary").unwrap();
    let check = || {
        unsigned_bundle(
            root,
            "App",
            &nested_code(root).unwrap(),
            &Extensions::new(),
            |path, code| (fs::read(path).unwrap() == b"binary") == code,
        )
        .is_ok()
    };
    assert!(!check());
    fs::write(framework.join("Kit"), "binary").unwrap();
    fs::write(framework.join("Info.plist"), "metadata").unwrap();
    assert!(check());
    let library = root.join("Frameworks/libswiftCompatibilitySpan.dylib");
    fs::write(&library, "resource").unwrap();
    assert!(!check());
    fs::write(&library, "binary").unwrap();
    assert!(check());
    for name in [
        "_CodeSignature",
        "Embedded.mobileprovision",
        "Other.app",
        "Widget.appex",
        "Service.xpc",
        "Other.dylib",
        "Kit.framework",
    ] {
        let seed = framework.join(name);
        fs::create_dir(&seed).unwrap();
        assert!(!check(), "{name}");
        fs::remove_dir(seed).unwrap();
    }
    let disguised = root.join("image.png");
    fs::copy(&app, &disguised).unwrap();
    assert!(!check());
    #[cfg(unix)]
    {
        fs::remove_file(&disguised).unwrap();
        std::os::unix::fs::symlink(framework.join("Info.plist"), disguised).unwrap();
        assert!(!check());
    }
}

#[test]
fn seeded_device_template_has_no_framework_inventory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("Hello"), "binary").unwrap();
    let check = || unsigned_bundle(root, "Hello", &[], &Extensions::new(), |_, _| true);
    let dir = root.join("Frameworks");
    fs::create_dir(&dir).unwrap();
    check().unwrap();
    for file in [
        "note.txt",
        ".DS_Store",
        "Kit",
        "Art.bundle/icon.png",
        "Kit.framework/Kit",
    ] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
        let entry = dir.join(file.split('/').next().unwrap());
        let relative = entry.strip_prefix(root).unwrap().display().to_string();
        assert!(
            check().unwrap_err().to_string().contains(&relative),
            "{file}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("Art.bundle")).unwrap();
    assert!(check().unwrap_err().to_string().contains("Art.bundle"));
    fs::remove_dir_all(&dir).unwrap();
    fs::write(dir, "").unwrap();
    assert!(check().unwrap_err().to_string().contains("Frameworks"));
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_extension_signing_checks_every_profile_before_signing() {
    let result = Command::new("/usr/bin/python3")
        .arg("-IB")
        .arg(crate::root().join("cli/tests/build_ios/development.py"))
        .arg("extensions")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn seeded_signer_accepts_only_the_declared_extension_executable() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = Path::new("PlugIns/ExactWidgets.appex");
    let widget = root.join(path);
    let app = Entitlements::new(
        &Default::default(),
        "org.example.test",
        SdkTarget::Device,
        true,
        false,
        false,
    );
    let extensions = Extensions::from([(
        path.to_owned(),
        Extension {
            executable: "ExactWidgets".into(),
            entitlements: app.widget_extension(&Default::default()),
        },
    )]);
    let check = |extensions: &Extensions| {
        unsigned_bundle(root, "App", &[], extensions, |path, code| {
            (fs::read(path).unwrap() == b"binary") == code
        })
    };
    fs::write(root.join("App"), "binary").unwrap();
    fs::create_dir_all(&widget).unwrap();
    assert!(check(&extensions).is_err());
    fs::write(widget.join("ExactWidgets"), "binary").unwrap();
    check(&extensions).unwrap();
    assert!(check(&Extensions::new()).is_err());
    for name in [
        "../ExactShare.appex",
        "Other.appex",
        "_CodeSignature",
        "embedded.mobileprovision",
    ] {
        let extra = widget.join(name);
        fs::create_dir(&extra).unwrap();
        assert!(check(&extensions).is_err(), "{name}");
        fs::remove_dir(extra).unwrap();
    }
    fs::write(widget.join("image.png"), "binary").unwrap();
    assert!(check(&extensions).is_err());
}
