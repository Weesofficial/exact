//! What the uniform renderer draws is where the host's view says things are (LLP 1172.023.007 D16).
mod device;

use device::{adb, pick_available_device, repo_root, InstalledApk, TempStage};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const PKG: &str = "org.exact.uniformprobe";
const DUMP: &str = "/sdcard/exact-uniform-probe.xml";
/// A button that its author did not style, on white.
const FACE: [u8; 3] = [239; 3];
const PURPLE: [u8; 3] = [128, 0, 128];
const GOLD: [u8; 3] = [255, 204, 0];
/// The last row of the list, with a text field in it.
const FIELD: &str = "        row height=40 flex-shrink=0 background-color=\"#ffcc00\":
          input value=\"Ada\" readonly=true width=120 aria-label=\"Name\" color=\"#000000\" \
    background-color=\"#ffcc00\"\n";
/// What the host shows with views beneath the canvas.
const BENEATH: &str =
    "      iframe src=\"data:text/html,<body bgcolor=orange><span>Orange</span>\" \
    title=\"Web\" sandbox=\"\" width=\"100%\" height=100
      tone-box words=\"Teal\" width=\"100%\" height=60\n";
const TAN: [u8; 3] = [180, 140, 100];
/// A page that the renderer draws all of but the words of a text field. Its picture goes and comes back.
const PLAIN: &str = "component App:
  state away = false
  action swap():
    away = !away
  view:
    column width=\"100%\" height=\"100%\" align-items=\"flex-start\" padding-top=200 background-color=\"#800080\":
      text \"Purple\"
      input value=\"Ada\" readonly=true width=120 aria-label=\"Name\" color=\"#ffffff\" \
    background-color=\"transparent\" border=\"none\"
      button press=swap appearance=\"none\" testId=\"swap\":
        text \"Swap\"
      if away:
        text \"Away\"
      else:
        row:
          text \"Tan\"
          image \"assets/tan.png\" height=40 alt=\"\"\n";
/// A list of green rows with gold fields, the text of which changes by itself, but not so often that
/// `uiautomator` gets no answer. That waits until nothing has changed for a second.
fn list() -> String {
    let mut page = String::from(
        "component App:
  state count = 0
  action more():
    count = count + 1
  task counts mount:
    every(3000, more)
  view:
    column width=\"100%\" height=\"100%\" overflow-y=\"auto\" background-color=\"#00ff00\":\n",
    );
    for row in 0..60 {
        page += &format!(
            "      input value=`Row {row} ${{count}}` readonly=true aria-label=\"Row {row}\" width=\"100%\" height=44 \
    margin-bottom=20 flex-shrink=0 color=\"#000000\" background-color=\"#ffcc00\" border=\"none\"\n"
        );
    }
    page
}
/// A view of Android's in the app.
const TONE: [&str; 2] = [
    "module:\n  view tone-box:\n    prop words: string\n",
    r#"package exact.local.tone

import android.widget.LinearLayout
import android.widget.TextView
import exact.android.*

fun exactModule(context: ExactModuleContext): ExactModule = object : ExactModule(context) {
    override val views = mapOf("tone-box" to ExactNativeFactory { module, props, events -> Tone(module, props, events) })
}

private class Tone(module: ExactModule, props: Map<String, String>, events: ExactNativeEvents) : ExactNativeInstance(events) {
    private val words = TextView(module.androidContext)
    override val view = LinearLayout(module.androidContext).apply {
        setBackgroundColor(0xFF008080.toInt())
        addView(words)
    }

    init {
        setProps(props)
    }

    override fun setProps(props: Map<String, String>) {
        words.text = props["words"]
    }
}
"#,
];

/// The left, top, right and bottom of the first element with each of these attributes, once Android's
/// accessibility describes one for all of them.
fn find<const N: usize>(serial: &str, attributes: [&str; N]) -> [[i32; 4]; N] {
    let bounds = |xml: &str, attribute: &str| {
        let node = xml.split("<node ").find(|node| node.contains(attribute))?;
        let bounds = node.split_once("bounds=\"[")?.1.split_once("]\"")?.0;
        let sides = bounds.replace("][", ",");
        let sides: Vec<i32> = sides.split(',').map(|side| side.parse().unwrap()).collect();
        <[i32; 4]>::try_from(sides).ok()
    };
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        adb(serial, &["shell", "uiautomator", "dump", DUMP]);
        let (_, xml, _) = adb(serial, &["shell", "cat", DUMP]);
        let found = attributes.map(|attribute| bounds(&xml, attribute));
        if found.iter().all(Option::is_some) {
            return found.map(Option::unwrap);
        }
        assert!(Instant::now() < end, "{attributes:?} in {xml}");
    }
}

