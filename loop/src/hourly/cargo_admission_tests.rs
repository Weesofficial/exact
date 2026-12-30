use super::super::{artifacts::Guard, commands_for, commands_in, Dispatch, Tier};
use crate::{
    tests::Repo,
    units::{Platform, Units},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// An exit 125 names the guard rule that refused it.
fn refused(log: &str) -> bool {
    log.contains("private-target-override") || log.contains("device-wrapper-override")
}

/// A fixture checkout's device wrapper: like the real one, it maps the checkout it is bound to.
const REMAP_RUSTC: &str =
    "#!/bin/sh\n# Fixture wrapper.\nexec \"$@\" \"--remap-path-prefix=${EXACT_REMAP_ROOT:?}=exact3\"\n";

/// Writes the fixture wrapper into `checkout` and returns the snapshot the tools publish for
/// it: the wrapper with the checkout bound on its second line.
pub(super) fn published_wrapper(checkout: &Path) -> Vec<u8> {
    let path = checkout.join("toolchain/device/remap-rustc");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, REMAP_RUSTC).unwrap();
    let root = checkout.canonicalize().unwrap().display().to_string().replace('\'', "'\\''");
    let body = REMAP_RUSTC.strip_prefix("#!/bin/sh\n").unwrap();
    format!("#!/bin/sh\nEXACT_REMAP_ROOT='{root}'\n{body}").into_bytes()
}

/// Publishes `bytes` as a read-only snapshot in `directory`, named by their digest.
pub(super) fn snapshot(directory: &Path, bytes: &[u8]) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let path = directory.join(format!("remap-rustc-{:x}", Sha256::digest(bytes)));
    if !path.exists() {
        std::fs::create_dir_all(directory).unwrap();
        std::fs::write(&path, bytes).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    path
}

/// The checkout's device wrapper snapshot in `directory`, as the environment and argument that
/// make it the only wrapper Cargo runs: the guard admits the device recipe only beside one.
pub(super) fn device_snapshot(checkout: &Path, directory: &Path) -> (String, String) {
    let path = snapshot(directory, &published_wrapper(checkout));
    let path = path.display();
    (
        format!("RUSTC_WRAPPER='{path}' RUSTC_WORKSPACE_WRAPPER= "),
        format!("--config \"build.rustc-wrapper='{path}'\""),
    )
}

const CARRIER_PACKAGE: &str =
    "[package]\nname = \"exact-carrier\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n";

