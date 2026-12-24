//! Seeded defect witness for `outside-process-assistive-tree-android` (`LLP 1207` D7,
//! `LLP 1209.005` D1/D2): builds a real Android hybrid ARM64 APK, installs and launches it on an
//! attached Android emulator, reads the outside-process accessibility hierarchy via
//! `uiautomator dump` and real outside-process `AccessibilityEvent`s via `uiautomator events`,
//! drives real taps on checkbox/switch/disclosure/cover controls at their reported screen bounds,
//! and refuses seeded outside-process tree and event regressions.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const PKG: &str = "org.exact.axprobe";
const DUMP_PATH: &str = "/sdcard/exact-ax-probe.xml";

const AX_PROBE_APP: &str = r##"
component App:
  state agreed = false
  state muted = true
  state covered = false
  state fieldText = "Hidden field value"
  state visibleDraft = "Draft"
  state fieldInvalid = false
  state expanded = false
  state pct = 42
  state liveMsg = "Live banner"
  state emptyAlert = ""
  state presses = 0
  action increment(e: MouseEvent):
    if e.detail > 0:
      presses = presses + 1
  action onField(v: string):
    fieldText = v
  action onVisibleField(v: string):
    visibleDraft = v
  action toggleAgree:
    agreed = !agreed
  action toggleMute:
    muted = !muted
  action triggerWave3:
    expanded = !expanded
    fieldInvalid = true
    pct = 75
    liveMsg = "Status synced."
  action openCover:
    covered = true
  view:
    column width="100%" height="100%" background-color="#f8fafc" padding=16 gap=6:
      text "Accessibility Probe" role="heading" aria-level=1 font-size=18 testId="hdr"
      button role="checkbox" aria-checked=agreed aria-label="Accept terms" press=toggleAgree width=240 height=40 background-color="#e2e8f0" testId="chk-agree":
        text "Agree"
      button role="switch" aria-checked=muted press=toggleMute width=240 height=40 background-color="#e2e8f0" testId="sw-mute":
        text "Mute"
      text "Hidden secret" aria-hidden=true testId="hidden-secret"
      input value=fieldText input=onField aria-hidden=true width=240 height=32 testId="hidden-field"
      input value=visibleDraft input=onVisibleField aria-invalid=fieldInvalid aria-label="Draft field" width=240 height=32 testId="vis-field"
      text emptyAlert role="alert" testId="empty-alert"
      column aria-live="polite" testId="live-box":
        text liveMsg
        text "Muted note" aria-live="off"
      column role="menu" aria-label="Actions":
        button role="menuitem" press=toggleAgree width=240 height=32:
          text "Menu action"
      progress value=pct max=100 width=240 height=12 testId="prog-det"
      button aria-expanded=expanded press=triggerWave3 width=240 height=40 background-color="#dbeafe" testId="disc-btn":
        text "Details"
      button press=openCover width=240 height=40 background-color="#cbd5e1" testId="open-cover":
        text "Open Cover"
      text width=116 font-size=18:
        text "Read "
        text role="button" press=increment testId="inline":
          text "these "
          text "words" font-weight=600
        text " now"
      text testId="links":
        text (presses == 0 ? "Before pressing, see " : `Press ${presses}. See `)
        text "the guide" href="https://example.com/" testId="guide"
      if covered:
        column position="absolute" inset=0 background-color="#0f172a" padding=32 testId="cover-panel":
          text "Cover Active" font-size=24 color="#f8fafc" testId="cover-label"
