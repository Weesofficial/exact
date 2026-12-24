#![cfg(target_os = "macos")]

//! Automated iOS Simulator regression tests for Wave 2 Apple host fixes (`LLP 1245`):
//! compiles the real production Swift files for `iphonesimulator` and runs them on a real
//! iOS Simulator via `xcrun simctl spawn`, each paired with a W1 negative control seed:
//! 1. `NativeAppearance.swift`: `cssCanTraverse` and `cssCanReceive` safely return `false`
//!    when a view's node was removed from the snapshot instead of force-unwrapping `s.node(id)!`.
//!    An editor takes focus through a pass-through ancestor and no other disabled one.
//! 2. `Observation.swift` + `Accessibility.swift`: `rect(_:)` sanitizes `NaN`/`Infinity` so
//!    `JSONSerialization` never raises `NSInvalidArgumentException`, and `statusProjection`
//!    calls `shouldAnnounceLiveText` to debounce rapid streaming live-region updates.
//! 3. `TextMeasurement.swift` + `TextMeasureTypography.swift` + `Typography.swift`:
//!    `MeasurementFont` preserves `family`, `stretch`, `optical`, `ligatures`, `variations`,
//!    and `features`, resolving matching fonts while preserving the tabular-nums ASCII fast path.
//! 4. `Style.swift`: `SceneScroll` and `SceneBox` apply rounded corner clipping when
//!    `border-radius` + clipping (`overflow: hidden`/`scroll`) are present, and clear corner
//!    clipping when paint/radius is removed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "navigation/bar_title_arrangement.rs"]
mod bar_title_arrangement;
#[path = "appearance/native_appearance.rs"]
mod native_appearance;
#[path = "navigation/readout_bar_seeds.rs"]
mod readout_bar_seeds;
#[path = "navigation/spring_link.rs"]
mod spring_link;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

struct SimulatorLease {
    udid: String,
    booted_by_us: bool,
    _guard: std::sync::MutexGuard<'static, ()>,
}

static SIM_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Drop for SimulatorLease {
    fn drop(&mut self) {
        if self.booted_by_us {
            let _ = Command::new("xcrun")
                .args(["simctl", "shutdown", &self.udid])
                .output();
        }
    }
}