fn tap(serial: &str, id: &str) {
    let [[left, top, right, bottom]] = find(serial, [&format!("{PKG}:id/{id}\"")]);
    let [x, y] = [(left + right) / 2, (top + bottom) / 2].map(|at| at.to_string());
    assert!(
        adb(serial, &["shell", "input", "tap", &x, &y]).0,
        "tap {id}"
    );
}

struct Screen {
    width: usize,
    pixels: Vec<u8>,
}

impl Screen {
    fn take(serial: &str) -> Self {
        let taken = Command::new("adb")
            .args(["-s", serial, "exec-out", "screencap"])
            .output();
        let raw = taken.expect("run adb").stdout;
        let side = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        let (width, height) = (side(0), side(4));
        // Before the pixels is a header of 12 or 16 bytes.
        Self {
            width,
            pixels: raw[raw.len() - width * height * 4..].to_vec(),
        }
    }

    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = (y as usize * self.width + x as usize) * 4;
        self.pixels[at..at + 3].try_into().unwrap()
    }
}

/// The page around each text has its colour, and there is ink where the text is.
fn check<const N: usize>(serial: &str, texts: [(&str, [u8; 3]); N]) {
    let attributes = texts.map(|(words, _)| format!("text=\"{words}\""));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let places = find(serial, attributes.each_ref().map(String::as_str));
        let screen = Screen::take(serial);
        let mut wrong = vec![];
        for ((words, colour), [left, top, right, bottom]) in texts.into_iter().zip(places) {
            let beside = screen.at(right + 8, (top + bottom) / 2);
            if beside != colour {
                wrong.push(format!("beside {words} is {beside:?} and not {colour:?}"));
            }
            let mut inside = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
            if inside.all(|[x, y]| screen.at(x, y) == colour) {
                wrong.push(format!("{words} has no ink"));
            }
        }
        if wrong.is_empty() {
            return;
        }
        assert!(Instant::now() < end, "{wrong:?}");
    }
}

/// The layer of the window system that shows the page as whole frames, once it is another one than `before`.
fn layer(serial: &str, before: &str) -> String {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, layers, _) = adb(serial, &["shell", "dumpsys", "SurfaceFlinger", "--list"]);
        let mut layers = layers.lines().map(str::trim);
        if let Some(now) = layers.find(|it| it.contains("uniform page") && *it != before) {
            return now.to_string();
        }
        assert!(Instant::now() < end, "no whole frames after {before:?}");
    }
}

/// Holds the device at an angle, and in the end has it turn by itself again, if it did.
struct Turned<'a> {
    serial: &'a str,
    before: [String; 2],
}

const ROTATION: [&str; 2] = ["accelerometer_rotation", "user_rotation"];

impl<'a> Turned<'a> {
    fn new(serial: &'a str) -> Self {
        let read = |name| adb(serial, &["shell", "settings", "get", "system", name]).1;
        let before = ROTATION.map(|name| read(name).trim().to_string());
        let turned = Self { serial, before };
        turned.to("0");
        turned
    }

    /// To its upright position, `"0"`, or to a side, `"1"`.
    fn to(&self, angle: &str) {
        self.set(["0", angle]);
    }

    fn set(&self, to: [&str; 2]) {
        for (name, to) in ROTATION.into_iter().zip(to) {
            adb(
                self.serial,
                &["shell", "settings", "put", "system", name, to],
            );
        }
    }
}

impl Drop for Turned<'_> {
    fn drop(&mut self) {
        self.set(self.before.each_ref().map(String::as_str));
    }
}