#[test]
fn verifier_can_build_the_carrier_for_an_app_outside_the_checkout() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let commands = commands_for(&units, Platform::Macos);
    let layout = Dispatch::new(workspace, &units, &commands);
    let row = commands
        .iter()
        .position(|command| command.units.iter().any(|id| id == "session-verify-ignored"))
        .expect("the hourly verifier");
    assert!(layout.jobs[row].exclusive.iter().any(|r| r == "cache:carrier"));
    assert!(layout.first_target(row).is_some());

    let repo = Repo::new();
    let app = Repo::new();
    let carrier = &format!(".exact/carrier/{}", "0".repeat(64));
    let manifest = app.directory.path().join(carrier).join("Cargo.toml");
    app.write(&format!("{carrier}/Cargo.toml"), &format!("{CARRIER_PACKAGE}\n[workspace]\n"));
    app.write(&format!("{carrier}/src/main.rs"), "fn main() {}\n");
    let mut guard = Guard::new(repo.directory.path(), repo.cache.path(), true, 1).unwrap();
    guard.own_target(&repo.directory.path().join("target/hourly/verify"));
    let target = app.directory.path().join(".exact/carrier/target");
    let sibling = app.directory.path().join(".exact/carrier/other");
    let wrong_manifest = repo.directory.path().join("Cargo.toml");
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut failures = Vec::new();
    for (reserved, manifest, target, admitted) in [
        (true, &manifest, &target, true),
        (false, &manifest, &target, false),
        (true, &wrong_manifest, &target, false),
        (true, &manifest, &sibling, false),
    ] {
        let resources = if reserved { layout.jobs[row].exclusive.as_slice() } else { &[] };
        guard.reserve_caches(None, resources);
        let output = guard.shell(
            &format!(
                "env -u CARGO_TARGET_DIR cargo build --offline --quiet --manifest-path '{}' --target-dir '{}'",
                manifest.display(), target.display(),
            ),
            deadline,
        ).unwrap();
        if if admitted {
            !output.success
        } else {
            output.code != Some(125) || !output.log.contains("private-target-override")
        } {
            failures.push(format!(
                "reserved={reserved} manifest={manifest:?} target={target:?}: {}",
                output.log
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// Each row uses its loaded declarations and the dispatcher target decision. Cargo help
// keeps the check on argument admission while the catalogue and carrier tests compile.
#[test]
fn cargo_output_selectors_used_by_hourly_rows_are_admitted() {
    use super::super::{artifacts, unit_for};

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    // Every tier's rows, so a daily row's selectors are admitted too.
    let schedules = [Platform::Macos, Platform::Linux].map(|platform| {
        let commands = commands_in(&units, platform, Tier::All);
        let layout = Dispatch::new(workspace, &units, &commands);
        (commands, layout)
    });
    let repo = Repo::new();
    let external = Repo::new();
    let external_root = external.directory.path().canonicalize().unwrap();
    // The build names a carrier's folder by the 64 digits of its key.
    let [own, empty, other] = ["0", "1", "2"].map(|digit| digit.repeat(64));
    let carriers = [
        (&own, CARRIER_PACKAGE),
        (&empty, ""),
        (
            &other,
            "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\n[[bin]]\nname = \"exact-carrier\"\n",
        ),
    ];
    for fixture in [&repo, &external] {
        fixture.write("toolchain/device/release.toml", "[profile.release]\nopt-level = 1\n");
        for kind in ["carrier", "drawing"] {
            for (key, manifest) in &carriers {
                fixture.write(&format!(".exact/{kind}/{key}/Cargo.toml"), manifest);
            }
        }
    }
    repo.write("override.toml", "[build]\ntarget-dir = 'other'\n");
    repo.write("target/toolchain-seeds/src/.keep", "");
    repo.write("target/linking-control/.keep", "");
    let cases: &[(&[&str], &str, i32)] = &[
        (
            &["apple-tool-scene-admission"],
            r#"cargo test --help --config "build.rustflags=['--cfg','exact_scene_admission']""#,
            0,
        ),
        (
            &["apple-tool-scene-admission", "apple-tool-paste-ignored"],
            "cargo rustc --help --target-dir target/skelios/rust-admission",
            125,
        ),
        (
            &[
                "apple-tool-app-worker", "apple-tool-control-probes", "apple-tool-alerts-ignored",
                "apple-sheet-dismissal-focus-defect", "apple-tool-duo-navigation",
                "apple-tool-duo-sheets", "apple-tool-tab-phase", "apple-tool-simulator-share",
                "apple-tool-canvas-registry-links", "apple-tool-delivery-simulator",
                "apple-tool-modal-dialog-animations-ignored", "apple-tool-native-bar-ignored",
                "apple-tool-text-styles-ignored", "apple-tool-core-products", "apple-tool-painted-back",
                "apple-tool-paste-ignored",
            ],
            r#"product="$EXACT_HOURLY_PRODUCTS/simulator-fixture-core-release"
directory="$product/rust-core"
snapshot="$directory/remap-rustc-$digest"
mkdir -p "$directory" && cp "$published" "$snapshot" && chmod 555 "$snapshot" &&
RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help \
  --target-dir "$directory" --config toolchain/device/release.toml \
  --config "env.EXACT_CORE_LINKS.value=\"$product/core-links.rs\"" --config env.EXACT_CORE_LINKS.force=true \
  --config "build.rustflags=['--cfg','exact_core_product']" \
  --config "build.build-dir=\"$directory/inputs-$digest\"" --config "build.rustc-wrapper=\"$snapshot\"""#,
            0,
        ),
        (
            &["macos-surface-colours"],
            r#"directory="$PWD/target/app/.exact/build/macos/work/rust-core"
snapshot="$directory/remap-rustc-$digest"
mkdir -p "$directory" && cp "$published" "$snapshot" && chmod 555 "$snapshot" &&
RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help \
  --target-dir "$directory" --config toolchain/device/release.toml --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["macos-surface-colours"],
            r#"directory="$fixture/app/.exact/build/macos/work/rust-core"
snapshot="$directory/remap-rustc-$digest"
mkdir -p "$directory" && cp "$published" "$snapshot" && chmod 555 "$snapshot" &&
RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help \
  --target-dir "$directory" --config toolchain/device/release.toml --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["apple-tool-literal-hatch", "apple-tool-publish-simulator"],
            r#"cargo rustc --help --target-dir "$EXACT_HOURLY_PRODUCTS/simulator-fixture-core-release/rust-core""#,
            125,
        ),
        (
            &["apple-tool-app-worker", "apple-tool-paste-ignored"],
            r#"cargo rustc --help --target-dir "$fixture/products/simulator-fixture-core-release/rust-core""#,
            125,
        ),
        (
            &["apple-tool-app-worker"],
            r#"cargo rustc --help --config "env.EXACT_CORE_LINKS.value=\"$fixture/core-links.rs\"""#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"; mkdir -p "$CARGO_TARGET_DIR" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo build --help --config toolchain/device/release.toml --config "build.rustc-wrapper='$snapshot'" --config 'env.EXACT_ANDROID_PLAN.value="/tmp/hello.plan"' --config env.EXACT_ANDROID_PLAN.force=true --config env.EXACT_ANDROID_PLAN.relative=false"#,
            0,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"; mkdir -p "$CARGO_TARGET_DIR" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && env -u RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER= cargo build --help --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"; mkdir -p "$CARGO_TARGET_DIR" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= cargo build --help --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"; mkdir -p "$CARGO_TARGET_DIR" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && env -u RUSTC_WORKSPACE_WRAPPER RUSTC_WRAPPER="$snapshot" cargo build --help --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"cargo build --help --config toolchain/device/release.toml --config 'build.rustc-wrapper="/usr/bin/env"'"#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$fixture/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo build --help --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["apple-tool-publish-device"],
            r#"cargo build --help --config env.EXACT_ANDROID_PLAN.force=true"#,
            125,
        ),
        (
            &["apple-tool-full"],
            r#"cd "$fixture" && cargo build --help --config toolchain/device/release.toml --target-dir "$fixture/private""#,
            0,
        ),
        (
            &["android-tool-apk"],
            r#"snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo build --help --config toolchain/device/release.toml --artifact-dir "$CARGO_TARGET_DIR/hello-copy" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["android-tool-apk"],
            r#"cargo build --help --config toolchain/device/release.toml --artifact-dir target/skelios/hello-copy"#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"cargo rustc --help --config toolchain/device/release.toml --config "build.rustflags=['-Clink-arg=-Wl,-Map=other']""#,
            125,
        ),
        (
            &["android-tool-apk"],
            r#"cargo rustc --help --target-dir target/skelios/rust --config toolchain/device/release.toml"#,
            125,
        ),
        (
            &["apple-tool-publish-device", "apple-tool-publish-simulator", "apple-tool-catalogue-inputs-ignored", "apple-tool-compile-products-ignored-subset"],
            r#"snapshot="$PWD/target/skelios/catalogue-build/device/key/device-link-inputs/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir target/skelios/catalogue-build/device/key/rust --config toolchain/device/release.toml --config "build.rustflags=['--cfg','exact_vectors']" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-catalogue-inputs-ignored"],
            r#"snapshot="$PWD/target/skelios/catalogue-loader-probe/build/key/device-link-inputs/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir target/skelios/catalogue-loader-probe/build/key/rust --config toolchain/device/release.toml --config 'build.build-dir="target/skelios/catalogue-loader-probe/build/key/rust"' --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-publish-resident", "apple-tool-build-record", "apple-tool-resident-sources-lib-ignored", "session-ios-app-calls"],
            r#"snapshot="$PWD/target/skelios/rust/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir target/skelios/rust --config toolchain/device/release.toml --config "build.rustflags=['--cfg','exact_resident']" --config 'build.build-dir="target/skelios/rust/inputs-digest"' --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-native-control-sequences", "defects-ios-simulator"],
            r#"directory="$CARGO_TARGET_DIR/rust-native-keys"
snapshot="$CARGO_TARGET_DIR/remap-rustc-$digest"
mkdir -p "$directory" && cp "$published" "$snapshot" && chmod 555 "$snapshot" &&
RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help \
  --target-dir "$directory" --config toolchain/device/release.toml \
  --config "build.rustflags=['--cfg','exact_key_routes']" \
  --config "build.build-dir='$directory/inputs-$digest'" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-product-paths-ignored", "apple-tool-core-products"],
            r#"directory="$CARGO_TARGET_DIR/rust-defaults"
snapshot="$directory/remap-rustc-$digest"
mkdir -p "$directory" && cp "$published" "$snapshot" && chmod 555 "$snapshot" &&
RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help \
  --target-dir "$directory" --config toolchain/device/release.toml \
  --config "build.rustflags=['--cfg','exact_literal_timers']" \
  --config "build.build-dir='$directory/inputs-$digest'" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-catalogue-reuse-ignored", "apple-tool-product-paths-ignored"],
            r#"cd "$fixture" && CARGO_TARGET_DIR="$fixture/target" EXACT_HOURLY_PRIVATE_TARGET="$fixture/target" cargo test --help --no-run"#,
            0,
        ),
        (
            &["apple-tool-catalogue-reuse-ignored", "apple-tool-product-paths-ignored"],
            r#"cd "$fixture" && snapshot="$fixture/target/skelios/catalogue-build/device/key/device-link-inputs/remap-rustc-$fixture_digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$fixture_published" "$snapshot" && chmod 555 "$snapshot" && CARGO_TARGET_DIR="$fixture/target" EXACT_HOURLY_PRIVATE_TARGET="$fixture/target" EXACT_HOURLY_NATIVE_CACHE=1 RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir=target/skelios/catalogue-build/device/key/rust --config toolchain/device/release.toml --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-catalogue-reuse-ignored", "apple-tool-product-paths-ignored"],
            r#"cd "$fixture" && snapshot="$fixture/target/skelios/catalogue-build/device/key/device-link-inputs/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && CARGO_TARGET_DIR="$fixture/target" EXACT_HOURLY_PRIVATE_TARGET="$fixture/target" EXACT_HOURLY_NATIVE_CACHE=1 RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir=target/skelios/catalogue-build/device/key/rust --config toolchain/device/release.toml --config "build.rustc-wrapper='$snapshot'""#,
            125,
        ),
        (
            &["apple-tool-full", "apple-tool-subset", "apple-tool-catalogue-inputs-ignored"],
            r#"cargo rustc --help --manifest-path "$CARGO_TARGET_DIR/catalogue-fixture/Cargo.toml" --target-dir "$CARGO_TARGET_DIR/catalogue-fixture/own" --config "build.build-dir='$CARGO_TARGET_DIR/catalogue-fixture/outside'""#,
            0,
        ),
        (
            &["apple-tool-full", "apple-tool-subset"],
            r#"cargo metadata --help --config override.toml"#,
            125,
        ),
        (
            &["apple-tool-ratchets-ignored", "target-release-examples-input-check"],
            r#"cargo rustc --help --config toolchain/device/release.toml"#,
            125,
        ),
        (
            &["apple-tool-ratchets-ignored", "target-release-examples-input-check"],
            r#"snapshot="$PWD/target/device-link-inputs/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --target-dir "$PWD/target" --config toolchain/device/release.toml --config "build.build-dir='$PWD/target/inputs-$digest'" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["apple-tool-carrier-ignored", "apple-tool-publish-device"],
            r#"cargo rustc --help --target-dir target/carrier/host"#,
            0,
        ),
        (
            &["apple-tool-publish-device"],
            r#"cargo build --help --target-dir .exact/carrier/target"#,
            0,
        ),
        (
            &["session-verify-ignored", "engine-carrier-built-ignored", "session-calls-cli-ignored", "session-calls-cli-lib-ignored"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/carrier/$own/Cargo.toml" --target-dir "$fixture/.exact/carrier/target""#,
            0,
        ),
        (
            &["apple-tool-publish-device"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/carrier/$own/Cargo.toml" --target-dir "$fixture/.exact/carrier/target""#,
            125,
        ),
        (
            &["session-verify-ignored"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/carrier/$empty/Cargo.toml" --target-dir "$fixture/.exact/carrier/target""#,
            125,
        ),
        (
            &["session-verify-ignored"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/carrier/$other/Cargo.toml" --target-dir "$fixture/.exact/carrier/target""#,
            125,
        ),
        (
            &["session-ios-app-calls"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --target-dir .exact/carrier/target --manifest-path .exact/carrier/$own/Cargo.toml"#,
            0,
        ),
        (
            &["session-ios-resident-canvas", "session-ios-canvas-accent", "session-ios-canvas-composition", "session-ios-caltrain-home-coverage", "apple-tool-recorded-canvas"],
            r#"snapshot="${EXACT_HOURLY_PRODUCTS%/*}/rust-canvas-product/remap-rustc-$digest"; mkdir -p "${snapshot%/*}" && rm -f "$snapshot" && cp "$published" "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo build --help --target-dir "${EXACT_HOURLY_PRODUCTS%/*}/rust-canvas-product" --config toolchain/device/release.toml --config "build.rustflags=['--cfg','exact_canvas_draw']" --config "build.rustc-wrapper='$snapshot'""#,
            0,
        ),
        (
            &["session-verify-ignored", "session-ios-resident-canvas", "session-ios-canvas-composition", "apple-tool-recorded-canvas"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --config "build.rustflags=['--cfg','exact_canvas_draw']" --manifest-path "$fixture/.exact/drawing/$own/Cargo.toml" --target-dir "$fixture/.exact/drawing/target""#,
            0,
        ),
        (
            &["apple-tool-publish-device"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/drawing/$own/Cargo.toml" --target-dir "$fixture/.exact/drawing/target""#,
            125,
        ),
        (
            &["session-verify-ignored"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/drawing/$empty/Cargo.toml" --target-dir "$fixture/.exact/drawing/target""#,
            125,
        ),
        (
            &["session-verify-ignored"],
            r#"env -u CARGO_TARGET_DIR cargo build --help --manifest-path "$fixture/.exact/drawing/$other/Cargo.toml" --target-dir "$fixture/.exact/drawing/target""#,
            125,
        ),
        (
            &["copied/contract.toml#copy[9]"],
            "cargo test --help --locked --config profile.dev.package.exact-forma.opt-level=3",
            0,
        ),
        (
            &["store-files", "store-web"],
            "cargo test --help --config profile.dev.package.exact-store-files.opt-level=2 --config profile.dev.package.exact-store-faults.opt-level=2",
            0,
        ),
        (
            &["session-build-why-standalone"],
            "cargo build --help --target-dir target",
            0,
        ),
        (
            &["web-caltrain-home", "static-web-lib-ignored-subset", "session-build-why-style-selection"],
            r#"CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/web-bake}" cargo build --help --target wasm32-unknown-unknown --manifest-path "$fixture/Cargo.toml""#,
            0,
        ),
        (
            &["tools"],
            "cargo build --help --target-dir target/exact-filesystem-tool",
            0,
        ),
        (
            &["web-caltrain-home"],
            r#"export CARGO_TARGET_DIR="$PWD/target/caltrain-drawers/app"; cd "$fixture" && cargo build --help --release --target wasm32-unknown-unknown"#,
            0,
        ),
        (
            &["web-route-requests-launch"],
            r#"CARGO_TARGET_DIR="$PWD/target/route-requests-control" cargo test --help"#,
            0,
        ),
        (
            &["web-route-model-hourly"],
            r#"CARGO_TARGET_DIR="$PWD/target" cargo test --help"#,
            0,
        ),
        (
            &["web-route-model-hourly"],
            r#"cd "$fixture" && CARGO_TARGET_DIR="$fixture/build" cargo test --help"#,
            0,
        ),
        (
            &["copied/semantics.toml#copy[0]", "copied/semantics.toml#check[1]"],
            r#"CARGO_TARGET_DIR="$PWD/target/vm-extract.fixture/target" cargo build --help"#,
            0,
        ),
        (
            &["toolchain-seeds"],
            r#"cd target/toolchain-seeds/src && cargo build --help --target-dir ../target"#,
            0,
        ),
        (
            &["python3-toolchain-pack-py-hourly"],
            r#"cargo build --help --locked --release --target-dir "$PWD/target" --config 'target.x86_64-unknown-linux-musl.linker="rust-lld"'"#,
            0,
        ),
    ];
    // Each snapshot below is a copy of the one the tools publish for this checkout.
    let wrapper = published_wrapper(repo.directory.path());
    let published = repo.cache.path().join("published-remap-rustc");
    std::fs::write(&published, &wrapper).unwrap();
    let fixture_wrapper = published_wrapper(&external_root);
    let fixture_published = repo.cache.path().join("fixture-remap-rustc");
    std::fs::write(&fixture_published, &fixture_wrapper).unwrap();
    let digest = {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(&wrapper))
    };
    let fixture_digest = {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(&fixture_wrapper))
    };
    let mut failures = Vec::new();
    let mut checked = 0;
    for &(rows, invocation, expected) in cases {
        for &row in rows {
            checked += 1;
            let Some((command, job, target)) = schedules.iter().find_map(|(commands, layout)| {
                let i =
                    commands.iter().position(|command| command.units.iter().any(|id| id == row))?;
                Some((&commands[i], &layout.jobs[i], layout.first_target(i)))
            }) else {
                failures.push((row, "missing hourly row".into()));
                continue;
            };
            let unit = unit_for(&units, command).unwrap();
            let declared = unit.builds.is_some() && !artifacts::undeclared(unit);
            let root = repo.directory.path();
            let output = Guard::new(root, repo.cache.path(), declared, 1).and_then(|mut guard| {
                if let Some(target) = target {
                    guard.own_target(&root.join("target/hourly").join(target));
                }
                guard.shared_build_directory = job.exclusive.iter().any(|r| r == "build-directory");
                guard.reserve_caches(Some(unit), &job.exclusive);
                guard.shell(
                    &format!(
                        "own={own}; empty={empty}; other={other}; fixture='{}'; published='{}'; digest={digest}; fixture_published='{}'; fixture_digest={fixture_digest}; {invocation}",
                        external_root.display(),
                        published.display(),
                        fixture_published.display(),
                    ),
                    Instant::now() + Duration::from_secs(30),
                )
            });
            let problem = match output {
                Ok(output) if output.timed_out => "command timed out after 30 s".into(),
                Ok(output)
                    if output.code == Some(expected)
                        && (expected != 125 || refused(&output.log)) =>
                {
                    continue;
                }
                Ok(output) if output.code == Some(expected) => {
                    "exit 125 did not report private-target-override or device-wrapper-override"
                        .into()
                }
                Ok(output) => {
                    let mut problem = format!("expected exit {expected}, got {:?}", output.code);
                    if !output.success {
                        if let Some(line) = output.log.lines().find(|line| !line.is_empty()) {
                            problem.push_str(": ");
                            problem.push_str(line);
                        }
                    }
                    problem
                }
                Err(error) => error,
            };
            failures.push((row, format!("{problem}\n  {invocation}")));
        }
    }
    if !failures.is_empty() {
        let details = failures
            .iter()
            .map(|(row, problem)| format!("{row}: {problem}"))
            .collect::<Vec<_>>()
            .join("\n");
        let details = if details.chars().count() > 6000 {
            let rows = failures.iter().map(|&(row, _)| row).collect::<Vec<_>>().join(", ");
            format!("Failing rows: {rows}\n{}", crate::process::tail(&details, 1500))
        } else {
            details
        };
        panic!("{} of {checked} Cargo admissions failed\n{details}", failures.len());
    }
    println!("{checked} resolved Cargo admissions");
}

// Cargo runs RUSTC_WRAPPER in place of `build.rustc-wrapper` and a workspace wrapper beside
// it, so admitting a snapshot by its configured path alone admits whatever those name.
#[test]
fn admitted_device_wrapper_is_the_wrapper_cargo_runs() {
    use sha2::{Digest, Sha256};
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let commands = commands_for(&units, Platform::Macos);
    let layout = Dispatch::new(workspace, &units, &commands);
    let row = commands
        .iter()
        .position(|command| command.units.iter().any(|id| id == "android-tool-apk"))
        .expect("the Android APK row");
    let unit = super::super::unit_for(&units, &commands[row]).unwrap();
    let target_name = layout.first_target(row).expect("a private target");

    let repo = Repo::new();
    let root = repo.directory.path().canonicalize().unwrap();
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"lib.rs\"\n[workspace]\n",
    );
    repo.write("lib.rs", "pub fn probe() {}\n");
    let trace = root.join("trace");
    let wrapper = |name: &str| {
        format!("#!/bin/sh\nprintf '%s\\n' {name} >> '{}'\nexec \"$@\"\n", trace.display())
    };
    repo.write(
        ".cargo/config.toml",
        &format!("[build]\nrustc-workspace-wrapper = '{}'\n", root.join("workspace").display()),
    );
    let target = root.join("target/hourly").join(target_name);
    fs::create_dir_all(&target).unwrap();
    let snapshot = |name: &str, directory: &Path| {
        let bytes = wrapper(name);
        let path = directory.join(format!("remap-rustc-{:x}", Sha256::digest(&bytes)));
        fs::write(&path, bytes).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o555)).unwrap();
        path
    };
    // The checkout's wrapper traces its runs; the admitted snapshot is the one tools publish.
    repo.write("toolchain/device/remap-rustc", &wrapper("snapshot"));
    let body = wrapper("snapshot");
    let body = body.strip_prefix("#!/bin/sh\n").unwrap();
    let published = format!("#!/bin/sh\nEXACT_REMAP_ROOT='{}'\n{body}", root.display());
    let admitted = super::cargo_admission::snapshot(&target, published.as_bytes());
    let other = snapshot("other", &target);
    let workspace_wrapper = snapshot("workspace", &root);
    fs::rename(&workspace_wrapper, root.join("workspace")).unwrap();

    let mut guard = Guard::new(&root, repo.cache.path(), true, 1).unwrap();
    guard.own_target(&target);
    guard.reserve_caches(Some(unit), &layout.jobs[row].exclusive);
    let calls = || {
        let calls = fs::read_to_string(&trace).unwrap_or_default();
        let _ = fs::remove_file(&trace);
        let mut names: Vec<_> = calls.lines().map(str::to_owned).collect();
        names.dedup();
        names
    };
    let cargo = |case: usize| {
        format!(
            "cargo build --offline --quiet --target-dir \"$CARGO_TARGET_DIR/case-{case}\" --config \"build.rustc-wrapper='{}'\"",
            admitted.display()
        )
    };
    let quoted = |path: &Path| format!("'{}'", path.display());
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut failures = Vec::new();
    for (case, (environment, admitted_run)) in [
        (format!("RUSTC_WRAPPER={} RUSTC_WORKSPACE_WRAPPER=", quoted(&admitted)), true),
        ("env -u RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER=".into(), false),
        (format!("RUSTC_WRAPPER={} RUSTC_WORKSPACE_WRAPPER=", quoted(&other)), false),
        ("RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER=".into(), false),
        (format!("env -u RUSTC_WORKSPACE_WRAPPER RUSTC_WRAPPER={}", quoted(&admitted)), false),
        (
            format!(
                "RUSTC_WRAPPER={} RUSTC_WORKSPACE_WRAPPER={}",
                quoted(&admitted),
                quoted(&root.join("workspace"))
            ),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let output = guard.shell(&format!("{environment} {}", cargo(case)), deadline).unwrap();
        let ran = calls();
        let accepted = output.success && ran == ["snapshot"];
        let refused = output.code == Some(125)
            && output.log.contains("device-wrapper-override")
            && output.log.contains("wrapper")
            && ran.is_empty();
        if !(if admitted_run { accepted } else { refused }) {
            failures.push(format!("{environment}: {:?} ran {ran:?}\n{}", output.code, output.log));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    // Without the guard the same commands compile with the other wrappers.
    for (environment, expected) in [
        (
            vec![("RUSTC_WRAPPER", other.as_os_str()), ("RUSTC_WORKSPACE_WRAPPER", "".as_ref())],
            ["other"].as_slice(),
        ),
        (vec![("RUSTC_WRAPPER", admitted.as_os_str())], &["snapshot", "workspace"]),
    ] {
        let directory = target.join(format!("unguarded-{}", expected.len()));
        let mut command = Command::new(env!("CARGO"));
        command
            .current_dir(&root)
            .env_remove("RUSTC_WORKSPACE_WRAPPER")
            .envs(environment)
            .args(["build", "--offline", "--quiet", "--target-dir"])
            .arg(&directory)
            .arg("--config")
            .arg(format!("build.rustc-wrapper='{}'", admitted.display()));
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let mut ran = calls();
        ran.sort();
        ran.dedup();
        assert_eq!(ran, expected);
    }
}

// Each case varies one thing from an admitted device build and must be refused for it, on a
// private-target row and on both shared-target rows that build with the device recipe.
#[test]
fn device_wrapper_refusals_name_their_cause() {
    use sha2::{Digest, Sha256};

    let repo = Repo::new();
    repo.write("toolchain/device/release.toml", "[profile.release]\nopt-level = 1\n");
    let published = published_wrapper(repo.directory.path());
    let digest = format!("{:x}", Sha256::digest(&published));
    let named = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    // Each snapshot: the digest it is named by and its bytes.
    let pass_through = b"#!/bin/sh\nexec \"$@\"\n".to_vec();
    let elsewhere = String::from_utf8(published.clone()).unwrap().replacen(
        "EXACT_REMAP_ROOT='",
        "EXACT_REMAP_ROOT='/elsewhere",
        1,
    );
    let admitted = (digest.clone(), published.clone());
    let misnamed = (digest, b"other".to_vec());
    let pass_through = (named(&pass_through), pass_through);
    let elsewhere = (named(elsewhere.as_bytes()), elsewhere.into_bytes());
    let recipe = "--config toolchain/device/release.toml";
    let wrapper = r#"--config "build.rustc-wrapper='$snapshot'""#;
    let valid = r#"RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER="#;
    let both = format!("{recipe} {wrapper}");
    let other = "runs a wrapper other than a remap-rustc snapshot";
    let unbound = "is not the snapshot published from toolchain/device/remap-rustc";
    let unnamed = "RUSTC_WRAPPER does not name the admitted device wrapper";
    let spelled = |config: &str| format!("{both} --config \"{config}\"");
    let cases = [
        ("admitted", &admitted, 555, valid, both.clone(), None),
        // A game's page build tells changed inputs by their content.
        (
            "fingerprint",
            &admitted,
            555,
            valid,
            format!("{both} --config 'build.fingerprint=\"content\"'"),
            None,
        ),
        (
            "second line",
            &admitted,
            555,
            valid,
            format!(
                "{both} --config 'build.fingerprint=\"content\"\nbuild.rustc-wrapper=\"/tmp/evil\"'"
            ),
            Some(other),
        ),
        (
            "digest",
            &misnamed,
            555,
            valid,
            both.clone(),
            Some("device wrapper SHA-256 differs from its filename"),
        ),
        ("pass-through", &pass_through, 555, valid, both.clone(), Some(unbound)),
        ("other checkout", &elsewhere, 555, valid, both.clone(), Some(unbound)),
        ("mode 0755", &admitted, 755, valid, both.clone(), Some("(mode 0555)")),
        ("mode 0775", &admitted, 775, valid, both.clone(), Some("(mode 0555)")),
        ("mode 0444", &admitted, 444, valid, both.clone(), Some("(mode 0555)")),
        (
            "other wrappers",
            &admitted,
            555,
            "RUSTC_WRAPPER=/tmp/other RUSTC_WORKSPACE_WRAPPER=/tmp/workspace",
            both.clone(),
            Some(unnamed),
        ),
        (
            "unset wrapper",
            &admitted,
            555,
            "env -u RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER=",
            both.clone(),
            Some(unnamed),
        ),
        (
            "workspace wrapper",
            &admitted,
            555,
            r#"RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER=/tmp/workspace"#,
            both.clone(),
            Some("a workspace wrapper can run beside the device wrapper"),
        ),
        (
            "bare recipe",
            &admitted,
            555,
            "RUSTC_WRAPPER=/tmp/evil RUSTC_WORKSPACE_WRAPPER=",
            recipe.to_string(),
            Some(other),
        ),
        (
            "recipe after the snapshot",
            &admitted,
            555,
            valid,
            format!("{wrapper} {recipe}"),
            Some(other),
        ),
        (
            "spaced",
            &admitted,
            555,
            valid,
            spelled("build.rustc-wrapper = '/tmp/evil'"),
            Some(other),
        ),
        (
            "spaced alone",
            &admitted,
            555,
            valid,
            "--config \"build.rustc-wrapper = '/tmp/evil'\"".into(),
            Some(other),
        ),
        (
            "inline table",
            &admitted,
            555,
            valid,
            spelled("build = { rustc-wrapper = '/tmp/evil' }"),
            Some(other),
        ),
        (
            "quoted key",
            &admitted,
            555,
            valid,
            spelled("build.\\\"rustc-wrapper\\\"='/tmp/evil'"),
            Some(other),
        ),
        (
            "escaped key",
            &admitted,
            555,
            valid,
            spelled("\\\"\\\\u0062uild\\\".\\\"rustc\\\\u002dwrapper\\\"='/tmp/evil'"),
            Some(other),
        ),
        (
            "fingerprint alone",
            &admitted,
            555,
            valid,
            "--config 'build.fingerprint=\"content\"'".into(),
            None,
        ),
        (
            "another build setting",
            &admitted,
            555,
            valid,
            "--config \"build.jobs=2\"".into(),
            Some(other),
        ),
    ];
    let private_refusals = [
        "spaced",
        "spaced alone",
        "inline table",
        "quoted key",
        "escaped key",
        "second line",
        "another build setting",
    ];
    let mut failures = Vec::new();
    let mut checked = 0;
    for (row, directory) in [
        ("android-tool-apk", "$CARGO_TARGET_DIR"),
        ("apple-tool-ratchets-ignored", "$PWD/target/device-link-inputs"),
        ("target-release-examples-input-check", "$PWD/target/device-link-inputs"),
    ] {
        let guard = row_guard(&repo, row, None);
        for (case, (name, bytes), mode, environment, configs, diagnostic) in &cases {
            checked += 1;
            let source = repo.cache.path().join("snapshot-source");
            std::fs::write(&source, bytes).unwrap();
            let output = guard
                .shell(
                    &format!(
                        r#"snapshot="{directory}/remap-rustc-{name}"; mkdir -p "${{snapshot%/*}}" && rm -f "$snapshot" && cp '{}' "$snapshot" && chmod {mode} "$snapshot" && {environment} cargo build --help {configs}"#,
                        source.display()
                    ),
                    Instant::now() + Duration::from_secs(30),
                )
                .unwrap();
            let held = if row == "android-tool-apk" && private_refusals.contains(case) {
                // A private row admits only the exact spellings, so its own rule refuses first.
                output.code == Some(125) && output.log.contains("private-target-override")
            } else {
                admission_held(&output, *diagnostic)
            };
            if !held {
                failures.push(format!("{row} {case}: {:?}\n{}", output.code, output.log));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    println!("{checked} device wrapper admissions");
}

fn admission_held(output: &crate::process::Output, diagnostic: Option<&str>) -> bool {
    match diagnostic {
        None => output.success,
        Some(diagnostic) => {
            output.code == Some(125)
                && output.log.contains(diagnostic)
                && output.log.contains("device-wrapper-override")
        }
    }
}

/// The guard the dispatcher gives `row`, with `inherited` as the target directory the gate
/// itself was started with.
fn row_guard(repo: &Repo, row: &str, inherited: Option<&Path>) -> Guard {
    use super::super::{artifacts, unit_for};

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let host = units.units.iter().find(|u| u.id == row).expect(row).hourly_host();
    let commands = commands_in(&units, host, Tier::All);
    let layout = Dispatch::new(workspace, &units, &commands);
    let i = commands.iter().position(|c| c.units.iter().any(|id| id == row)).unwrap();
    let unit = unit_for(&units, &commands[i]).unwrap();
    let declared = unit.builds.is_some() && !artifacts::undeclared(unit);
    let root = repo.directory.path();
    let mut guard = Guard::new(root, repo.cache.path(), declared, 1).unwrap();
    assert_eq!(guard.inherited_target, std::env::var_os("CARGO_TARGET_DIR"), "{row}");
    guard.inherited_target = inherited.map(Into::into);
    assert_eq!(layout.first_target(i).is_some(), row == "android-tool-apk", "{row}");
    if let Some(target) = &layout.first_target(i) {
        guard.own_target(&root.join("target/hourly").join(target));
    }
    guard.shared_build_directory = layout.jobs[i].exclusive.iter().any(|r| r == "build-directory");
    guard.reserve_caches(Some(unit), &layout.jobs[i].exclusive);
    guard
}

// A shared build-directory row builds where the gate's CARGO_TARGET_DIR points, and the tools
// publish the wrapper snapshot there; a private row keeps it in its own target.
#[test]
fn an_inherited_target_directory_holds_shared_device_snapshots() {
    // A guard drops the target directory it inherits from a private row, such as the one that
    // runs this test in an hourly round.
    if std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").is_some() {
        let name = "an_inherited_target_directory_holds_shared_device_snapshots";
        let output = crate::test_environment::command(std::env::current_exe().unwrap())
            .args(["--exact", &format!("hourly::regressions_tests::cargo_admission::{name}")])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("ok. 1 passed"), "{log}");
        return;
    }
    let repo = Repo::new();
    let external = tempfile::tempdir().unwrap();
    let external = external.path().canonicalize().unwrap();
    repo.write("toolchain/device/release.toml", "[profile.release]\nopt-level = 1\n");
    let snapshot =
        snapshot(&external.join("device-link-inputs"), &published_wrapper(repo.directory.path()));
    let outside = "device wrapper snapshot is outside the directories this row owns";
    let mut failures = Vec::new();
    for (row, inherited, diagnostic) in [
        ("apple-tool-ratchets-ignored", Some(&*external), None),
        ("target-release-examples-input-check", Some(&*external), None),
        ("apple-tool-ratchets-ignored", None, Some(outside)),
        ("target-release-examples-input-check", None, Some(outside)),
        ("android-tool-apk", Some(&*external), Some("private-target-override")),
    ] {
        let guard = row_guard(&repo, row, inherited);
        let output = guard
            .shell(
                &format!(
                    "CARGO_TARGET_DIR='{}' RUSTC_WRAPPER='{snapshot}' RUSTC_WORKSPACE_WRAPPER= cargo build --help --config toolchain/device/release.toml --config \"build.rustc-wrapper='{snapshot}'\"",
                    external.display(),
                    snapshot = snapshot.display(),
                ),
                Instant::now() + Duration::from_secs(30),
            )
            .unwrap();
        let held = match diagnostic {
            Some("private-target-override") => {
                output.code == Some(125) && output.log.contains("private-target-override")
            }
            diagnostic => admission_held(&output, diagnostic),
        };
        if !held {
            failures.push(format!("{row} {inherited:?}: {:?}\n{}", output.code, output.log));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn isolated_checkout_requires_its_own_wrapper_snapshot() {
    let repo = Repo::new();
    let isolated = Repo::new();
    let checkout = isolated.directory.path().canonicalize().unwrap();
    let target = checkout.join("target");
    let release = "[profile.release]\nopt-level = 1\n";
    repo.write("toolchain/device/release.toml", release);
    isolated.write("toolchain/device/release.toml", release);
    let mut guard = Guard::new(repo.directory.path(), repo.cache.path(), true, 1).unwrap();
    guard.own_target(&repo.directory.path().join("target/hourly/catalogue"));
    let deadline = Instant::now() + Duration::from_secs(30);
    let snapshots = target.join("device-link-inputs");
    let (own_env, own_wrapper) = device_snapshot(&checkout, &snapshots);
    let (outer_env, outer_wrapper) = device_snapshot(repo.directory.path(), &snapshots);

    let run = |env: &str, wrapper: &str| {
        guard
            .shell(
                &format!(
                    "cd '{}' && CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                     EXACT_HOURLY_NATIVE_CACHE=1 {env}cargo rustc --offline --release -p leaf \
                     --target-dir target/skelios/catalogue-build/device/key/rust \
                     --config toolchain/device/release.toml {wrapper}",
                    checkout.display(),
                    target.display(),
                    target.display(),
                ),
                deadline,
            )
            .unwrap()
    };

    let own = run(&own_env, &own_wrapper);
    assert!(own.success, "isolated checkout's own snapshot failed:\n{}", own.log);

    // Seed: outer guard checkout's snapshot leaves isolated checkout paths unremapped and must fail.
    let outer = run(&outer_env, &outer_wrapper);
    assert_eq!(outer.code, Some(125), "outer snapshot was admitted:\n{}", outer.log);
    assert!(
        outer.log.contains("device-wrapper-override")
            && outer.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
            ),
        "{}",
        outer.log
    );

    // A nested isolated checkout inside `$guard_root/target/isolated` must also match its own
    // snapshot rather than collapsing back to `$guard_root`, while a normal subdirectory of
    // `$guard_root` still resolves to `$guard_root`.
    let nested = repo.directory.path().join("target/isolated");
    for rel in [
        "Cargo.toml",
        "Cargo.lock",
        "leaf/Cargo.toml",
        "leaf/src/lib.rs",
        "app/Cargo.toml",
        "app/src/lib.rs",
        "spare/Cargo.toml",
        "spare/src/lib.rs",
        "toolchain/device/remap-rustc",
        "toolchain/device/release.toml",
    ] {
        let dst = nested.join(rel);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(isolated.directory.path().join(rel), &dst).unwrap();
    }
    let nested = nested.canonicalize().unwrap();
    let nested_target = nested.join("target");
    let nested_snapshots = nested_target.join("device-link-inputs");
    let (nested_own_env, nested_own_wrapper) = device_snapshot(&nested, &nested_snapshots);
    let (nested_outer_env, nested_outer_wrapper) =
        device_snapshot(repo.directory.path(), &nested_snapshots);
    let run_nested = |env: &str, wrapper: &str| {
        guard
            .shell(
                &format!(
                    "cd '{}' && CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                     EXACT_HOURLY_NATIVE_CACHE=1 {env}cargo rustc --offline --release -p leaf \
                     --target-dir target/skelios/catalogue-build/device/key/rust \
                     --config toolchain/device/release.toml {wrapper}",
                    nested.display(),
                    nested_target.display(),
                    nested_target.display(),
                ),
                deadline,
            )
            .unwrap()
    };
    let nested_own = run_nested(&nested_own_env, &nested_own_wrapper);
    assert!(
        nested_own.success,
        "nested isolated checkout's own snapshot failed:\n{}",
        nested_own.log
    );
    let nested_outer = run_nested(&nested_outer_env, &nested_outer_wrapper);
    assert_eq!(
        nested_outer.code,
        Some(125),
        "outer guard snapshot was wrongly admitted for nested isolated checkout:\n{}",
        nested_outer.log
    );
    assert!(
        nested_outer.log.contains("device-wrapper-override")
            && nested_outer.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
            ),
        "{}",
        nested_outer.log
    );

    // Normal subdirectory of `$guard_root` resolves upward to `$guard_root`.
    let sub_target = repo.directory.path().canonicalize().unwrap().join("target/hourly/catalogue");
    let (sub_env, sub_wrapper) =
        device_snapshot(repo.directory.path(), &sub_target.join("device-link-inputs"));
    let sub_help = guard
        .shell(
            &format!(
                "cd leaf && CARGO_TARGET_DIR='{}' EXACT_HOURLY_NATIVE_CACHE=1 {sub_env}cargo build --help {sub_wrapper}",
                sub_target.display(),
            ),
            deadline,
        )
        .unwrap();
    assert!(sub_help.success, "normal subdirectory of guard_root failed:\n{}", sub_help.log);

    // Staying in `$guard_root` while targeting a sibling checkout via `--manifest-path` must
    // require the sibling checkout's wrapper snapshot (both separate and `=` flag forms).
    for flag in [
        format!("--manifest-path '{}'", checkout.join("Cargo.toml").display()),
        format!("--manifest-path='{}'", checkout.join("Cargo.toml").display()),
    ] {
        let run_manifest = |env: &str, wrapper: &str| {
            guard
                .shell(
                    &format!(
                        "CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                         EXACT_HOURLY_NATIVE_CACHE=1 {env}cargo rustc --offline --release \
                         {flag} -p leaf --target-dir '{}' \
                         --config toolchain/device/release.toml {wrapper}",
                        target.display(),
                        target.display(),
                        target.join("skelios/catalogue-build/device/key/rust").display(),
                    ),
                    deadline,
                )
                .unwrap()
        };
        let sibling_own = run_manifest(&own_env, &own_wrapper);
        assert!(
            sibling_own.success,
            "manifest-path sibling checkout own snapshot failed ({flag}):\n{}",
            sibling_own.log
        );
        let sibling_outer = run_manifest(&outer_env, &outer_wrapper);
        assert_eq!(
            sibling_outer.code,
            Some(125),
            "outer guard snapshot was wrongly admitted for --manifest-path sibling ({flag}):\n{}",
            sibling_outer.log
        );
        assert!(
            sibling_outer.log.contains("device-wrapper-override")
                && sibling_outer.log.contains(
                    "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
                ),
            "{flag}:\n{}",
            sibling_outer.log
        );
    }

    // A sibling workspace lacking `toolchain/device/remap-rustc` invoked via `--manifest-path`
    // from `$guard_root` must NOT fall back to `$guard_root`'s outer snapshot.
    let no_wrapper = Repo::new();
    let no_wrapper_root = no_wrapper.directory.path().canonicalize().unwrap();
    let no_wrapper_target = no_wrapper_root.join("target");
    let (nw_outer_env, nw_outer_wrapper) =
        device_snapshot(repo.directory.path(), &no_wrapper_target.join("device-link-inputs"));
    let nw_outer = guard
        .shell(
            &format!(
                "CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                 EXACT_HOURLY_NATIVE_CACHE=1 {nw_outer_env}cargo rustc --offline --release \
                 --manifest-path '{}' -p leaf --target-dir '{}' \
                 --config toolchain/device/release.toml {nw_outer_wrapper}",
                no_wrapper_target.display(),
                no_wrapper_target.display(),
                no_wrapper_root.join("Cargo.toml").display(),
                no_wrapper_target.join("skelios/catalogue-build/device/key/rust").display(),
            ),
            deadline,
        )
        .unwrap();
    assert_eq!(
        nw_outer.code,
        Some(125),
        "outer guard snapshot was wrongly admitted for --manifest-path workspace without remap-rustc:\n{}",
        nw_outer.log
    );
    assert!(
        nw_outer.log.contains("device-wrapper-override")
            && nw_outer.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
            ),
        "{}",
        nw_outer.log
    );

    // A nested independent `[ workspace ]` (with spaces inside brackets) at
    // `$guard_root/target/isolated-no-wrapper` lacking `toolchain/device/remap-rustc` must
    // stop at the workspace boundary and refuse `$guard_root`'s outer snapshot.
    let nested_nw = repo.directory.path().join("target/isolated-no-wrapper");
    for rel in [
        "Cargo.lock",
        "leaf/Cargo.toml",
        "leaf/src/lib.rs",
        "app/Cargo.toml",
        "app/src/lib.rs",
        "spare/Cargo.toml",
        "spare/src/lib.rs",
    ] {
        let dst = nested_nw.join(rel);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(isolated.directory.path().join(rel), &dst).unwrap();
    }
    std::fs::write(
        nested_nw.join("Cargo.toml"),
        "[ workspace ]\nmembers = [\"leaf\", \"app\", \"spare\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    let nested_nw = nested_nw.canonicalize().unwrap();
    let nested_nw_target = nested_nw.join("target");
    let (nnw_outer_env, nnw_outer_wrapper) =
        device_snapshot(repo.directory.path(), &nested_nw_target.join("device-link-inputs"));
    let nnw_outer = guard
        .shell(
            &format!(
                "CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                 EXACT_HOURLY_NATIVE_CACHE=1 {nnw_outer_env}cargo rustc --offline --release \
                 --manifest-path '{}' -p leaf --target-dir '{}' \
                 --config toolchain/device/release.toml {nnw_outer_wrapper}",
                nested_nw_target.display(),
                nested_nw_target.display(),
                nested_nw.join("Cargo.toml").display(),
                nested_nw_target.join("skelios/catalogue-build/device/key/rust").display(),
            ),
            deadline,
        )
        .unwrap();
    assert_eq!(
        nnw_outer.code,
        Some(125),
        "outer guard snapshot was wrongly admitted for nested [ workspace ] without remap-rustc:\n{}",
        nnw_outer.log
    );
    assert!(
        nnw_outer.log.contains("device-wrapper-override")
            && nnw_outer.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
            ),
        "{}",
        nnw_outer.log
    );

    // A generated single-package `[package]` + `[workspace]` opt-out shim under
    // `$guard_root/target/` referencing a `$guard_root` path dependency (such as `canvas-link`
    // or `selector-seed`) still compiles `$guard_root`'s crates and admits `$guard_root`'s wrapper.
    let guard_canonical = repo.directory.path().canonicalize().unwrap();
    let shim_dir = repo.directory.path().join("target/canvas-link");
    std::fs::create_dir_all(shim_dir.join("src")).unwrap();
    std::fs::write(
        shim_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"canvas-shim\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [dependencies]\nleaf = {{ path = \"{}\" }}\n\
             [workspace]\n[workspace.package]\nedition = \"2021\"\n",
            guard_canonical.join("leaf").display(),
        ),
    )
    .unwrap();
    std::fs::write(shim_dir.join("src/lib.rs"), "pub fn shim() -> u8 { leaf::value() }\n").unwrap();
    let shim_dir = shim_dir.canonicalize().unwrap();
    let shim_out = guard
        .shell(
            &format!(
                "CARGO_TARGET_DIR='{}' EXACT_HOURLY_NATIVE_CACHE=1 {sub_env}cargo rustc \
                 --offline --release --manifest-path '{}' --lib \
                 --config toolchain/device/release.toml {sub_wrapper}",
                sub_target.display(),
                shim_dir.join("Cargo.toml").display(),
            ),
            deadline,
        )
        .unwrap();
    assert!(
        shim_out.success,
        "generated target opt-out shim failed with guard_root wrapper:\n{}",
        shim_out.log
    );

    // An independent `[package]` + `[workspace]` (no `members`, no `.git`, no `$guard_root`
    // path dependency) even under the same `canvas-link` basename at
    // `$guard_root/target/isolated-pkg/canvas-link` must refuse `$guard_root`'s wrapper.
    let pkg_dir = repo.directory.path().join("target/isolated-pkg/canvas-link");
    std::fs::create_dir_all(pkg_dir.join("src")).unwrap();
    std::fs::write(
        pkg_dir.join("Cargo.toml"),
        "[package]\nname = \"isolated-pkg\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(pkg_dir.join("src/lib.rs"), "pub fn pkg() -> u8 { 1 }\n").unwrap();
    let pkg_dir = pkg_dir.canonicalize().unwrap();
    let pkg_out = guard
        .shell(
            &format!(
                "CARGO_TARGET_DIR='{}' EXACT_HOURLY_NATIVE_CACHE=1 {sub_env}cargo rustc \
                 --offline --release --manifest-path '{}' --lib \
                 --config toolchain/device/release.toml {sub_wrapper}",
                sub_target.display(),
                pkg_dir.join("Cargo.toml").display(),
            ),
            deadline,
        )
        .unwrap();
    assert_eq!(
        pkg_out.code,
        Some(125),
        "outer guard snapshot was wrongly admitted for target/isolated-pkg/canvas-link:\n{}",
        pkg_out.log
    );
    assert!(
        pkg_out.log.contains("device-wrapper-override")
            && pkg_out.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout"
            ),
        "{}",
        pkg_out.log
    );
}

#[test]
fn a_canvas_host_staged_outside_the_checkout_takes_the_wrapper_of_the_crates_it_links() {
    let repo = Repo::new();
    let other = Repo::new();
    repo.write("toolchain/device/release.toml", "[profile.release]\nopt-level = 1\n");
    published_wrapper(repo.directory.path());
    let mut guard = Guard::new(repo.directory.path(), repo.cache.path(), true, 1).unwrap();
    let target = repo.directory.path().canonicalize().unwrap().join("target/hourly/catalogue");
    guard.own_target(&target);
    let (environment, wrapper) =
        device_snapshot(repo.directory.path(), &target.join("device-link-inputs"));
    let staged = tempfile::tempdir().unwrap();
    let shim = staged.path().canonicalize().unwrap().join("app/canvas-host/canvas-link");
    std::fs::create_dir_all(shim.join("src")).unwrap();
    std::fs::write(shim.join("src/lib.rs"), "pub fn shim() -> u8 { leaf::value() }\n").unwrap();
    for (linked, admitted) in [(&repo, true), (&other, false)] {
        let leaf = linked.directory.path().canonicalize().unwrap().join("leaf");
        std::fs::write(
            shim.join("Cargo.toml"),
            format!(
                "[package]\nname = \"canvas-shim\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
                 [dependencies]\nleaf = {{ path = \"{}\" }}\n[workspace]\n",
                leaf.display(),
            ),
        )
        .unwrap();
        let output = guard
            .shell(
                &format!(
                    "CARGO_TARGET_DIR='{}' EXACT_HOURLY_NATIVE_CACHE=1 {environment}cargo rustc \
                     --offline --release --manifest-path '{}' --lib \
                     --config toolchain/device/release.toml {wrapper}",
                    target.display(),
                    shim.join("Cargo.toml").display(),
                ),
                Instant::now() + Duration::from_secs(30),
            )
            .unwrap();
        let refused = output.code == Some(125)
            && output.log.contains(
                "is not the snapshot published from toolchain/device/remap-rustc for this checkout",
            );
        assert!(if admitted { output.success } else { refused }, "{admitted}: {}", output.log);
    }
}

#[test]
fn catalogue_release_config_follows_an_isolated_checkout_with_its_own_target() {
    let repo = Repo::new();
    let isolated = Repo::new();
    let checkout = isolated.directory.path().canonicalize().unwrap();
    let target = checkout.join("target");
    let release = "[profile.release]\nopt-level = 1\n";
    repo.write("toolchain/device/release.toml", release);
    isolated.write("apple/tool/release.toml", release);
    isolated.write("apple/tool/other.toml", release);
    let outside = checkout.join("outside-row");
    let redirect = format!("{release}\n[build]\nbuild-dir = {:?}\n", outside.display().to_string());
    let mut guard = Guard::new(repo.directory.path(), repo.cache.path(), true, 1).unwrap();
    guard.own_target(&repo.directory.path().join("target/hourly/catalogue"));
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut failures = Vec::new();
    published_wrapper(repo.directory.path());
    let (environment, wrapper) = device_snapshot(&checkout, &target.join("device-link-inputs"));
    for (native, config, contents, admitted) in [
        (1, "toolchain/device/release.toml", release, true),
        (1, "toolchain/device/release.toml", redirect.as_str(), false),
        (1, "apple/tool/release.toml", redirect.as_str(), false),
        (1, "apple/tool/other.toml", release, false),
        (0, "toolchain/device/release.toml", release, false),
    ] {
        isolated.write("toolchain/device/release.toml", contents);
        let output = guard
            .shell(
                &format!(
                    "cd '{}' && CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                     EXACT_HOURLY_NATIVE_CACHE={native} {environment}cargo rustc --offline \
                     --release -p leaf --target-dir target/skelios/catalogue-build/device/key/rust \
                     --config {config} {wrapper}",
                    checkout.display(),
                    target.display(),
                    target.display(),
                ),
                deadline,
            )
            .unwrap();
        if if admitted {
            !output.success
        } else {
            output.code != Some(125) || !output.log.contains("private-target-override")
        } {
            failures.push(format!(
                "{native} {config} {contents:?}: exit {:?}, {}",
                output.code, output.log
            ));
        }
    }
    if outside.exists() {
        failures.push("release config redirected build output outside the row".into());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(target_os = "macos")]
#[test]
fn simulator_catalogue_and_controls_inherit_the_same_developer_directory() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let developer = |row: &str| {
        let unit = units.units.iter().find(|u| u.id == row).expect(row);
        let mut guard = Guard::new(dir.path(), dir.path(), false, 1).unwrap();
        guard.catalogues(unit).unwrap();
        let output = guard.shell_command("printenv DEVELOPER_DIR").output().unwrap();
        assert!(output.status.success(), "{row} has no DEVELOPER_DIR");
        let path = String::from_utf8(output.stdout).unwrap();
        assert!(!path.trim().is_empty(), "{row}");
        path
    };
    let selected = developer("apple-tool-publish-simulator");
    for row in
        ["apple-native-control-sequences", "defects-ios-simulator", "apple-tool-publish-device"]
    {
        assert_eq!(developer(row), selected, "{row}");
    }
}