fn acquire_simulator() -> Option<SimulatorLease> {
    let guard = SIM_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let out = Command::new("xcrun")
        .args(["simctl", "list", "devices", "available", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let devices = json.get("devices")?.as_object()?;
    let mut runtimes: Vec<(&String, &serde_json::Value)> = devices
        .iter()
        .filter(|(rt, _)| rt.contains("iOS"))
        .collect();
    // Prefer newest iOS runtime first so booted simulators match the installed SDK.
    runtimes.sort_by(|a, b| b.0.cmp(a.0));
    let mut fallback_iphone: Option<String> = None;
    for (_, list) in runtimes {
        let Some(arr) = list.as_array() else {
            continue;
        };
        for dev in arr {
            if !dev
                .get("isAvailable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(udid) = dev.get("udid").and_then(|v| v.as_str()) else {
                continue;
            };
            let state = dev.get("state").and_then(|v| v.as_str()).unwrap_or("");
            let name = dev.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if state == "Booted" {
                return Some(SimulatorLease {
                    udid: udid.to_owned(),
                    booted_by_us: false,
                    _guard: guard,
                });
            }
            if fallback_iphone.is_none() && name.contains("iPhone") {
                fallback_iphone = Some(udid.to_owned());
            }
        }
    }
    let udid = fallback_iphone?;
    let boot = Command::new("xcrun")
        .args(["simctl", "boot", &udid])
        .output()
        .ok()?;
    if !boot.status.success()
        && !String::from_utf8_lossy(&boot.stderr)
            .contains("Unable to boot device in current state: Booted")
    {
        return None;
    }
    let ready = Command::new("xcrun")
        .args(["simctl", "bootstatus", &udid, "-b"])
        .output()
        .ok()?;
    if !ready.status.success() {
        let _ = Command::new("xcrun")
            .args(["simctl", "shutdown", &udid])
            .output();
        return None;
    }
    Some(SimulatorLease {
        udid,
        booted_by_us: true,
        _guard: guard,
    })
}

fn sim_sdk() -> String {
    let out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --sdk iphonesimulator --show-sdk-path");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

fn run_on_sim(sim: &SimulatorLease, bin: &Path) -> std::process::Output {
    Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .output()
        .expect("simctl spawn")
}

fn compile_swift(files: &[&Path], defines: &[&str], out_bin: &Path) {
    let sdk = sim_sdk();
    let triple = sim_target();
    let mut args = vec![
        "swiftc".to_owned(),
        "-parse-as-library".to_owned(),
        "-sdk".to_owned(),
        sdk,
        "-target".to_owned(),
        triple,
        "-swift-version".to_owned(),
        "5".to_owned(),
    ];
    for def in defines {
        args.push("-D".to_owned());
        args.push((*def).to_owned());
    }
    for file in files {
        args.push(file.to_str().unwrap().to_owned());
    }
    args.push("-o".to_owned());
    args.push(out_bin.to_str().unwrap().to_owned());
    let out = Command::new("xcrun")
        .args(&args)
        .output()
        .expect("run swiftc");
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---------------------------------------------------------------------------
// 2. Observation.swift non-finite rect JSON guard + Accessibility.swift
//    live-region debounce wiring (shouldAnnounceLiveText) & safe frame guard
// ---------------------------------------------------------------------------

const ACCESS_OBS_HARNESS: &str = include_str!("accessibility/LiveRegion.swift");

#[test]
fn nonfinite_rect_json_guard_and_live_region_debounce_pass_with_w1_seeds() {
    let obs_src = fs::read_to_string(repo_root().join("apple/swift/Observation.swift")).unwrap();
    let acc_src = fs::read_to_string(repo_root().join("apple/swift/Accessibility.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let obs_path = tmp.path().join("Observation.swift");
    let acc_path = tmp.path().join("Accessibility.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("access_obs_fix");
    let separator = repo_root().join("apple/swift/Separator.swift");
    let identifiers = repo_root().join("apple/swift/NoTestIdentifiers.swift");

    fs::write(&obs_path, &obs_src).unwrap();
    fs::write(&acc_path, &acc_src).unwrap();
    fs::write(&harness_path, ACCESS_OBS_HARNESS).unwrap();
    let defines = [
        "ACCESSIBILITY",
        "STATUS_ANNOUNCEMENTS",
        "STATUS_OBSERVATION",
    ];
    let compile = |observation: &Path, access: &Path, output: &Path| {
        compile_swift(
            &[observation, access, &separator, &identifiers, &harness_path],
            &defines,
            output,
        );
    };
    compile(&obs_path, &acc_path, &bin);

    // W1 seed 1: raw Double.init in Observation.swift must fail non-finite rect test.
    let seeded_obs = obs_src.replacen(
        "  guard !r.isNull else { return [0.0, 0.0, 0.0, 0.0] }\n  return [r.minX, r.minY, r.width, r.height].map { $0.isFinite ? Double($0) : 0.0 }",
        "  [r.minX, r.minY, r.width, r.height].map(Double.init)",
        1,
    );
    assert_ne!(
        seeded_obs, obs_src,
        "W1 rect() anchor must exist in Observation.swift"
    );
    let seeded_obs_path = tmp.path().join("ObservationSeed.swift");
    let seeded_obs_bin = tmp.path().join("access_obs_seed_rect");
    fs::write(&seeded_obs_path, &seeded_obs).unwrap();
    compile(&seeded_obs_path, &acc_path, &seeded_obs_bin);

    // W1 seed 2: bypassing shouldAnnounceLiveText in Accessibility.swift must fail debounce test.
    let seeded_acc = acc_src.replacen(
        "self.shouldAnnounceLiveText(",
        "true || self.shouldAnnounceLiveText(",
        1,
    );
    assert_ne!(
        seeded_acc, acc_src,
        "W1 shouldAnnounceLiveText call site anchor must exist in Accessibility.swift"
    );
    let seeded_acc_path = tmp.path().join("AccessibilitySeed.swift");
    let seeded_acc_bin = tmp.path().join("access_obs_seed_live");
    fs::write(&seeded_acc_path, &seeded_acc).unwrap();
    compile(&obs_path, &seeded_acc_path, &seeded_acc_bin);

    let ungrouped = acc_src.replace("return changed + alerts", "return changed");
    assert_ne!(ungrouped, acc_src);
    let ungrouped_path = tmp.path().join("Ungrouped.swift");
    let ungrouped_bin = tmp.path().join("ungrouped");
    fs::write(&ungrouped_path, ungrouped).unwrap();
    compile(&obs_path, &ungrouped_path, &ungrouped_bin);

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("OBSERVATION_AND_LIVE_REGION_PASSED"),
        "Observation + Accessibility test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    let missing = run_on_sim(&sim, &ungrouped_bin);
    assert!(
        !missing.status.success()
            && String::from_utf8_lossy(&missing.stderr)
                .contains("alert lost or duplicated its message"),
        "expected a missing grouped alert, got {missing:?}"
    );
    let res_obs = run_on_sim(&sim, &seeded_obs_bin);
    assert!(
        !res_obs.status.success(),
        "W1 seeded Observation.swift without finite guard MUST fail"
    );
    let res_acc = run_on_sim(&sim, &seeded_acc_bin);
    assert!(
        !res_acc.status.success(),
        "W1 seeded Accessibility.swift bypassing shouldAnnounceLiveText MUST fail"
    );
    assert!(
        String::from_utf8_lossy(&res_acc.stderr)
            .contains("rapid mid-sentence tokens must be debounced"),
        "unexpected live-region seed stderr: {}",
        String::from_utf8_lossy(&res_acc.stderr)
    );
}

// ---------------------------------------------------------------------------
// 3. TextMeasurement.swift: stretch, optical, family, ligatures, variations, features
// ---------------------------------------------------------------------------

const TEXT_MEASURE_HARNESS: &str = r#"
import CoreText
import Foundation
import UIKit

struct ExactSceneMetrics: Equatable {
  var width: Float = 0
  var height: Float = 0
  var baseline: Float = 0
}
struct ExactSceneResolvedStyle {
  var size: Float = 17
  var weight: UInt32 = 400
  var slant: UInt32 = 0
  var stretch: Float = 100
  var optical: UInt32 = 0
  var family: UInt32 = 0
  var line_height_set: UInt32 = 0
  var line_height: Float = 0
  var spacing: Float = 0
  var numeric: UInt32 = 0
  var ligatures: UInt32 = 0
  var bold: UInt32 = 0
  var variations_offset: UInt32 = 0
  var variations_count: UInt32 = 0
  var features_offset: UInt32 = 0
  var features_count: UInt32 = 0
}
struct ExactSceneMeasureRun {
  var style: ExactSceneResolvedStyle = ExactSceneResolvedStyle()
  var text_offset: UInt32 = 0
  var text_count: UInt32 = 0
}
struct ExactSceneMeasureParagraph {
  var strut: ExactSceneResolvedStyle = ExactSceneResolvedStyle()
  var markup: UInt32 = 0
  var direction: UInt32 = 0
  var alignment: UInt32 = 0
  var clamp: UInt32 = 0
  var overflow: UInt32 = 0
  var wrap: UInt32 = 0
  var whitespace: UInt32 = 0
  var wrap_style: UInt32 = 0
  var indent: Float = 0
  var hyphens: UInt32 = 0
  var trim: UInt32 = 0
  var edge: UInt32 = 0
  var field: UInt32 = 0
}
enum SceneKernelDirection: UInt32 { case ltr = 0, rtl = 1 }
enum SceneKernelFontStyle: UInt32 { case normal = 0, italic = 1 }
enum SceneKernelFontVariantNumeric: UInt32 { case normal = 0, tabularnums = 1 }
enum SceneKernelHyphens: UInt32 { case none, manual, auto }
enum SceneKernelWhiteSpace: UInt32 { case normal = 0, prewrap = 1, nowrap = 2, preline = 3, pre = 4 }
enum SceneKernelTextOverflow: UInt32 { case clip = 0, ellipsis = 1 }
func textAlignment(_ raw: UInt32) -> NSTextAlignment { .natural }
func textDecoration(_ raw: UInt32) -> [NSAttributedString.Key: Any] { [:] }
func clampBaseline(_ baseline: CGFloat, height: Float) -> Float {
  let b = Float(baseline)
  guard b.isFinite, height.isFinite, height > 0 else { return 0 }
  return min(max(0, b), height)
}
enum SceneTable { case textstyle }
enum SceneKind: UInt32 { case box, text, button, field, select }
struct ExactSceneNode { var kind: UInt32 = 0 }
final class Snapshot {
  func parent(_ id: UInt32) -> Int32 { -1 }
  func parent(_ id: Int32) -> Int32 { -1 }
  func node(_ id: Int32) -> ExactSceneNode? { nil }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? { nil }
  func text(_ id: UInt32) -> String { "" }
}
final class SessionView: UIView {
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var typographyCache: AnyObject?
  func platformFont(_ id: UInt32) -> UIFont { .systemFont(ofSize: 17) }
}
struct ExactSceneTextStyle {
  var hyphens: UInt32 = 1
  var weight: UInt32 = 0; var slant: UInt32 = 0; var numeric: UInt32 = 0
  var alignment: UInt32 = 0; var line_height_set: UInt32 = 0; var line_height: Float = 0
  var whitespace: UInt32 = 0; var clamp: UInt32 = 0; var overflow: UInt32 = 0
  var spacing: Float = 0; var direction: UInt32 = 0; var decoration: UInt32 = 0
}

@main
@MainActor
struct TextMeasureMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func measureOne(
    _ text: String, _ configure: (inout ExactSceneResolvedStyle, inout [UInt8]) -> Void
  ) -> ExactSceneMetrics {
    var arena = Array(text.utf8)
    var style = ExactSceneResolvedStyle()
    style.size = 24
    style.weight = 400
    configure(&style, &arena)
    var run = ExactSceneMeasureRun(style: style, text_offset: 0, text_count: UInt32(text.utf8.count))
    var p = ExactSceneMeasureParagraph()
    p.strut = style
    var out = ExactSceneMetrics()
    arena.withUnsafeBufferPointer { buf in
      measureStyledText(&run, 1, &p, buf.baseAddress, buf.count, .infinity, &out)
    }
    return out
  }

  static func main() {
    let sample = "iiiii WWW 0123456789"
    // 1. Monospace family (family = 5/6) MUST measure wider than proportional system-ui (family = 0)
    //    for narrow characters like "iiiiiiiii"!
    let narrowText = "iiiiiiiiiiii"
    let propMetrics = measureOne(narrowText) { s, _ in s.family = 0 }
    let monoMetrics = measureOne(narrowText) { s, _ in s.family = 5 }
    check(
      monoMetrics.width > propMetrics.width + 20,
      "monospace family=5 must measure significantly wider than system-ui for 'i's: mono=\(monoMetrics.width) prop=\(propMetrics.width)"
    )

    // 2. Serif family (family = 4) resolves a distinct font descriptor from default sans-serif.
    var serifStyle = ExactSceneResolvedStyle()
    serifStyle.size = 24
    serifStyle.weight = 400
    serifStyle.family = 4
    let emptyBytes: [UInt8] = [0]
    let serifFont = emptyBytes.withUnsafeBufferPointer { MeasurementFont(serifStyle, $0).resolve() }
    var sansStyle = serifStyle
    sansStyle.family = 0
    let sansFont = emptyBytes.withUnsafeBufferPointer { MeasurementFont(sansStyle, $0).resolve() }
    check(
      serifFont.fontName != sansFont.fontName,
      "serif family=4 must resolve a different face from sans-serif: serif=\(serifFont.fontName) sans=\(sansFont.fontName)"
    )

    // 3. font-stretch (50% condensed vs 150% expanded) MUST change measured width on SF Pro!
    let normalStretch = measureOne(sample) { s, _ in s.stretch = 100 }
    let condensed = measureOne(sample) { s, _ in s.stretch = 50 }
    let expanded = measureOne(sample) { s, _ in s.stretch = 150 }
    check(
      condensed.width < normalStretch.width && expanded.width > normalStretch.width,
      "font-stretch must affect measured width: condensed=\(condensed.width) normal=\(normalStretch.width) expanded=\(expanded.width)"
    )

    // 4. font-variation-settings ("wdth" 60 vs "wdth" 140) MUST change measured width.
    let varNarrow = measureOne(sample) { s, arena in
      let v = Array("\"wdth\" 60".utf8)
      s.variations_offset = UInt32(arena.count)
      s.variations_count = UInt32(v.count)
      arena.append(contentsOf: v)
    }
    let varWide = measureOne(sample) { s, arena in
      let v = Array("\"wdth\" 140".utf8)
      s.variations_offset = UInt32(arena.count)
      s.variations_count = UInt32(v.count)
      arena.append(contentsOf: v)
    }
    check(
      varWide.width > varNarrow.width + 10,
      "font-variation-settings wdth must affect measured width: narrow=\(varNarrow.width) wide=\(varWide.width)"
    )

    // 5. font-feature-settings ("tnum" 1 vs "pnum" 1) and ligatures resolve distinct CTFont feature attributes.
    let featBytes = Array("\"tnum\" 1".utf8)
    var featStyle = ExactSceneResolvedStyle()
    featStyle.size = 24
    featStyle.weight = 400
    featStyle.ligatures = 2 // no-common-ligatures
    featStyle.features_offset = 0
    featStyle.features_count = UInt32(featBytes.count)
    let featFont = featBytes.withUnsafeBufferPointer { MeasurementFont(featStyle, $0).resolve() }
    let ctFeatures = CTFontDescriptorCopyAttribute(
      CTFontCopyFontDescriptor(featFont as CTFont), kCTFontFeatureSettingsAttribute
    ) as? [[CFString: Any]] ?? []
    check(
      !ctFeatures.isEmpty,
      "ligatures + font-feature-settings must be attached to resolved CTFont descriptor"
    )

    // 5b. font-optical-sizing: none (optical = 1) disables optical size variation on SF Pro.
    var optStyle = ExactSceneResolvedStyle()
    optStyle.size = 24
    optStyle.weight = 400
    optStyle.optical = 1
    let optFont = emptyBytes.withUnsafeBufferPointer { MeasurementFont(optStyle, $0).resolve() }
    let optAttr = CTFontDescriptorCopyAttribute(
      CTFontCopyFontDescriptor(optFont as CTFont), kCTFontOpticalSizeAttribute
    ) as? String
    check(
      optAttr == "none",
      "optical=1 must set kCTFontOpticalSizeAttribute to \"none\"; got \(String(describing: optAttr))"
    )

    // 6. Plain system tabular-nums ASCII fast path still matches NSString exact width!
    let digits = "$1,234.56"
    let tabMetrics = measureOne(digits) { s, _ in s.numeric = 1 }
    let refFont = typographyFont(UIFont.systemFont(ofSize: 24, weight: .regular), 0, 1)
    let refWidth = Float(ceil((digits as NSString).size(withAttributes: [.font: refFont]).width))
    check(
      tabMetrics.width == refWidth,
      "plain tabular-nums ASCII fast path must match NSString width: got=\(tabMetrics.width) ref=\(refWidth)"
    )

    print("TEXT_MEASUREMENT_FULL_TYPOGRAPHY_PASSED")
    exit(0)
  }
}
"#;

#[test]
fn text_measurement_resolves_family_stretch_optical_variations_and_features() {
    let tm_src = fs::read_to_string(repo_root().join("apple/swift/TextMeasurement.swift")).unwrap();
    let tmt_src =
        fs::read_to_string(repo_root().join("apple/swift/TextMeasureTypography.swift")).unwrap();
    let typo_src = fs::read_to_string(repo_root().join("apple/swift/Typography.swift")).unwrap();
    let ts_src = fs::read_to_string(repo_root().join("apple/swift/TextStyle.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let tm_path = tmp.path().join("TextMeasurement.swift");
    let tmt_path = tmp.path().join("TextMeasureTypography.swift");
    let typo_path = tmp.path().join("Typography.swift");
    let ts_path = tmp.path().join("TextStyle.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("text_measure_fix");

    fs::write(&tm_path, &tm_src).unwrap();
    fs::write(&tmt_path, &tmt_src).unwrap();
    fs::write(&typo_path, &typo_src).unwrap();
    fs::write(&ts_path, &ts_src).unwrap();
    fs::write(&harness_path, TEXT_MEASURE_HARNESS).unwrap();
    let defines = ["TYPOGRAPHY"];
    compile_swift(
        &[&tm_path, &tmt_path, &typo_path, &ts_path, &harness_path],
        &defines,
        &bin,
    );

    // W1 seed: dropping applyMeasurementTypography + family resolution must fail!
    let seeded_tm = tm_src
        .replacen("switch family {", "switch UInt32(0) {", 1)
        .replacen(
            "guard !key.usesPlainSystemFont else { return base }",
            "guard false else { return base }",
            1,
        );
    assert_ne!(
        seeded_tm, tm_src,
        "W1 TextMeasurement seed anchor must exist"
    );
    let seeded_tm_path = tmp.path().join("TextMeasurementSeed.swift");
    let seeded_bin = tmp.path().join("text_measure_seed");
    fs::write(&seeded_tm_path, &seeded_tm).unwrap();
    compile_swift(
        &[
            &seeded_tm_path,
            &tmt_path,
            &typo_path,
            &ts_path,
            &harness_path,
        ],
        &defines,
        &seeded_bin,
    );

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("TEXT_MEASUREMENT_FULL_TYPOGRAPHY_PASSED"),
        "TextMeasurement test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let seeded_res = run_on_sim(&sim, &seeded_bin);
    assert!(
        !seeded_res.status.success(),
        "W1 seeded TextMeasurement dropping family/stretch/variations MUST fail"
    );

    // Also verify TextMeasurement.swift compiles cleanly against TextMeasureLabel.swift
    // (the non-TYPOGRAPHY build configuration used by apps without typography rows).
    let tml_src =
        fs::read_to_string(repo_root().join("apple/swift/TextMeasureLabel.swift")).unwrap();
    let tml_path = tmp.path().join("TextMeasureLabel.swift");
    let label_harness_path = tmp.path().join("LabelHarness.swift");
    let label_bin = tmp.path().join("text_measure_label_check");
    fs::write(&tml_path, &tml_src).unwrap();
    fs::write(
        &label_harness_path,
        r#"
import CoreText
import UIKit
struct ExactSceneMetrics { var width: Float = 0; var height: Float = 0; var baseline: Float = 0 }
struct ExactSceneResolvedStyle {
  var size: Float = 17; var weight: UInt32 = 400; var slant: UInt32 = 0
  var stretch: Float = 100; var optical: UInt32 = 0; var family: UInt32 = 0
  var line_height_set: UInt32 = 0; var line_height: Float = 0; var spacing: Float = 0
  var numeric: UInt32 = 0; var ligatures: UInt32 = 0; var bold: UInt32 = 0
  var variations_offset: UInt32 = 0; var variations_count: UInt32 = 0
  var features_offset: UInt32 = 0; var features_count: UInt32 = 0
}
struct ExactSceneMeasureRun { var style = ExactSceneResolvedStyle(); var text_offset: UInt32 = 0; var text_count: UInt32 = 0 }
struct ExactSceneMeasureParagraph {
  var strut = ExactSceneResolvedStyle(); var markup: UInt32 = 0; var direction: UInt32 = 0
  var alignment: UInt32 = 0; var clamp: UInt32 = 0; var overflow: UInt32 = 0; var wrap: UInt32 = 0
  var whitespace: UInt32 = 0; var wrap_style: UInt32 = 0; var indent: Float = 0
  var hyphens: UInt32 = 0; var trim: UInt32 = 0; var edge: UInt32 = 0
}
enum SceneKernelDirection: UInt32 { case ltr = 0, rtl = 1 }
enum SceneKernelFontStyle: UInt32 { case normal = 0, italic = 1 }
enum SceneTable { case textstyle }
struct ExactSceneTextStyle { var weight: UInt32 = 0; var alignment: UInt32 = 0 }
final class Snapshot {
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? { nil }
  func text(_ id: UInt32) -> String { "" }
}
final class SessionView: UIView {
  var snapshot: Snapshot? = Snapshot()
  func platformFont(_ id: UInt32) -> UIFont { .systemFont(ofSize: 17) }
}
func textAlignment(_ raw: UInt32) -> NSTextAlignment { .natural }
func clampBaseline(_ baseline: CGFloat, height: Float) -> Float { Float(baseline) }
func measureSingleLineCoreText(_ raw: UnsafeBufferPointer<UInt8>, _ font: UIFont, _ width: Float) -> ExactSceneMetrics? { nil }
@main struct LabelMain { static func main() {} }
"#,
    )
    .unwrap();
    compile_swift(
        &[&tm_path, &tml_path, &ts_path, &label_harness_path],
        &[],
        &label_bin,
    );
}

#[test]
fn variable_font_weights_match_in_the_label_and_worker() {
    let root = repo_root();
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("weights");
    fs::copy(
        root.join("web/tests/fixtures/InterVariable.ttf"),
        tmp.path().join("InterVariable.ttf"),
    )
    .unwrap();
    fs::write(
        tmp.path().join("font-stacks.json"),
        r#"{
          "stacks":{"8":["Brand"],"9":["Brand","system-ui"],"10":["Pinned"],"11":["Georgia"]},
          "faces":{
            "Brand":[{"source":"InterVariable.ttf","weight":350,"weightMax":650}],
            "Pinned":[{"source":"InterVariable.ttf","weight":525}]
          }
        }"#,
    )
    .unwrap();
    let source = root.join("apple/fonts/FontsHost.swift");
    let probe = root.join("apple/tool/tests/typography/VariableWeight.swift");
    compile_swift(&[&source, &probe], &[], &bin);
    let sim = acquire_simulator().expect("an iOS simulator for font resolution");
    let result = run_on_sim(&sim, &bin);
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("Variable weights passed"));
}

// ---------------------------------------------------------------------------
// 4. Style.swift: rounded corner clipping on SceneScroll and SceneBox
// ---------------------------------------------------------------------------

const STYLE_CORNER_CLIP_HARNESS: &str = concat!(
    include_str!("navigation/StyleCornerClip.swift"),
    include_str!("../../swift/SnapAreas.swift"),
);

#[test]
fn style_rounded_corner_clipping_on_scene_scroll_and_box_with_w1_seed() {
    let style_src = fs::read_to_string(repo_root().join("apple/swift/Style.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let style_path = tmp.path().join("Style.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("style_corner_clip");

    fs::write(&style_path, &style_src).unwrap();
    fs::write(&harness_path, STYLE_CORNER_CLIP_HARNESS).unwrap();
    let modes = &["BOX_PAINT", "NAV_CHROME", "VIEWPORT", "SCROLL"];
    let visibility = repo_root().join("apple/development/Visibility.swift");
    let snap = tmp.path().join("Snap.swift");
    let reveal = tmp.path().join("Reveal.swift");
    fs::write(&snap, include_str!("../../swift/Snap.swift")).unwrap();
    fs::write(&reveal, include_str!("../../swift/Reveal.swift")).unwrap();
    let compile = |style: &Path, out: &Path| {
        compile_swift(
            &[style, &visibility, &harness_path, &snap, &reveal],
            modes,
            out,
        );
    };
    compile(&style_path, &bin);

    let seeded_style = style_src.replacen(
        "let rounded = radii.contains(where: isRounded)",
        "let rounded = false",
        1,
    );
    assert_ne!(
        seeded_style, style_src,
        "W1 Style rounded clip anchor must exist"
    );
    let seeded_path = tmp.path().join("StyleSeed.swift");
    let seeded_bin = tmp.path().join("style_corner_clip_seed");
    fs::write(&seeded_path, &seeded_style).unwrap();
    compile(&seeded_path, &seeded_bin);

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("STYLE_ROUNDED_CORNER_CLIP_PASSED"),
        "Style rounded corner clip failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let seeded_res = run_on_sim(&sim, &seeded_bin);
    assert!(
        !seeded_res.status.success(),
        "W1 seeded Style.swift omitting rounded corner clipping MUST fail"
    );
    for (name, anchor, replacement, expected) in [
        (
            "outer_port",
            "portBorder = CGFloat(b)",
            "portBorder = 0",
            "port missed its padding edge",
        ),
        (
            "border_hit",
            "return bounds.insetBy(dx: -portBorder, dy: -portBorder).contains(point)",
            "return bounds.contains(point)",
            "border lost its pan",
        ),
        (
            "row_hit",
            "&& !view.bounds.contains(point)",
            "&& false",
            "border lost its pan",
        ),
        (
            "exact_column",
            "size == port || placement(id)?.1.insetBy(dx: border, dy: border).size == port",
            "size == port",
            "snapped width added a mask",
        ),
        (
            "glass_resize",
            "border > 0 ? snapshot?.node(id)?.frame.size ?? bounds.size : bounds.size",
            "bounds.size",
            "glass clip used stale height",
        ),
        (
            "resizing",
            "size == port || placement(id)?.1.insetBy(dx: border, dy: border).size == port",
            "abs(size.width - width) < 1, abs(size.height - view.bounds.height) < 1",
            "resized border used the wrong bounds",
        ),
        (
            "paint_grid",
            "b * 64 == (Float(layer.borderWidth) * 64).rounded()",
            "CGFloat(b) == layer.borderWidth",
            "fractional border masked",
        ),
        (
            "paging",
            "origin: scrollBorder(scroll)",
            "origin: 0",
            "border disabled paging",
        ),
        (
            "snap",
            "inset.left + credit.left + border",
            "inset.left + credit.left",
            "border shifted snap",
        ),
        (
            "reveal",
            "let local = rect.offsetBy(dx: -border, dy: -border)",
            "let local = rect",
            "border shifted reveal",
        ),
        (
            "lost_title",
            "return CGRect(x: original.minX, y: 0, width: original.width, height: edge)",
            "return original",
            "selected list stopped below the large title",
        ),
        (
            "short_sheet",
            "sheet || !viewportCover",
            "!viewportCover",
            "sheet list tracked the collapsed safe top",
        ),
        (
            "sheet_sibling",
            "snapshot.children(route).filter({ $0 != row.header }) == [id]",
            "true",
            "sheet moved a sibling under the bar",
        ),
        (
            "short_clip",
            "fullListClip(id, r)",
            "false",
            "logical clip cut off the last rows",
        ),
        (
            "wrong_reader",
            "row.title_mode == 1, row.scroll == id, row.bar != 2",
            "row.title_mode == 1, row.bar != 2",
            "unselected list moved under the bar",
        ),
        (
            "missed_policy",
            "for row in revision.scroll_policies { candidate(row.node) }",
            "",
            "policy edit missed the selected list",
        ),
        (
            "ignored_gap",
            "rect.minY == parent.safeAreaInsets.top,",
            "true,",
            "authored gap was removed",
        ),
        (
            "rounded_title",
            "paintRadii(paint).contains(where: isRounded)",
            "false",
            "rounded list lost its boundary",
        ),
        (
            "snapped_clip",
            "fullListClip(id, clip)",
            "fullListClip(id, clip), CGFloat(clip.height) == rect.height",
            "pixel rounding interrupted the title transition",
        ),
        (
            "retained_mask",
            "fullListClip(id, r)",
            "fullListClip(id, r), r.height.rounded() == r.height",
            "retained bounds kept a short mask",
        ),
        (
            "short_bottom",
            "? bottom : rect.maxY",
            "? rect.maxY : rect.maxY",
            "list stopped above the home indicator",
        ),
        (
            "fractional_bottom",
            "abs(rect.maxY - safeBottom) <= bottom.ulp",
            "rect.maxY == safeBottom",
            "fractional safe bottom interrupted the title transition",
        ),
        (
            "bottom_gap",
            "? bottom : rect.maxY",
            "? bottom : bottom",
            "authored bottom gap was removed",
        ),
    ] {
        let path = match name {
            "snap" | "paging" => &snap,
            "reveal" => &reveal,
            _ => &style_path,
        };
        let src = fs::read_to_string(path).unwrap();
        assert_eq!(src.matches(anchor).count(), 1, "missing {name} anchor");
        fs::write(path, src.replace(anchor, replacement)).unwrap();
        let mutant = tmp.path().join(name);
        compile(&style_path, &mutant);
        fs::write(path, src).unwrap();
        let result = run_on_sim(&sim, &mutant);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && stderr.contains(expected),
            "unexpected {name} result: {stderr}"
        );
    }
}

#[path = "navigation/bar_item_seeds.rs"]
mod bar_item_seeds;
#[path = "navigation/shortcuts.rs"]
mod shortcuts;

const CHROME_BAR_ITEMS_HARNESS: &str = concat!(
    include_str!("../../glass/ButtonConfiguration.swift"),
    include_str!("navigation/BarItemScene.swift"),
    include_str!("navigation/BarTitles.swift"),
);

#[test]
fn chrome_projects_header_bar_buttons_and_refuses_drop_seed() {
    let swift = repo_root().join("apple/swift");
    let navigation = fs::read_to_string(swift.join("Navigation.swift")).unwrap();
    let start = navigation.find("  func layoutEntries(").unwrap();
    let end = start + navigation[start..].find("\n  }").unwrap() + 4;
    let commands = include_str!("../../swift/Shortcuts.swift").replace(
        "UIDevice.current.userInterfaceIdiom",
        "UIUserInterfaceIdiom.pad",
    );
    let chrome_src = format!(
        "{}\n{}\nextension SessionView {{\n{}\n}}\n{commands}\n{}\n{}\n",
        fs::read_to_string(swift.join("Chrome.swift")).unwrap(),
        include_str!("../../swift/ChromeProminence.swift"),
        &navigation[start..end],
        include_str!("../../system-bars/MenuCommands.swift"),
        include_str!("navigation/BarCommands.swift"),
    );
    let tmp = tempfile::tempdir().unwrap();
    let chrome_path = tmp.path().join("Chrome.swift");
    fs::write(&chrome_path, &chrome_src).unwrap();
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("chrome_bar_items");

    let style = exact_core_plan::measured_button_style("bordered-prominent").unwrap();
    let harness =
        format!("let borderedProminentStyle: UInt32 = {style}\n{CHROME_BAR_ITEMS_HARNESS}");
    fs::write(&harness_path, &harness).unwrap();
    let badge_path = swift.join("ChromeBadge.swift");
    let support = [
        "ArrangementBar.swift",
        "ChromeReadout.swift",
        "LeadingTitle.swift",
        "Control.swift",
        "NoTestIdentifiers.swift",
    ]
    .map(|file| swift.join(file));
    let compile_chrome = |a: &Path, b: &Path, out: &Path| {
        let mut files = vec![a, b];
        files.extend(support.iter().map(PathBuf::as_path));
        files.push(&harness_path);
        compile_swift(&files, &["TEXT_STYLES", "BUTTON", "ALERTS"], out);
    };
    compile_chrome(&chrome_path, &badge_path, &bin);

    let seeded_chrome = chrome_src.replacen(
        "applyChromeBarItems(c, routeNode: entry.node, chrome: r, in: s)",
        "let _ = (c, entry.node, r, s)",
        2,
    );
    assert_ne!(seeded_chrome, chrome_src, "missing bar item seed anchor");
    let seed = tmp.path().join("ChromeSeed.swift");
    let mutant = tmp.path().join("chrome_bar_items_seed");
    fs::write(&seed, &seeded_chrome).unwrap();
    compile_chrome(&seed, &badge_path, &mutant);

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("CHROME_BAR_ITEMS_PASSED"),
        "Chrome bar items test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let seeded_res = run_on_sim(&sim, &mutant);
    let seeded_err = String::from_utf8_lossy(&seeded_res.stderr);
    assert!(
        !seeded_res.status.success()
            && (seeded_err.contains("leading items must supplement Back button")
                || seeded_err.contains("expected 1 leading item")),
        "expected missing bar items to fail: {seeded_err}"
    );
    let badge_src = fs::read_to_string(&badge_path).unwrap();
    let mut seeds = bar_item_seeds::SEEDS.to_vec();
    if stdout.contains("PLACED_COMMANDS_PASSED") {
        seeds.extend_from_slice(bar_item_seeds::MENU_SEEDS);
    }
    readout_bar_seeds::run_seeds(
        &seeds,
        &stdout,
        &chrome_src,
        &badge_src,
        &chrome_path,
        &badge_path,
        &seed,
        &mutant,
        compile_chrome,
        |bin| run_on_sim(&sim, bin),
    );
    let mut sources = vec![chrome_path.as_path(), badge_path.as_path()];
    sources.extend(support.iter().map(PathBuf::as_path));
    bar_title_arrangement::verify(
        &repo_root(),
        tmp.path(),
        &stdout,
        &harness,
        &sources,
        &mutant,
        compile_swift,
        |bin| run_on_sim(&sim, bin),
    );
}

#[test]
fn detail_search_keeps_a_push_visible_across_result_replacement() {
    let root = repo_root();
    let source = root.join("apple/swift/SearchResults.swift");
    let probe = root.join("apple/tool/tests/navigation/DetailSearch.swift");
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("detail_search");
    let header = root.join("apple/swift/HeaderSearch.swift");
    let controls = root.join("apple/controls/SearchControls.swift");
    let options = root.join("apple/scene/SearchOptions.swift");
    let segments = root.join("apple/controls/SearchSegments.swift");
    let scopes = root.join("apple/controls/HeaderScopes.swift");
    let field = include_str!("../../swift/Field.swift");
    let offsets = &field[field.find("extension TextInputView {").unwrap()
        ..field.find("extension Snapshot {").unwrap()];
    let navigation = fs::read_to_string(root.join("apple/swift/Navigation.swift")).unwrap();
    let start = navigation
        .find("  private func isInteractiveTransition(")
        .unwrap();
    let detach = navigation.split_once("extension SessionView:").unwrap().0;
    let bars = navigation.find("  func barsMoving(").unwrap();
    let end = bars + navigation[bars..].find("\n  }").unwrap() + 4;
    let applier = fs::read_to_string(root.join("apple/swift/ApplierApply.swift")).unwrap();
    let search = applier.find("    prepareHeaderSearch(").unwrap();
    let after = search + applier[search..].find("\n    var ancestors").unwrap();
    let text = format!(
        r#"{}
{detach}
typealias TextInputView = UITextField
{offsets}
{}
extension SessionView {{
{}
  func applySearchRemoval(_ snapshot: Snapshot) {{
    let navChanged = false, generations: Set<UInt32> = [], itemRoutes: Set<UInt32> = [10]
    var revision = Revision()
    revision.header.whole = 0
    revision.removals = [.init(table: SceneTable.node.rawValue)]
    var touched = Set<UInt32>(), gates = Set<UInt32>(), geometry = [UInt32]()
{}
  }}
}}
@inline(__always) private func isRefreshControlHook<T: UIView>(_: T, _: UIView) -> Bool {{ false }}
"#,
        fs::read_to_string(&source).unwrap(),
        exact_apple_tool::build::HEADER_SELECTION,
        &navigation[start..end],
        &applier[search..after]
    );
    // Exercise the mounted child without requiring the arrangement container SDK.
    let arrangement = include_str!("../../swift/ArrangementHost.swift");
    let pane = arrangement.find("func reportArrangedOwners(").unwrap();
    let end = arrangement[pane..].find("@available(iOS 27.1, *)").unwrap() + pane;
    let sidebar = include_str!("../../swift/TabSidebar.swift");
    let report = sidebar.find("@MainActor func reportTabOwners(").unwrap();
    let text = format!(
        r#"{text}
{}
@MainActor
{}
@MainActor func arrangedPane(_ host: SessionView) -> UIViewController {{
  ContentPane(host, 30, 1, mounted: arrangedParent)
}}
@MainActor private struct Arrangements {{
  let roots: [UInt32: ContentPane]
  static func installed(_ host: SessionView) -> Arrangements? {{
    guard let pane = host.views[30]?.next as? ContentPane else {{ return nil }}
    return Arrangements(roots: [30: pane])
  }}
}}
{}
"#,
        include_str!("../../swift/ContentPane.swift"),
        &arrangement[pane..end],
        &sidebar[report..]
    );
    let seed = tmp.path().join("SearchResults.swift");
    fs::write(&seed, &text).unwrap();
    let margins = root.join("apple/swift/ControllerMargins.swift");
    let build = |field: &Path| {
        compile_swift(
            &[
                &seed, field, &controls, &options, &segments, &scopes, &margins, &probe,
            ],
            &[],
            &bin,
        );
    };
    build(&header);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let out = run_on_sim(&sim, &bin);
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stdout).contains("Search replacement passed"),
        "{out:?}"
    );
    let check_seed = |field: &Path, from: &str, failure: &str| {
        build(field);
        let result = run_on_sim(&sim, &bin);
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(failure),
            "search seed {from:?} should fail at {failure}: {error}"
        );
    };
    let defaults = fs::read_to_string(&header).unwrap();
    let changed = tmp.path().join("HeaderSearch.swift");
    for (from, to, failure) in [
        (
            "row.flags & (1 << 8) == 0",
            "false",
            "plain search stayed pinned",
        ),
        (
            "if item.hidesSearchBarWhenScrolling != hides",
            "if old == nil",
            "retained search ignored sticky",
        ),
        (
            "item.flags & 8 == 0",
            "true",
            "search replaced the keyboard",
        ),
        (
            "item.flags & 16 == 0",
            "true",
            "search replaced autocorrection",
        ),
        (
            "preserveDisabledSearch(view, disabled)",
            "",
            "sidebar enabled a disabled search field",
        ),
        (
            "    disabledObservation = nil",
            "",
            "retired editor still enforced its disabled state",
        ),
        (
            "exact_snapshot_native_chrome_control_exposed(scene.raw, node.node)",
            "true",
            "search exposure ignored coverage",
        ),
    ] {
        assert_eq!(defaults.matches(from).count(), 1);
        fs::write(&changed, defaults.replace(from, to)).unwrap();
        check_seed(&changed, from, failure);
    }
    for (from, to, failure) in [
        (
            "self.mounted(host, self.root) === self.view",
            "true",
            "a replaced pane reported its old safe area",
        ),
        (
            "mounted(host, id.node) == nil",
            "true",
            "a remount lost its safe area",
        ),
        (
            "host.snapshot?.node(id.node)?.generation == id.generation,",
            "",
            "a retired generation cleared a new owner",
        ),
        (
            "    releaseOwner()",
            "",
            "retiring a live result must withdraw its safe area once",
        ),
        (
            "watchOwnerEdge(view) { [weak self] in self?.report() }",
            "if !(self is ResultPane) { watchOwnerEdge(view) { [weak self] in self?.report() } }",
            "missing results observer",
        ),
        (
            "watchOwnerEdge(view) { [weak self] in self?.report() }",
            "if self is ResultPane { watchOwnerEdge(view) { [weak self] in self?.report() } }",
            "missing arrangement observer",
        ),
        (
            "_ = applyControllerMinimum(host, root, pane)",
            "",
            "search ignored its root minimum",
        ),
        (
            "where applyControllerMinimum(host, root, pane)",
            "where false",
            "unset left results opted out",
        ),
        (
            "reportSearchOwners(host, in: tabs)",
            "",
            "sidebar skipped a mounted pane",
        ),
        (
            "reportSearchOwners(host, in: tabs)",
            "reportSearchOwners(host)",
            "another tab controller refreshed the panes",
        ),
        (
            "return [pane] + pages.dropFirst(index + 1)",
            "return [pane] + pages",
            "Back lost its native search destination",
        ),
        (
            "if base == 0 { return [pane] + pages }",
            "if base == 0 { return pages }",
            "an empty detail became a Back step",
        ),
        (
            "nav.viewControllers.first as? ResultPane\n}",
            "nav.topViewController as? ResultPane\n}",
            "a push lost the large-title root",
        ),
        (
            "return pane.route",
            "return nil",
            "results lost their search route",
        ),
        (
            "navigationItem.largeTitleDisplayMode = .always",
            "navigationItem.largeTitleDisplayMode = .never",
            "missing native results title",
        ),
        (
            "host?.refreshChromeTitles(nil, restored: nav)",
            "",
            "dismissal skipped the restored title",
        ),
        (
            "nav.setNavigationBarHidden(priorBar.hidden, animated: false)",
            "nav.setNavigationBarHidden(false, animated: false)",
            "dismissal changed the covered page",
        ),
        (
            " && !modals.resizingSheet",
            "",
            "bar geometry blocked a resizing sheet",
        ),
        (
            "!keys.isEmpty && !modals.resizingSheet",
            "false",
            "ordinary layout ignored moving bar geometry",
        ),
        (
            "if p.opacity != l.opacity ||",
            "if (!modals.resizingSheet && p.opacity != l.opacity) ||",
            "sheet resize released an outgoing item",
        ),
        (
            "if top != 0, base == top,",
            "if false,",
            "early fold restored the covered selection",
        ),
        (
            "if search.isBeingDismissed { return }",
            "",
            "dismissal restored the covered page before UIKit finished",
        ),
        ("bar.window != nil", "true", "detached bar held publication"),
        (
            "bar.window != nil",
            "bar.window == nil",
            "visible bar released publication",
        ),
        (
            " || !itemRoutes.isEmpty",
            "",
            "a removed field retained its search controller",
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        fs::write(&seed, text.replace(from, to)).unwrap();
        check_seed(&header, from, failure);
    }
}

#[test]
fn grouped_row_lines_follow_the_label_and_card_lifetime() {
    // The image build links the leading-symbol test beside the painter.
    let source = ["swift/GroupedLines", "image-pipeline/GroupedSymbol"]
        .map(|name| fs::read_to_string(repo_root().join(format!("apple/{name}.swift"))).unwrap())
        .concat();
    let tmp = tempfile::tempdir().unwrap();
    let harness = repo_root().join("apple/tool/tests/appearance/GroupedLineProbe.swift");
    let source = source
        + "\n"
        + &fs::read_to_string(repo_root().join("apple/swift/SidebarList.swift")).unwrap();
    let file = tmp.path().join("Lines.swift");
    let sim = acquire_simulator();
    for (name, before, after) in [
        ("positive", "", ""),
        (
            "sheet",
            "return .systemGroupedBackground",
            "return .systemBackground",
        ),
        (
            "ground",
            "fill = .systemGroupedBackground",
            "fill = .systemBackground",
        ),
        (
            "surface",
            "? .secondarySystemGroupedBackground : nil",
            "? .white : nil",
        ),
        ("edge", "? .separator : nil", "? .opaqueSeparator : nil"),
        ("direction", "row.flags & SceneFlag.layoutRtl != 0", "false"),
        ("symbol", "?.kind == 2", "?.kind != 0"),
        ("top", "site.grouped_edges & 2 == 0", "true"),
        ("bottom", "site.grouped_edges & 4 == 0", "true"),
        ("retire", "old?.removeFromSuperlayer()", "_ = old"),
        ("offset", "force: descendants", "force: true"),
        ("ambiguous", "matches.count == 1", "!matches.isEmpty"),
        (
            "restore",
            "content?.isOpaque = saved.1",
            "content?.isOpaque = false",
        ),
        ("card", "if sidebarCard(host, card)", "if false"),
        (
            "inspector",
            "plate.backgroundColor = .secondarySystemGroupedBackground",
            "plate.backgroundColor = .white",
        ),
        ("detach", "plate.removeFromSuperview()", "_ = plate"),
        ("recycle", "plate.superview === view", "false"),
        ("radius", "CGFloat(paint.top_left_x)", "0"),
        (
            "resize",
            "[.flexibleWidth, .flexibleHeight]\n      plate.backgroundColor = .secondary",
            "[]\n      plate.backgroundColor = .secondary",
        ),
        (
            "replace",
            "ancestors.contains(lists.inspectorScroll)",
            "false",
        ),
    ] {
        let changed = source.replacen(before, after, 1);
        assert_eq!(changed == source, name == "positive", "{name}");
        fs::write(&file, changed).unwrap();
        let binary = tmp.path().join(name);
        compile_swift(&[&file, &harness], &["ACCESSIBILITY"], &binary);
        if let Some(sim) = &sim {
            let result = run_on_sim(sim, &binary);
            let error = String::from_utf8_lossy(&result.stderr);
            if name == "positive" {
                assert!(result.status.success(), "{error}");
                assert!(String::from_utf8_lossy(&result.stdout).contains("grouped rows passed"));
            } else {
                assert!(
                    !result.status.success() && error.contains("Precondition failed"),
                    "{name}: {error}"
                );
            }
        }
    }
}

#[test]
fn arrangement_options_apply_to_the_navigation_item_and_its_own_scrollers() {
    let root = repo_root();
    let source = root.join("apple/swift/ArrangementBar.swift");
    let probe = root.join("apple/tool/tests/navigation/ArrangementChecks.swift");
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("arrangement");
    compile_swift(&[&source, &probe], &[], &bin);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let result = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success(), "{result:?}");
    if stdout.contains("Requires iOS 27.1") {
        eprintln!("arrangement controllers require iOS 27.1");
        return;
    }
    assert!(stdout.contains("Arrangement settings passed"), "{result:?}");
    let text = fs::read_to_string(source).unwrap();
    let seed = tmp.path().join("ArrangementBar.swift");
    for (from, to, failure) in [
        (
            "prefersLargeTitles = true",
            "prefersLargeTitles = false",
            "large title",
        ),
        (
            "minimizationBehavior = .onScrollDown",
            "minimizationBehavior = .never",
            "minimization",
        ),
        (
            "safeAreaAdjustment = .disabled",
            "safeAreaAdjustment = .automatic",
            "safe area",
        ),
        ("scroll = secondary", "scroll = primary", "secondary scroll"),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        fs::write(&seed, text.replace(from, to)).unwrap();
        let mutant = tmp.path().join("mutant");
        compile_swift(&[&seed, &probe], &[], &mutant);
        let result = run_on_sim(&sim, &mutant);
        assert!(
            !result.status.success() && String::from_utf8_lossy(&result.stderr).contains(failure),
            "{from}: {result:?}"
        );
    }
}

#[test]
fn pad_accessory_follows_return_hint_and_one_time_code_on_reused_fields() {
    let root = repo_root();
    let source = fs::read_to_string(root.join("apple/swift/FieldSubmit.swift")).unwrap();
    let start = source.find("  func updateFieldAccessory(").unwrap();
    let end = start + source[start..].find("\n  }").unwrap() + 4;
    let tmp = tempfile::tempdir().unwrap();
    let method = tmp.path().join("Accessory.swift");
    fs::write(
        &method,
        format!(
            "import UIKit\nextension SessionView {{\n{}\n}}\n",
            &source[start..end]
        ),
    )
    .unwrap();
    let title = root.join("apple/swift/FieldNext.swift");
    let probe = root.join("apple/tool/tests/fields/PadAccessory.swift");
    let bin = tmp.path().join("pad-accessory");
    compile_swift(&[&method, &title, &probe], &[], &bin);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator available");
        return;
    };
    let check = |language: &str, next: &str, expected: &str| {
        let out = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(&bin)
            .args(["-AppleLanguages", language, next])
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains(expected),
            "{language}: {out:?}"
        );
    };
    check("(en)", "Next", "accessory-ok");
    check("(fr-CA)", "Suivant", "accessory-ok");
    let original = fs::read_to_string(&method).unwrap();
    for (from, to, failure) in [
        (
            "field.textContentType != .oneTimeCode, ",
            "",
            "unexpected OTP toolbar",
        ),
        (
            "field.returnKeyType == .next",
            "false",
            "missing localized Next",
        ),
        ("item.title != title", "false", "missing focused Done"),
    ] {
        let seeded = original.replace(from, to);
        assert_ne!(original, seeded);
        fs::write(&method, seeded).unwrap();
        compile_swift(&[&method, &title, &probe], &[], &bin);
        check("(fr)", "Suivant", failure);
    }
}