"##;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn adb(serial: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new("adb")
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .expect("invoke adb");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn pick_available_device() -> String {
    if let Ok(serial) = std::env::var("EXACT_ANDROID_SERIAL") {
        let trimmed = serial.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let out = Command::new("adb")
        .arg("devices")
        .output()
        .expect("run adb devices");
    assert!(
        out.status.success(),
        "adb devices failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut online: Vec<String> = Vec::new();
    for line in stdout.lines().skip(1) {
        let mut parts = line.split_whitespace();
        if let (Some(serial), Some("device")) = (parts.next(), parts.next()) {
            online.push(serial.to_owned());
        }
    }
    if online.is_empty() {
        eprintln!(
            "Android emulator unavailable (exit 77): no online device in `adb devices`:\n{stdout}"
        );
        std::process::exit(77);
    }
    for serial in &online {
        let (ok, dump, _) = adb(serial, &["shell", "dumpsys", "accessibility"]);
        if ok && !dump.contains("Ui Automation[") {
            return serial.clone();
        }
    }
    eprintln!(
        "Android emulator unavailable (exit 77): every online device ({online:?}) holds a foreign UiAutomation connection"
    );
    std::process::exit(77);
}

struct TempStage(PathBuf);

impl TempStage {
    fn new(prefix: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp stage dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct InstalledApk {
    serial: String,
    pkg: String,
}

impl Drop for InstalledApk {
    fn drop(&mut self) {
        let _ = adb(&self.serial, &["shell", "am", "force-stop", &self.pkg]);
        let _ = adb(&self.serial, &["shell", "rm", "-f", DUMP_PATH]);
        let _ = adb(&self.serial, &["uninstall", &self.pkg]);
    }
}

#[derive(Clone, Debug)]
struct AxNode {
    resource_id: String,
    class: String,
    text: String,
    content_desc: String,
    checkable: bool,
    checked: bool,
    enabled: bool,
    clickable: bool,
    bounds: Option<(i32, i32, i32, i32)>,
    parent_resource_id: String,
    parent_class: String,
    parent_content_desc: String,
}

impl AxNode {
    fn center(&self) -> (i32, i32) {
        let (l, t, r, b) = self.bounds.expect("node bounds");
        ((l + r) / 2, (t + b) / 2)
    }
}

fn parse_bounds(raw: &str) -> Option<(i32, i32, i32, i32)> {
    let inner = raw.strip_prefix('[')?.strip_suffix(']')?;
    let (lt, rb) = inner.split_once("][")?;
    let (l, t) = lt.split_once(',')?;
    let (r, b) = rb.split_once(',')?;
    Some((
        l.parse().ok()?,
        t.parse().ok()?,
        r.parse().ok()?,
        b.parse().ok()?,
    ))
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut in_quotes = false;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b'>' if !in_quotes => return Some(idx),
            _ => {}
        }
    }
    None
}

fn parse_uiautomator_xml(xml: &str) -> Vec<AxNode> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, String, String)> = Vec::new();
    let mut rest = xml;
    while let Some(open_pos) = rest.find('<') {
        rest = &rest[open_pos + 1..];
        let Some(end) = find_tag_end(rest) else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with("/node") {
            stack.pop();
            continue;
        }
        let Some(attrs_raw) = tag.strip_prefix("node ") else {
            continue;
        };
        let self_closing = attrs_raw.ends_with('/');
        let attrs_str = attrs_raw.strip_suffix('/').unwrap_or(attrs_raw);
        let mut attrs: BTreeMap<&str, String> = BTreeMap::new();
        let mut s = attrs_str;
        while let Some(eq) = s.find("=\"") {
            let key = s[..eq].trim();
            let after_eq = &s[eq + 2..];
            let Some(close) = after_eq.find('"') else {
                break;
            };
            let val = after_eq[..close]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'");
            attrs.insert(key, val);
            s = &after_eq[close + 1..];
        }
        let get = |k: &str| attrs.get(k).cloned().unwrap_or_default();
        let own_pkg = get("package") == PKG;
        let (p_id, p_cls, p_desc) = stack.last().cloned().unwrap_or_default();
        let resource_id = if own_pkg {
            get("resource-id")
        } else {
            String::new()
        };
        let class = if own_pkg { get("class") } else { String::new() };
        let content_desc = if own_pkg {
            get("content-desc")
        } else {
            String::new()
        };
        if own_pkg {
            out.push(AxNode {
                resource_id: resource_id.clone(),
                class: class.clone(),
                text: get("text"),
                content_desc: content_desc.clone(),
                checkable: get("checkable") == "true",
                checked: get("checked") == "true",
                enabled: get("enabled") == "true",
                clickable: get("clickable") == "true",
                bounds: parse_bounds(&get("bounds")),
                parent_resource_id: p_id,
                parent_class: p_cls,
                parent_content_desc: p_desc,
            });
        }
        if !self_closing {
            stack.push((resource_id, class, content_desc));
        }
    }
    out
}

fn dump_outside_process_tree(serial: &str) -> Vec<AxNode> {
    let (ok, stdout, stderr) = adb(serial, &["shell", "uiautomator", "dump", DUMP_PATH]);
    assert!(
        ok,
        "uiautomator dump failed on {serial}: stdout={stdout:?} stderr={stderr:?}"
    );
    let (cat_ok, xml, cat_err) = adb(serial, &["shell", "cat", DUMP_PATH]);
    assert!(cat_ok, "cat {DUMP_PATH} failed: {cat_err}");
    parse_uiautomator_xml(&xml)
}

