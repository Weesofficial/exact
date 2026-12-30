use super::*;
use serde_json::json;

#[test]
#[ignore = "builds Swift extensions for both iOS SDKs and a simulator app"]
fn keyboard_product_matches_the_sdk_and_keeps_its_resources() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let source = root.join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Editor\"\n")?;
    let manifest = root.join("app.json");
    let mut app = json!({
        "app":{"name":"Editor","id":"org.example.editor"},
        "host":{"ios":{"extensions":[{"simulator":"sim/Keyboard.appex","device":"ios/Keyboard.appex"}]}}
    });
    fs::write(&manifest, app.to_string())?;
    let swift = root.join("Keyboard.swift");
    fs::write(
        &swift,
        "import UIKit\n@objc(Keyboard) final class Keyboard: UIInputViewController {}",
    )?;
    for (folder, sdk, triple) in [
        ("sim", "iphonesimulator", "arm64-apple-ios17.0-simulator"),
        ("ios", "iphoneos", "arm64-apple-ios17.0"),
    ] {
        let path = root.join(folder).join("Keyboard.appex");
        fs::create_dir_all(&path)?;
        fs::write(path.join("dictionary.txt"), "kana")?;
        let info = json!({
            "CFBundleIdentifier":"org.example.editor.keyboard", "CFBundleExecutable":"Keyboard",
            "CFBundlePackageType":"XPC!", "CFBundleVersion":"1",
            "NSExtension":{"NSExtensionPointIdentifier":"com.apple.keyboard-service",
            "NSExtensionPrincipalClass":"Keyboard",
            "NSExtensionAttributes":{"RequestsOpenAccess":false,"PrimaryLanguage":"en-US"}}
        });
        let plist = path.join("Info.plist");
        fs::write(&plist, info.to_string())?;
        run(
            "plutil",
            &strings(&["-convert", "binary1", plist.to_str().unwrap()]),
        )?;
        run(
            "xcrun",
            &strings(&[
                "--sdk",
                sdk,
                "swiftc",
                "-target",
                triple,
                "-application-extension",
                "-parse-as-library",
                "-Xlinker",
                "-e",
                "-Xlinker",
                "_NSExtensionMain",
                swift.to_str().unwrap(),
                "-o",
                path.join("Keyboard").to_str().unwrap(),
            ]),
        )?;
    }
    let build = || build_path(Options::development(true), "keyboard", &source, true);
    let parsed = contract::Manifest::read(root)?;
    let error = resident::check_manifest(&parsed).unwrap_err().to_string();
    assert!(error.contains("host.ios.extensions"), "{error}");
    extensions::check(root, &parsed, "org.example.editor", false)?;
    let product = build()?;
    let embedded = product.bundle.join("PlugIns/Keyboard.appex");
    for file in ["Info.plist", "dictionary.txt"] {
        assert_eq!(
            fs::read(embedded.join(file))?,
            fs::read(root.join("sim/Keyboard.appex").join(file))?
        );
    }
    run(
        "codesign",
        &strings(&["--verify", "--deep", product.bundle.to_str().unwrap()]),
    )?;
    // Only a fresh link rewrites the map. Set a known time so no sleep is needed.
    let map = product.bundle.parent().unwrap().join("link.map");
    let marker = std::time::UNIX_EPOCH;
    fs::File::options()
        .write(true)
        .open(&map)?
        .set_modified(marker)?;
    build()?;
    assert_eq!(fs::metadata(&map)?.modified()?, marker);
    fs::write(root.join("sim/Keyboard.appex/dictionary.txt"), "edited")?;
    build()?;
    assert_eq!(
        fs::read_to_string(embedded.join("dictionary.txt"))?,
        "edited"
    );
    let plist = root.join("sim/Keyboard.appex/Info.plist");
    let edit = |args: &[&str]| {
        let mut args = strings(args);
        args.push(plist.display().to_string());
        run("plutil", &args)
    };
    for (key, id, expected) in [
        (
            "widgets",
            "org.example.editor.widgets",
            "unique CFBundleIdentifier",
        ),
        (
            "share_target",
            "org.example.editor.share",
            "unique CFBundleIdentifier",
        ),
        (
            "widgets",
            "org.example.editorial.keyboard",
            "beginning with org.example.editor.",
        ),
    ] {
        edit(&["-replace", "CFBundleIdentifier", "-string", id])?;
        let mut parsed = contract::Manifest::read(root)?;
        parsed.json[key] = json!([{}]);
        let error = extensions::check(root, &parsed, "org.example.editor", true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("Keyboard.appex") && error.contains(id) && error.contains(expected),
            "{error}"
        );
    }
    edit(&["-remove", "NSExtension.NSExtensionPointIdentifier"])?;
    let error = extensions::check(root, &parsed, "org.example.editor", true)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Keyboard.appex") && error.contains("NSExtensionPointIdentifier"),
        "{error}"
    );
    app["host"]["ios"]["extensions"][0]["simulator"] = json!("ios/Keyboard.appex");
    fs::write(manifest, app.to_string())?;
    let message = build().err().unwrap().to_string();
    assert!(
        message.contains("Keyboard.appex") && message.contains("LC_BUILD_VERSION"),
        "{message}"
    );
    Ok(())
}