/// Builds the app, has the device show it, and removes it at the end.
fn open<'a>(serial: &'a str, app: &Path) -> InstalledApk<'a> {
    let (root, apk) = (repo_root(), app.with_extension("apk"));
    let build = Command::new(root.join("android/hybrid/build.sh"))
        .arg(app)
        .arg("--out")
        .arg(&apk)
        .args(["--pkg", PKG, "--name", "Uniform", "--profile", "release"])
        .current_dir(&root)
        .status();
    assert!(build.unwrap().success());
    let installed = InstalledApk {
        serial,
        pkg: PKG,
        dump: Some(DUMP),
    };
    let (done, out, why) = adb(serial, &["install", "-r", apk.to_str().unwrap()]);
    assert!(done, "{out}{why}");
    let activity = format!("{PKG}/exact.android.ExactActivity");
    assert!(adb(serial, &["shell", "am", "start", "-W", "-n", &activity]).0);
    installed
}

#[test]
#[ignore = "builds an APK and drives it on an Android emulator"]
fn the_drawing_is_where_the_host_says() {
    let (serial, root) = (pick_available_device(), repo_root());
    let serial = serial.as_str();
    let stage = TempStage::new("exact-uniform");
    let app = stage.path().join("app");
    let tone = app.join("modules/tone");
    fs::create_dir_all(app.join("assets/fonts")).unwrap();
    fs::create_dir_all(tone.join("android")).unwrap();
    fs::write(tone.join("module.contract"), TONE[0]).unwrap();
    fs::write(tone.join("android/Tone.kt"), TONE[1]).unwrap();
    let shared = root.join("apple/tool/tests/uniform/app.contract");
    // The page that opens is the last of the file. It has a web page and a native view too, beneath the canvas.
    let page = fs::read_to_string(shared).unwrap() + BENEATH;
    let blue = "          text \"Blue\"\n";
    assert_eq!(page.matches(blue).count(), 1);
    let page = page.replace(blue, &format!("{blue}{FIELD}"));
    // One text is in a font of the app.
    let font = root.join("uniform/text/fonts/InterVariable.ttf");
    fs::copy(font, app.join("assets/fonts/Own.ttf")).unwrap();
    let own = page.replace(
        "text \"Purple\"",
        "text \"Purple\" font-family=\"Own, serif\"",
    );
    assert_ne!(own, page);
    let page = format!(
        "use tone-box from \"local/tone\"\nfont \"Own\" = \"assets/fonts/Own.ttf\"\n\n{own}"
    );
    fs::write(app.join("app.contract"), page).unwrap();
    let manifest = format!(
        r#"{{"name":"Uniform","app":{{"name":"Uniform","id":"{PKG}"}},"renderer":"uniform","packages":["local/tone"]}}"#
    );
    fs::write(app.join("app.json"), manifest).unwrap();
    let opened = open(serial, &app);

    let yellow = ("Yellow", [255, 255, 0]);
    let first = [
        ("Red", [255, 0, 0]),
        ("Green", [0, 255, 0]),
        yellow,
        ("Purple", PURPLE),
    ];
    check(serial, first);

    // A finger pulls the list past its start and holds it. Android stretches its rows.
    let [[_, top, ..], [_, below, ..]] = find(serial, ["text=\"Red\"", "text=\"Green\""]);
    let row = below - top;
    let ends = |screen: &Screen| {
        let x = screen.width as i32 * 9 / 10;
        (top..).find(|y| screen.at(x, *y) != [255, 0, 0]).unwrap() - top
    };
    // At some densities a row ends within a pixel.
    let is_whole = || (ends(&Screen::take(serial)) - row).abs() <= 1;
    assert!(is_whole());
    // What is over the list is not here.
    let x = Screen::take(serial).width / 10;
    let touch = |does: &str, y: i32| format!("input motionevent {does} {x} {}", top + y);
    let mut pull = vec![touch("DOWN", row / 2)];
    pull.extend((1..=10).map(|step| touch("MOVE", row / 2 + step * row / 2)));
    // One command, because a finger that rests before it moves can mean something else.
    assert!(adb(serial, &["shell", &pull.join(";")]).0);
    let stretched = ends(&Screen::take(serial));
    assert!(stretched > row + 2, "{stretched} and {row}");
    assert!(adb(serial, &["shell", &touch("UP", row / 2 + 5 * row)]).0);
    let end = Instant::now() + Duration::from_secs(5);
    while !is_whole() {
        assert!(Instant::now() < end, "it stays stretched");
    }

    // The list goes to its end, under what is over it.
    let [x, y, ..] = find(serial, ["text=\"Green\""])[0].map(|at| at.to_string());
    let up = (y.parse::<i32>().unwrap() - 300).to_string();
    for _ in 0..2 {
        adb(serial, &["shell", "input", "swipe", &x, &y, &x, &up, "300"]);
    }
    let ada = ("Ada", GOLD);
    let moved = [("Blue", [0, 0, 255]), ada, yellow, ("Purple", PURPLE)];
    check(serial, moved);

    // A dialog has a window of its own, and is drawn again when it opens again.
    for _ in 0..2 {
        tap(serial, "ask-button");
        check(serial, [("Cyan", [0, 255, 255])]);
        tap(serial, "done");
        check(serial, moved);
    }

    // What both pages show was drawn once, and is shown each time.
    for _ in 0..2 {
        tap(serial, "open");
        // The grey box has a transform.
        let grey = ("Grey", [128, 128, 128]);
        let web = ("Orange", [255, 165, 0]);
        let native = ("Teal", [0, 128, 128]);
        check(
            serial,
            [grey, ("Back", FACE), web, native, ("Purple", PURPLE)],
        );
        tap(serial, "back");
        check(serial, [yellow, ("Purple", PURPLE)]);
    }
    drop(opened);

    // Such a page is in whole frames, also when the device is turned and turned back. They show through the field.
    fs::write(app.join("app.contract"), PLAIN).unwrap();
    let tan = root.join("web/tests/pictures/assets/thumb.png");
    fs::copy(tan, app.join("assets/tan.png")).unwrap();
    let turned = Turned::new(serial);
    let opened = open(serial, &app);
    let shows = || check(serial, [("Purple", PURPLE), ("Ada", PURPLE)]);
    // Until the page shows, the layer can be another app's.
    shows();
    let upright = layer(serial, "");
    turned.to("1");
    let across = layer(serial, &upright);
    shows();
    turned.to("0");
    layer(serial, &across);
    shows();

    // At rest only the renderer has the pixels of a picture, until the picture leaves the page.
    check(serial, [("Tan", TAN)]);
    std::thread::sleep(Duration::from_secs(3));
    tap(serial, "swap");
    check(serial, [("Away", PURPLE)]);
    tap(serial, "swap");
    check(serial, [("Tan", TAN)]);
    drop(opened);

    // The fields of a list are in its whole frames, and the window draws none while the list scrolls.
    fs::write(app.join("app.contract"), list()).unwrap();
    let _opened = open(serial, &app);
    let [[left, top, right, bottom]] = find(serial, ["text=\"Row 5 "]);
    let (end, height) = (right - 20, bottom - top);
    let gold = |screen: &Screen| {
        let rows = (top - 4 * height..top + 4 * height).filter(|y| screen.at(end, *y) == GOLD);
        rows.count() as i32
    };
    let before = gold(&Screen::take(serial));
    assert!(before > 4 * height, "{before} of {height}");
    // Android's accessibility has just read the page, and the canvas draws the fields for that.
    std::thread::sleep(Duration::from_secs(2));
    let scroll = format!(
        "dumpsys gfxinfo {PKG} reset > /dev/null; input swipe {left} {bottom} {left} {} 300; sleep 2; \
    dumpsys gfxinfo {PKG} | grep 'Total frames rendered'",
        top - 4 * height
    );
    let (_, drawn, _) = adb(serial, &["shell", &scroll]);
    let frames: u32 = drawn.trim().rsplit(' ').next().unwrap().parse().unwrap();
    assert!(frames < 10, "the window has drawn {frames} frames");
    let after = Screen::take(serial);
    assert!(
        (gold(&after) - before).abs() <= height,
        "{} and {before}",
        gold(&after)
    );

    // Their words change there.
    let words = |screen: &Screen| {
        let rows = top - 4 * height..top + 4 * height;
        let all = rows.flat_map(|y| (left..end).map(move |x| [x, y]));
        all.map(|[x, y]| screen.at(x, y)).collect::<Vec<_>>()
    };
    let end = Instant::now() + Duration::from_secs(10);
    while words(&Screen::take(serial)) == words(&after) {
        assert!(
            Instant::now() < end,
            "the words of the fields stay the same"
        );
    }
}