fn wait_for_tree<F>(serial: &str, timeout: Duration, label: &str, pred: F) -> Vec<AxNode>
where
    F: Fn(&[AxNode]) -> bool,
{
    let deadline = Instant::now() + timeout;
    let mut last = Vec::new();
    while Instant::now() < deadline {
        let nodes = dump_outside_process_tree(serial);
        if pred(&nodes) {
            return nodes;
        }
        last = nodes;
        thread::sleep(Duration::from_millis(250));
    }
    panic!(
        "timed out waiting for outside-process accessibility state ({label}); last nodes: {last:#?}"
    );
}

fn by_id<'a>(nodes: &'a [AxNode], short_id: &str) -> Option<&'a AxNode> {
    let full = format!("{PKG}:id/{short_id}");
    nodes.iter().find(|n| n.resource_id == full)
}

struct ChildKillGuard(Option<Child>);

impl ChildKillGuard {
    fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

fn has_pkg_content_event(lines: &[String], needle: &str) -> bool {
    lines.iter().any(|line| {
        filter_pkg_event_line(line, PKG).is_some()
            && line.contains("EventType: TYPE_WINDOW_CONTENT_CHANGED")
            && line.contains(needle)
    })
}

fn required_event_checks(api_level: u32) -> Vec<(&'static str, &'static str)> {
    let mut checks = vec![("Status synced.", "live-region announcement")];
    if api_level >= 36 {
        checks.push((
            "CONTENT_CHANGE_TYPE_EXPANDED",
            "CONTENT_CHANGE_TYPE_EXPANDED",
        ));
    }
    if api_level >= 34 {
        checks.push((
            "CONTENT_CHANGE_TYPE_CONTENT_INVALID",
            "CONTENT_CHANGE_TYPE_CONTENT_INVALID",
        ));
    }
    if api_level >= 30 {
        checks.push((
            "CONTENT_CHANGE_TYPE_STATE_DESCRIPTION",
            "CONTENT_CHANGE_TYPE_STATE_DESCRIPTION",
        ));
    }
    checks
}

fn filter_pkg_event_line<'a>(line: &'a str, package: &str) -> Option<&'a str> {
    // Require a top-level structured `EventType:` line and match its `PackageName:` header field
    // strictly before free-form `Text:` or `ContentDescription:` fields so multiline continuation
    // lines and foreign payloads naming `package` are never retained.
    let event_pos = line.find("EventType:")?;
    let header_end = ["Text:", "ContentDescription:"]
        .iter()
        .filter_map(|marker| line.find(marker))
        .min()
        .unwrap_or(line.len());
    if event_pos >= header_end {
        return None;
    }
    let header = &line[event_pos..header_end];
    let after = header.split_once("PackageName:")?.1;
    let field = after.split(';').next()?.trim();
    if field == package {
        Some(line)
    } else {
        None
    }
}

fn capture_events_during_tap(serial: &str, api_level: u32, x: i32, y: i32) -> String {
    let mut child = Command::new("adb")
        .args(["-s", serial, "shell", "uiautomator", "events"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn uiautomator events");
    let stdout = child.stdout.take().expect("uiautomator events stdout");
    let mut guard = ChildKillGuard(Some(child));

    let (tx, rx) = mpsc::channel::<String>();
    let reader_handle = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let captured = std::mem::take(&mut line);
            if filter_pkg_event_line(&captured, PKG).is_some() && tx.send(captured).is_err() {
                break;
            }
        }
    });

    // Wait for UiAutomation service connection to register before tapping.
    let connect_deadline = Instant::now() + Duration::from_secs(4);
    let mut connected = false;
    while Instant::now() < connect_deadline {
        let (ok, dump, _) = adb(serial, &["shell", "dumpsys", "accessibility"]);
        if ok && dump.contains("Ui Automation[") {
            connected = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        connected,
        "uiautomator events did not attach UiAutomation service on {serial} within 4s"
    );

    let (tap_ok, _, tap_err) = adb(
        serial,
        &["shell", "input", "tap", &x.to_string(), &y.to_string()],
    );
    assert!(tap_ok, "tap during uiautomator events failed: {tap_err}");

    let required = required_event_checks(api_level);

    let mut lines = Vec::new();
    let collect_deadline = Instant::now() + Duration::from_secs(4);
    let mut drain_until: Option<Instant> = None;
    while Instant::now() < collect_deadline {
        let stop_at = drain_until.map_or(collect_deadline, |d| d.min(collect_deadline));
        let now = Instant::now();
        if now >= stop_at {
            break;
        }
        let rem = stop_at.saturating_duration_since(now);
        match rx.recv_timeout(rem.min(Duration::from_millis(100))) {
            Ok(line) => {
                lines.push(line);
                if drain_until.is_none()
                    && required
                        .iter()
                        .all(|(need, _)| has_pkg_content_event(&lines, need))
                {
                    // Drain past the 350 ms live-region cadence window to catch duplicate or
                    // trailing leaked announcements (for example from a nested aria-live="off").
                    drain_until = Some(Instant::now() + Duration::from_millis(450));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    guard.kill_and_wait();
    let _ = reader_handle.join();

    // Wait for AccessibilityManagerService to detach UiAutomation cleanly before next dump.
    let detach_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < detach_deadline {
        let (ok, dump, _) = adb(serial, &["shell", "dumpsys", "accessibility"]);
        if ok && !dump.contains("Ui Automation[") {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    lines.concat()
}

#[derive(Clone)]
struct TreeJourney {
    initial: Vec<AxNode>,
    after_agree: Vec<AxNode>,
    after_mute: Vec<AxNode>,
    after_wave3: Vec<AxNode>,
    after_cover: Vec<AxNode>,
    wave3_events: String,
    api_level: u32,
}

fn verify_outside_process_journey(j: &TreeJourney) -> Result<(), String> {
    let hdr = by_id(&j.initial, "hdr").ok_or_else(|| {
        "missing heading node in initial outside-process accessibility tree".to_owned()
    })?;
    if hdr.text != "Accessibility Probe" {
        return Err(format!("heading text mismatch: {:?}", hdr.text));
    }
    if by_id(&j.initial, "hidden-secret").is_some()
        || j.initial.iter().any(|n| n.text.contains("Hidden secret"))
    {
        return Err("aria-hidden node leaked into outside-process accessibility tree".into());
    }
    if by_id(&j.initial, "hidden-field").is_some()
        || j.initial
            .iter()
            .any(|n| n.text.contains("Hidden field value"))
    {
        return Err("aria-hidden EditText leaked into outside-process accessibility tree".into());
    }
    if let Some(empty_alert) = by_id(&j.initial, "empty-alert") {
        if !empty_alert.content_desc.is_empty() {
            return Err(format!(
                "empty-alert leaked testId into content-desc: {empty_alert:?}"
            ));
        }
    }
    let live_box = by_id(&j.initial, "live-box")
        .ok_or_else(|| "missing live-box container in initial outside-process tree".to_owned())?;
    if !live_box.text.is_empty() || !live_box.content_desc.is_empty() {
        return Err(format!(
            "live-box container duplicated text or leaked testId into content-desc: {live_box:?}"
        ));
    }
    let live_banner = j
        .initial
        .iter()
        .find(|n| n.text == "Live banner")
        .ok_or_else(|| "missing Live banner child text inside live-box".to_owned())?;
    if live_banner.parent_resource_id != format!("{PKG}:id/live-box") {
        return Err(format!(
            "Live banner missing virtual parent live-box: {live_banner:?}"
        ));
    }
    if !j
        .initial
        .iter()
        .any(|n| n.class == "android.widget.ListView" && n.content_desc == "Actions")
    {
        return Err("missing role=menu ListView container in outside-process tree".into());
    }
    let menu_item = j
        .initial
        .iter()
        .find(|n| n.text == "Menu action")
        .ok_or_else(|| "missing Menu action inside role=menu".to_owned())?;
    if menu_item.parent_class != "android.widget.ListView"
        || menu_item.parent_content_desc != "Actions"
    {
        return Err(format!(
            "Menu action missing virtual parent role=menu ListView: {menu_item:?}"
        ));
    }
    let prog = by_id(&j.initial, "prog-det")
        .ok_or_else(|| "missing prog-det ProgressBar in initial outside-process tree".to_owned())?;
    if prog.class != "android.widget.ProgressBar" {
        return Err(format!("prog-det class mismatch: {prog:?}"));
    }
    let chk0 = by_id(&j.initial, "chk-agree")
        .ok_or_else(|| "missing chk-agree in initial outside-process tree".to_owned())?;
    if chk0.class != "android.widget.CheckBox"
        || chk0.content_desc != "Accept terms"
        || !chk0.checkable
        || chk0.checked
        || !chk0.enabled
    {
        return Err(format!("initial CheckBox semantics wrong: {chk0:?}"));
    }
    let sw0 = by_id(&j.initial, "sw-mute")
        .ok_or_else(|| "missing sw-mute in initial outside-process tree".to_owned())?;
    if sw0.class != "android.widget.Switch" || !sw0.checkable || !sw0.checked {
        return Err(format!("initial Switch semantics wrong: {sw0:?}"));
    }

    let chk1 = by_id(&j.after_agree, "chk-agree")
        .ok_or_else(|| "missing chk-agree after tap".to_owned())?;
    if !chk1.checked {
        return Err(
            "toggled CheckBox did not report checked=true in outside-process accessibility tree"
                .into(),
        );
    }

    let sw1 =
        by_id(&j.after_mute, "sw-mute").ok_or_else(|| "missing sw-mute after tap".to_owned())?;
    if sw1.checked {
        return Err(
            "toggled Switch did not report checked=false in outside-process accessibility tree"
                .into(),
        );
    }

    if !j.after_wave3.iter().any(|n| n.text == "Status synced.") {
        return Err("live-box did not update to Status synced. after triggerWave3".into());
    }
    let event_lines: Vec<String> = j.wave3_events.lines().map(str::to_owned).collect();
    let live_events: Vec<&String> = event_lines
        .iter()
        .filter(|line| {
            filter_pkg_event_line(line, PKG).is_some()
                && line.contains("EventType: TYPE_WINDOW_CONTENT_CHANGED")
                && line.contains("Status synced.")
        })
        .collect();
    if live_events.is_empty() {
        return Err(format!(
            "outside-process accessibility events missed live-region announcement Status synced.; log:\n{}",
            j.wave3_events
        ));
    }
    if live_events.len() != 1 {
        return Err(format!(
            "expected exactly 1 live-region announcement for Status synced., got {}: {live_events:?}",
            live_events.len()
        ));
    }
    if let Some(leaked) = event_lines.iter().find(|line| {
        filter_pkg_event_line(line, PKG).is_some()
            && line.contains("EventType: TYPE_WINDOW_CONTENT_CHANGED")
            && line.contains("Muted note")
    }) {
        return Err(format!(
            "scoped live-region announcement leaked aria-live=\"off\" child Muted note: {leaked}"
        ));
    }
    for (needle, label) in required_event_checks(j.api_level) {
        if needle == "Status synced." {
            continue;
        }
        if !has_pkg_content_event(&event_lines, needle) {
            return Err(format!(
                "outside-process accessibility events missed {label}; log:\n{}",
                j.wave3_events
            ));
        }
    }

    let cover = by_id(&j.after_cover, "cover-label")
        .ok_or_else(|| "missing cover-label after opening opaque cover".to_owned())?;
    if cover.text != "Cover Active" {
        return Err(format!("cover label text mismatch: {:?}", cover.text));
    }
    for hidden_id in ["chk-agree", "sw-mute", "open-cover"] {
        if let Some(leaked) = by_id(&j.after_cover, hidden_id) {
            return Err(format!(
                "covered control remained exposed in outside-process accessibility tree: {}",
                leaked.resource_id
            ));
        }
    }
    Ok(())
}

fn check_inline_controls(serial: &str, nodes: &[AxNode]) {
    for (id, label) in [("inline", "these words"), ("guide", "the guide")] {
        let action = by_id(nodes, id).unwrap_or_else(|| panic!("missing inline control {id}"));
        assert_eq!(action.text, label);
        assert!(action.clickable && action.enabled, "{action:?}");
    }
    let (l, t, r, b) = by_id(nodes, "inline").unwrap().bounds.unwrap();
    let dx = (r - l) / 4;
    let dy = (b - t) / 4;
    // The first line starts with "Read" and ends with "these". The second starts with "words".
    let tap = |x: i32, y: i32| {
        let (ok, _, err) = adb(
            serial,
            &["shell", "input", "tap", &x.to_string(), &y.to_string()],
        );
        assert!(ok, "tap at {x},{y} failed: {err}");
    };
    tap(l + dx, t + dy);
    tap(r - dx, t + dy);
    let moved = wait_for_tree(
        serial,
        Duration::from_secs(10),
        "only the first line of the button fired",
        |nodes| by_id(nodes, "links").is_some_and(|n| n.text == "Press 1. See the guide"),
    );
    let guide_left = |tree: &[AxNode]| by_id(tree, "guide").unwrap().bounds.unwrap().0;
    assert!(
        guide_left(&moved) < guide_left(nodes),
        "link stayed at its old position"
    );
    tap(l + dx, b - dy);
    wait_for_tree(
        serial,
        Duration::from_secs(10),
        "second line of the button",
        |nodes| by_id(nodes, "links").is_some_and(|n| n.text == "Press 2. See the guide"),
    );
}

fn build_probe_apk(root: &Path, stage: &Path) -> PathBuf {
    let app_dir = stage.join("ax-probe-app");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(app_dir.join("app.contract"), AX_PROBE_APP).unwrap();
    fs::write(
        app_dir.join("app.json"),
        format!(r#"{{"name":"AxProbe","app":{{"name":"AxProbe","id":"{PKG}"}}}}"#),
    )
    .unwrap();
    let apk_path = stage.join("ax-probe.apk");
    let status = Command::new(root.join("android/hybrid/build.sh"))
        .arg(&app_dir)
        .args(["--out"])
        .arg(&apk_path)
        .args(["--pkg", PKG, "--name", "AxProbe", "--profile", "release"])
        .current_dir(root)
        .status()
        .expect("run android/hybrid/build.sh");
    assert!(status.success(), "android/hybrid/build.sh failed: {status}");
    apk_path
}

#[test]
#[ignore = "builds and drives an Android hybrid APK on an attached Android emulator and reads its outside-process accessibility tree and events"]
fn android_outside_process_assistive_tree_and_seeded_regressions() {
    let serial = pick_available_device();
    let (sdk_ok, sdk_out, sdk_err) = adb(&serial, &["shell", "getprop", "ro.build.version.sdk"]);
    assert!(
        sdk_ok,
        "failed to query ro.build.version.sdk on {serial}: {sdk_err}"
    );
    let api_level: u32 = sdk_out.trim().parse().unwrap_or_else(|e| {
        panic!(
            "invalid ro.build.version.sdk {:?} on {serial}: {e}",
            sdk_out
        )
    });
    let root = repo_root();
    let stage = TempStage::new("exact-ax-probe");
    let apk_path = build_probe_apk(&root, stage.path());

    let _cleanup = InstalledApk {
        serial: serial.clone(),
        pkg: PKG.to_owned(),
    };
    let (ok, out, err) = adb(&serial, &["install", "-r", apk_path.to_str().unwrap()]);
    assert!(ok, "adb install failed: stdout={out} stderr={err}");

    let _ = adb(&serial, &["shell", "input", "keyevent", "KEYCODE_WAKEUP"]);
    let _ = adb(&serial, &["shell", "wm", "dismiss-keyguard"]);
    let component = format!("{PKG}/exact.android.ExactActivity");
    let (start_ok, start_out, start_err) =
        adb(&serial, &["shell", "am", "start", "-W", "-n", &component]);
    assert!(
        start_ok,
        "am start failed: stdout={start_out} stderr={start_err}"
    );

    let initial = wait_for_tree(
        &serial,
        Duration::from_secs(20),
        "initial controls",
        |nodes| {
            by_id(nodes, "chk-agree").is_some()
                && by_id(nodes, "sw-mute").is_some()
                && by_id(nodes, "disc-btn").is_some()
                && by_id(nodes, "open-cover").is_some()
        },
    );

    check_inline_controls(&serial, &initial);

    // Tap chk-agree at the exact screen bounds published in the outside-process accessibility tree.
    let (ax, ay) = by_id(&initial, "chk-agree").unwrap().center();
    let (tap_ok, _, tap_err) = adb(
        &serial,
        &["shell", "input", "tap", &ax.to_string(), &ay.to_string()],
    );
    assert!(tap_ok, "tap chk-agree failed: {tap_err}");
    let after_agree = wait_for_tree(
        &serial,
        Duration::from_secs(10),
        "chk-agree checked",
        |nodes| by_id(nodes, "chk-agree").is_some_and(|n| n.checked),
    );

    // Tap sw-mute to flip checked=true -> false.
    let (mx, my) = by_id(&after_agree, "sw-mute").unwrap().center();
    let (tap_ok, _, tap_err) = adb(
        &serial,
        &["shell", "input", "tap", &mx.to_string(), &my.to_string()],
    );
    assert!(tap_ok, "tap sw-mute failed: {tap_err}");
    let after_mute = wait_for_tree(
        &serial,
        Duration::from_secs(10),
        "sw-mute unchecked",
        |nodes| by_id(nodes, "sw-mute").is_some_and(|n| !n.checked),
    );

    // Tap disc-btn while streaming real outside-process AccessibilityEvents via uiautomator events.
    let (dx, dy) = by_id(&after_mute, "disc-btn").unwrap().center();
    let wave3_events = capture_events_during_tap(&serial, api_level, dx, dy);
    let after_wave3 = wait_for_tree(
        &serial,
        Duration::from_secs(10),
        "wave3 live update",
        |nodes| nodes.iter().any(|n| n.text == "Status synced."),
    );

    // Tap open-cover to mount an opaque full-screen cover panel hiding the controls beneath it.
    let (cx, cy) = by_id(&after_wave3, "open-cover").unwrap().center();
    let (tap_ok, _, tap_err) = adb(
        &serial,
        &["shell", "input", "tap", &cx.to_string(), &cy.to_string()],
    );
    assert!(tap_ok, "tap open-cover failed: {tap_err}");
    let after_cover = wait_for_tree(&serial, Duration::from_secs(10), "cover active", |nodes| {
        by_id(nodes, "cover-label").is_some_and(|n| n.text == "Cover Active")
    });

    let journey = TreeJourney {
        initial,
        after_agree,
        after_mute,
        after_wave3,
        after_cover,
        wave3_events,
        api_level,
    };
    verify_outside_process_journey(&journey).expect(
        "live Android outside-process accessibility tree and events must match semantics and occlusion",
    );

    // Seed 1: leaking a covered control into the outside-process tree while covered must be refused.
    let mut leaked_cover = journey.clone();
    let leaked_checkbox = by_id(&journey.after_mute, "chk-agree").unwrap().clone();
    leaked_cover.after_cover.push(leaked_checkbox);
    let diagnostic = verify_outside_process_journey(&leaked_cover).unwrap_err();
    assert!(
        diagnostic
            .contains("covered control remained exposed in outside-process accessibility tree"),
        "{diagnostic}"
    );

    // Seed 2: omitting checked=true state transition must be refused.
    let mut dropped_checked = journey.clone();
    for node in &mut dropped_checked.after_agree {
        if node.resource_id == format!("{PKG}:id/chk-agree") {
            node.checked = false;
        }
    }
    let checked_err = verify_outside_process_journey(&dropped_checked).unwrap_err();
    assert!(
        checked_err.contains("toggled CheckBox did not report checked=true"),
        "{checked_err}"
    );

    // Seed 3: leaking an aria-hidden canvas node must be refused.
    let mut leaked_hidden = journey.clone();
    leaked_hidden.initial.push(AxNode {
        resource_id: format!("{PKG}:id/hidden-secret"),
        class: "android.widget.TextView".into(),
        text: "Hidden secret".into(),
        content_desc: String::new(),
        clickable: false,
        checkable: false,
        checked: false,
        enabled: true,
        bounds: Some((0, 0, 100, 40)),
        parent_resource_id: String::new(),
        parent_class: String::new(),
        parent_content_desc: String::new(),
    });
    let hidden_err = verify_outside_process_journey(&leaked_hidden).unwrap_err();
    assert!(
        hidden_err.contains("aria-hidden node leaked into outside-process accessibility tree"),
        "{hidden_err}"
    );

    // Seed 4: leaking raw testId into content-desc on a live container or empty alert must be refused.
    let mut leaked_live_desc = journey.clone();
    for node in &mut leaked_live_desc.initial {
        if node.resource_id == format!("{PKG}:id/live-box") {
            node.content_desc = "live-box".into();
        }
    }
    let live_err = verify_outside_process_journey(&leaked_live_desc).unwrap_err();
    assert!(live_err.contains("live-box container"), "{live_err}");

    // Seed 5: leaking an aria-hidden EditText must be refused.
    let mut leaked_field = journey.clone();
    leaked_field.initial.push(AxNode {
        resource_id: format!("{PKG}:id/hidden-field"),
        class: "android.widget.EditText".into(),
        text: "Hidden field value".into(),
        content_desc: String::new(),
        clickable: false,
        checkable: false,
        checked: false,
        enabled: true,
        bounds: Some((0, 0, 200, 32)),
        parent_resource_id: String::new(),
        parent_class: String::new(),
        parent_content_desc: String::new(),
    });
    let field_err = verify_outside_process_journey(&leaked_field).unwrap_err();
    assert!(field_err.contains("aria-hidden EditText"), "{field_err}");

    // Seed 6: breaking virtual parent linkage for Menu action must be refused.
    let mut broken_parent = journey.clone();
    for node in &mut broken_parent.initial {
        if node.text == "Menu action" {
            node.parent_class = "android.widget.FrameLayout".into();
        }
    }
    let parent_err = verify_outside_process_journey(&broken_parent).unwrap_err();
    assert!(parent_err.contains("virtual parent"), "{parent_err}");

    // Seed 7: omitting live-region announcement or API-applicable Wave 3 state change events must be refused.
    for (needle, expected_err) in required_event_checks(journey.api_level) {
        let mut stripped = journey.clone();
        stripped.wave3_events = stripped.wave3_events.replace(needle, "REDACTED");
        let err = verify_outside_process_journey(&stripped).unwrap_err();
        assert!(err.contains(expected_err), "seed {needle} produced: {err}");
    }

    // Seed 8: leaking the nested aria-live="off" child (either inline or in a separate event line)
    // and duplicate live-region announcements must all be refused.
    let mut leaked_muted = journey.clone();
    leaked_muted.wave3_events = leaked_muted
        .wave3_events
        .replace("Status synced.", "Status synced. Muted note");
    let muted_err = verify_outside_process_journey(&leaked_muted).unwrap_err();
    assert!(
        muted_err.contains("Muted note"),
        "seed leaked muted child produced: {muted_err}"
    );

    let mut separate_muted = journey.clone();
    separate_muted.wave3_events.push_str(&format!(
        "\nEventType: TYPE_WINDOW_CONTENT_CHANGED; PackageName: {PKG}; Text: [Muted note]\n"
    ));
    let sep_muted_err = verify_outside_process_journey(&separate_muted).unwrap_err();
    assert!(
        sep_muted_err.contains("Muted note"),
        "seed separate muted event produced: {sep_muted_err}"
    );

    let mut dup_live = journey.clone();
    dup_live.wave3_events.push_str(&format!(
        "\nEventType: TYPE_WINDOW_CONTENT_CHANGED; PackageName: {PKG}; Text: [Status synced.]\n"
    ));
    let dup_err = verify_outside_process_journey(&dup_live).unwrap_err();
    assert!(
        dup_err.contains("expected exactly 1 live-region announcement"),
        "seed duplicate live event produced: {dup_err}"
    );

    eprintln!();
    eprintln!("seed refused: android-outside-process-assistive-tree :: {diagnostic}");
}

#[test]
fn event_filter_drops_unrelated_packages_and_sentinels() {
    let foreign = "EventType: TYPE_NOTIFICATION_STATE_CHANGED; PackageName: com.example.chat; Text: [PRIVATE-SENTINEL-991]\n";
    assert!(
        filter_pkg_event_line(foreign, PKG).is_none(),
        "unrelated package event must be filtered before storage or diagnostics"
    );
    let spoofed_text = format!(
        "EventType: TYPE_NOTIFICATION_STATE_CHANGED; PackageName: com.example.chat; Text: [PackageName: {PKG}; PRIVATE-SPOOF-42]\n"
    );
    assert!(
        filter_pkg_event_line(&spoofed_text, PKG).is_none(),
        "foreign event text containing the package marker must be rejected"
    );
    let multiline_continuation = format!("PackageName: {PKG}; PRIVATE-CONTINUATION-7\n");
    assert!(
        filter_pkg_event_line(&multiline_continuation, PKG).is_none(),
        "multiline continuation without EventType header must be rejected"
    );
    let own = format!(
        "EventType: TYPE_WINDOW_CONTENT_CHANGED; PackageName: {PKG}; Text: [Status synced.]\n"
    );
    assert_eq!(filter_pkg_event_line(&own, PKG), Some(own.as_str()));

    let foreign_xml = format!(
        r#"<hierarchy><node package="com.example.chat" text="PRIVATE-XML-SENTINEL" content-desc="Secret" resource-id="com.example.chat:id/msg" class="android.widget.TextView" checkable="false" checked="false" enabled="true" bounds="[0,0][100,40]" /><node package="" text="EMPTY-PKG-SENTINEL" content-desc="" resource-id="" class="android.widget.TextView" checkable="false" checked="false" enabled="true" bounds="[0,0][100,40]" /><node package="{PKG}" text="Own text" content-desc="" resource-id="{PKG}:id/hdr" class="android.widget.TextView" checkable="false" checked="false" enabled="true" bounds="[0,40][100,80]" /></hierarchy>"#
    );
    let nodes = parse_uiautomator_xml(&foreign_xml);
    assert_eq!(
        nodes.len(),
        1,
        "foreign and empty-package XML nodes must be dropped"
    );
    assert_eq!(nodes[0].text, "Own text");
}
