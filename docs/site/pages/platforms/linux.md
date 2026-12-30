# Develop and build for Linux

The Linux host is an alpha. It shows an app in a window on Wayland or X11, for Linux on x86-64 only. Check an app for Linux on any computer, then run and build it on Linux.

## Check an app for Linux

`exact check linux` works on any computer and reports what the alpha cannot show:

```sh
exact check linux
```

For example, a sound produces this message.

```text
Linux alpha supports static controls without tools, embedded surfaces or sounds
```

Linux also refuses `input type="radio"`. For one choice among several, use a [`select`](../controls.md#switches-pickers-and-radio-buttons). An [`:active` look](../styles.md#states) can set `background-color`, `opacity` and `scale`. Linux refuses `color` and `cursor` there.

- Linux draws solid borders. The style of a border can change between `solid` and `none`, also in a shorthand such as `border=(on ? "1px solid red" : "2px solid blue")`. Compute the width and the colour freely.
- The mouse pointer is the desktop's own. `cursor` can be `auto`, `default` or `pointer`, and none of them changes it. A button keeps the arrow.
- In an app without a split route, `navigationSplit` can only be `"none"`.

The presenters below support text fields, buttons, progress bars, selects, checkboxes, switches, sliders and date, time, color and file inputs. See [forms and events](../interactions.md) for examples.

In a `textarea` with `markup="markdown"`, the marks that begin a block, such as `#`, `>` and `- [ ]`, stay visible in gray, and so do code fences. The marks inside a line, such as `**`, show only while the caret or the selection is in that paragraph.

## Install the tools

On Linux x86-64, install a C compiler, `pkg-config` and the GTK 4.14 or later development files. On Ubuntu 24.04, run the following command.

```sh
sudo apt install build-essential pkg-config libgtk-4-dev
```

Follow [Install Exact](../start.md#install-exact). The `exact` command looks beside itself for programs called presenters, which show the app. Install the core presenters from the clone.

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,wayland-desktop --bins
```

The `linux` profile makes the presenters smaller, and an app with a smaller presenter opens sooner the first time it runs. The `wayland-desktop` feature lets a [plain app draw its own window](#run-and-build-the-app) and adds about 2 MB to every app you build. Leave it out if your apps open in GTK windows.

`exact setup` then reports `linux ready`. Until then it reports `linux unavailable` and names the presenter it is missing, such as `exact-linux-desktop`. On a computer other than Linux x86-64, it reports that Linux builds need one. Apps that use optional Linux capabilities such as collections or accounts need the matching Cargo features from [host/linux/Cargo.toml](https://github.com/expo/exact/blob/main/host/linux/Cargo.toml).

An app with [translations](../contract.md#translated-text), `exactTime()` or a countdown needs these two presenters.

```sh
cargo install --locked --profile linux --path host/linux --features commands,wall-clock --bin exact-linux-timed-facts --bin exact-linux-timed-commands
```

If it also makes requests or has sample rows, it needs core presenters with the `wall-clock` feature. Install them again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,wall-clock,wayland-desktop --bins
```

Requests and sample rows do not work beside `exactDelivery()` on Linux. An app that reads `exactDelivery()` together with [`exactPage()`](../../../@main/modules/BUILTINS.md), or that has a status item, needs `exact-linux-timed-commands` too.

An app with [drag and drop](../interactions.md#drag-and-drop) needs presenters with the `transfers` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,transfers,wayland-desktop --bins
```

An app that reads [`orientationType` or `orientationAngle`](../../../@main/modules/BUILTINS.md) needs presenters with the `orientation` feature, which adds up to 170 KB to every app you build. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,orientation,wayland-desktop --bins
```

An app that [follows a declared stream](../../../@main/web/DATA.md#follow-a-declared-stream) needs presenters with the `event-streams` feature. For a [WebSocket](../../../@main/contract/reference/docs/recipes/socket-ticket.md), write `socket-streams` in its place, which reads both. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,event-streams,wayland-desktop --bins
```

The feature enlarges every app you build. Leave it out if none of your apps declares a stream. For an app with an account, add `account` to the features. Its stream can [send the sign-in credential](../../../@main/web/DATA.md#follow-a-declared-stream).

An app with an `app.ts` also needs the [TypeScript tools](../start.md#typescript-tools).

## Run and build the app

```sh
exact dev linux
exact build linux
```

`exact dev linux` opens the app and restarts it after each valid change. `exact build linux` writes the app to `target/exact-linux/build/` under the current directory and prints the command that runs it: an executable named `app`, with the app's `app.exact` beside it.

Add `--release` to also write a Debian package, `<app.id>_<version>_amd64.deb`, with `libgtk-4-1` 4.14 or later and `libc6` 2.39 or later as its base dependencies (optional features such as symbols, camera, accounts, Vulkan or updates add extra packages). Pass `--version` with a dotted numeric version to set the `.deb` version; `--build-number` also needs `--release` and is only accepted when the app reads `exactDelivery.buildNumber`.

On Wayland, an app built with the `wayland-desktop` presenters draws its own window when it uses only boxes, text, pictures, vertical scrolling, plain text fields and buttons that set `appearance` to `none`. This keeps long lists and window resizing smooth. Every other app, and any app on X11 or in `exact dev linux`, opens in a GTK window.

An app also opens in GTK if it has a field without a background color, a button without `appearance="none"`, a `symbol:` picture outside a paragraph, an `:active` look or `-exact-press-opacity`. A `:hover` or `:focus-visible` look does the same, unless it sets only `box-shadow` or `outline`. To compare the two windows, start a built app with `EXACT_WAYLAND=gtk`, which always uses GTK.

A built or installed app keeps its data, including root state declared with `persist`, in `exact/apps/<app.id>` under `$XDG_DATA_HOME` (or `$HOME/.local/share` when that is unset), and `exact dev linux` keeps a separate directory at `exact/dev/<app.id>`.

To [save a small value](../data.md#save-a-small-value) with `persist`, set `app.id` in `app.json`. If the window title warns that settings won’t be saved, use the first copy you opened. If only one copy is open, check the error in the terminal. Set `XDG_DATA_HOME` or `HOME` to an absolute path and make sure the app can open its private settings directory.

Collections, canvas drawers, game trials and signed updates use separate runners that start with the declared value on each launch. With a collection, a language chosen with [`setLocale`](../contract.md#translated-text) lasts for the session. Canvas drawers, game trials and signed updates refuse that command.

An app with [a canvas that its own Rust and shaders draw](../../../../contract/reference/docs/recipes/gpu-module.md#build-for-linux) needs presenters with the `surfaces` feature. `exact build linux` then writes `surface.so` beside `app`; keep the two together.

## Play a video

A window plays the `.mp4`, `.m4v`, `.mov` and `.webm` files of the app, and [streams and files from the web](#play-a-stream). This one keeps two moves of a character in one file. Press Wave, and the wave starts on the frame after the last one of the waiting move:

```contract
component App:
  state from = 0
  state to = 2.5
  state repeats = true
  action idle:
    from = 0
    to = 2.5
    repeats = true
  action wave:
    from = 2.5
    to = 5
    repeats = false
  view:
    column:
      video "assets/character.mp4" muted=true autoplay=true startTime=from endTime=to loop=repeats ended=idle width=240 height=320
      button "Wave" press=wave
```

[Play video and audio](../../../@main/modules/BUILTINS.md#play-video-and-audio) explains the parts of a file. On Linux:

- Write `src` as a literal or a choice of literals. Each is a file below `assets/` or an `https` address. For tests, `http://127.0.0.1` and `http://[::1]` work too. `exact build linux` copies the files beside `app`, so keep them together.
- `exact check linux` refuses an address from data, `controls`, `poster` and `playbackRate`. Put Play and Pause on buttons that change `paused`.
- A video hears `play`, `playing`, `pause`, `ended`, `error`, `timeupdate` and `durationchange`. `fastSeek` and `currentTime` move it.
- An app with a collection, an account, native modules, live activities, signed updates, server regions or a game plays no video.

The app needs presenters with the `videos` feature, which need the development files of GStreamer. Install the core presenters again with it:

```sh
sudo apt install libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,videos,wayland-desktop --bins
```

Every app that you build with these presenters then needs the GStreamer libraries, and its `.deb` installs them. The `.deb` of an app with a video also installs what plays H.264 and VP9. `exact build linux --release --plan` does not run the presenters, so its `debian_depends` leaves out the libraries that only they link. The result of the build itself has the whole list. To run the app in another way, install these packages:

```sh
sudo apt install gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-libav
```

Without `gstreamer1.0-libav`, GStreamer can choose OpenH264, which leaves out the last frame of a part. `ended` then comes half a second late.

### Play a stream

Give the video an `https` address. An HLS stream starts at the rendition that its playlist lists first. To start at the sharpest one that fits the box, add `-exact-video-start="best"`:

```contract
component App:
  view:
    video "https://example.com/clip/master.m3u8" -exact-video-start="best" autoplay=true muted=true loop=true width=640 height=360 object-fit="contain"
```

After the start, the player measures the connection and can switch to any rendition. If the data runs out, the picture stops until more has come, and `playing` runs again. A repeat or a new part of a web video loads that part first, so the picture can rest for a moment there and `playing` runs each time.

The `.deb` of such an app also installs `gstreamer1.0-plugins-bad`, which reads the segments of most streams. To run the app in another way, install that package too.

## Put an icon in the panel

Write `-exact-menu="status"` on a button to show it as an icon in the desktop's panel instead of in the page:

```contract
component App:
  state muted = false
  action show:
    focus()
  action done:
    hideWindow()
  action mute:
    muted = !muted
  view:
    column:
      button -exact-menu="status" aria-label="Utility" title="Utility is running" popovertarget="tools" press=show:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted:
          text "Mute"
        hr
        button press=show popovertarget="tools" popovertargetaction="hide":
          text "Open"
      button press=done:
        text "Done"
```

A click on the icon runs `press`. A right click opens the menu that `popovertarget` names, and so does a click when the button has no `press`. The menu holds buttons and `hr` lines, and shows `disabled` and `aria-checked`. Its last row, **Quit**, ends the app. To write your own, leave it out with `-exact-menu-remove="status-quit"` on the root view and add a button that calls `close()`. It closes the window that has the icon, and the app ends when its last window closes. The panel decides how a click opens the menu and whether it shows the `title` as a tooltip.

The icon is the button's first `image` or `svg`. A symbol such as `star-fill`, `search` or `settings` comes from the desktop's icon theme. Other symbols and an `svg` with `currentColor` are black on a light desktop, and white on a dark one and on GNOME.

While a panel shows the icon, closing the window hides it and `hideWindow()` works. KDE Plasma, Cinnamon and Xfce show such icons, and Ubuntu's GNOME does too. GNOME on other systems needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). On a desktop that shows no icon, closing the window ends the app, `hideWindow()` leaves the window open and prints the reason in the terminal, and the rest of the app works. If the panel stops while the window is hidden, the window comes back. Keep the menu's actions in the page as well, because some people never see the icon.

A person who opens the app again gets the window that is already open, also when it is hidden. The new process then ends. If the app is already running, a launch with `--url` is refused. This holds for each built executable by itself, and not in `exact dev linux`.

To show that something waits, call [`setAppBadge`](../../../@main/modules/PACKAGES.md#show-a-number-on-the-apps-icon). The panel then marks the icon with the number until you call `clearAppBadge()`.

The item belongs to the window that the launch opens, and only that window can hide. In an app with an account, the icon changes to that of the next screen when a person signs in or out or the account locks, and a hidden window shows itself then. An app with Rust queries, live activities, signed updates, server regions or a game cannot have a status item on Linux.

An app with a status item needs presenters with the `tray` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,tray,wayland-desktop --bins
```

For an app with a collection, add `origin` to the features, and for one with an account add `account`. An app with Rust packages needs no other presenter, because `exact build` compiles its window and links the item.

It adds about 85 KB to every app you build that opens a window with commands. Leave it out if none of your apps has a status item.

## Start a command-line tool

An app can run a program that is installed on the computer, such as `git`, and show its output line by line. Install the `process` module and [name the programs in `app.json`](../../../@main/modules/AUTHORING.md#run-a-command-line-tool).

## Show a page in an iframe

An `iframe` shows an HTML file of the app, a `data:text/html` source or a page of the web between the native elements.

```contract
component App:
  state said = "Nothing yet"
  action heard(text: string):
    said = text
  action greet:
    postMessage("Hello", "deck")
  action again:
    reload("status")
  view:
    column:
      iframe src="/deck/index.html" id="deck" sandbox="allow-scripts" message=heard width="100%"
      text said
      button "Greet" press=greet
      iframe src="https://status.example.com/" id="status" sandbox="allow-scripts" width="100%" height=300
      button "Load again" press=again
```

- A document of the app needs `sandbox=""`, or `sandbox="allow-scripts"` with a `message` or `navigate` action. Without a `height`, the `iframe` is as tall as its document. The document loads nothing from the web. All HTML files together can have 4 MB.
- A document sends a text to the app with `parent.postMessage(text, "*")`. A text from `postMessage` in the app arrives as a `message` event in the document. `close` runs once, when the document calls `window.close()` or its process ends, and no message follows it. The limits are those [on Windows](windows.md#exchange-messages-with-a-document).
- A page of the web needs an `https://` address. It runs scripts only with `allow-scripts`. Give the `iframe` a `height`.
- `load` runs once each time the page has loaded. It does not run for a page that the server answers with an error, such as 404.
- A page of the web stays on its own site, which is the first one that answers, until the app takes it to another one. Its server can send the `iframe` on to another `https://` address, and not to an `http://` one. A link that the person presses and that leads elsewhere opens in their browser, also from a document of the app. With `navigate=` on a document of the app, the action gets the link instead, and [decides what it does](../contract-grammar.md#frames-and-canvases). A page saves no file and reads no file of the computer.
- `openURL(url)` opens a web, `mailto:` or `tel:` address outside the app. Call it in an action that a press, Enter in a field, a choice or a link with `navigate=` runs. From any other action it does nothing. It also works in an app without an `iframe`, except one with a collection, an account, reminders, live activities, signed updates, server regions or a game, or with Rust queries and neither a native module nor `copyText`. The check refuses it there. Use a link with `href`, which opens the browser. Without an `iframe`, the call needs presenters with the `web-links` feature: add it to the features in the command below, in place of `reader`. An app with a native module or `copyText` needs no other presenter, because `exact build` compiles its window.
- A page of the web sends a form only with `allow-forms` in its `sandbox`, and only to its own site. With `allow-popups`, a link with `target="_blank"` and a `window.open` that the person asked for open in their browser. The page gets no access to that window.
- All pages of the app share one private session, which ends with the app. To keep the cookies and storage of a web page, add `allow-same-origin` to its `sandbox` and set `app.id` in `app.json`.
- Tab goes to each link and field of the page and then out of it, also with `sandbox=""`. Enter opens a link. The wheel scrolls the app while the pointer is over a document that shows in full.

An app can move a page of the web and follow where it goes, as the page of a browser tab:

- `navigate("status", address)` goes to any `http://` or `https://` address, or to `about:blank`. The page then stays on the site that answers. If the address fails, or is of another kind, the page and its history stay as they are.
- `traverseHistory("status", -1)` goes back a page and `1` goes forward, if there is one. `stopLoading("status")` stops a page that is on its way. A new `src` starts with an empty history.
- `currententrychange`, `navigatesuccess`, `navigateerror` and `navigate` tell the app where the page is, its title, whether it can go back or forward, why it failed and which link the person follows. [Frames and canvases](../contract-grammar.md#frames-and-canvases) has an example. The page cannot tell that the app listens. The app gets each address whole, with what its query carries.

The check refuses these commands in an app whose `iframe` elements show only its own documents, and refuses these events, except `navigate`, on such a document. An app with a collection, an account, Rust packages or queries, live activities, `exactDelivery()`, signed updates, server regions or a game cannot have an `iframe` on Linux.

An app with an `iframe` needs presenters with the `reader` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,reader,wayland-desktop --bins
```

Pages appear through WebKitGTK, which the app opens with its first `iframe`. A `.deb` of the app installs it. To run the app in another way, install these packages:

| System | Packages |
| --- | --- |
| Debian 13, Ubuntu 24.04 or later | `libwebkitgtk-6.0-4 bubblewrap xdg-dbus-proxy` |
| Fedora | `webkitgtk6.0` |

If WebKitGTK is not installed, the place of the `iframe` names the package, the terminal prints the same line once, and the rest of the app works.

WebKitGTK runs pages in a sandbox. Ubuntu 24.04 lets a program start one only with an AppArmor profile. The `.deb` installs a profile for its app. Without one, as in an app that you copy to a folder or run with `exact dev linux`, the place of the `iframe` says that the system stops the sandbox, and shows no page. To allow it, save this as `/etc/apparmor.d/notes`, with the path of your app:

```text
abi <abi/4.0>,
include <tunables/global>

profile notes /opt/notes/app flags=(unconfined) {
  userns,
}
```

Then load it, and open the app again:

```sh
sudo apparmor_parser -r /etc/apparmor.d/notes
```

A new build is in a new folder. For the builds of a project in the folder `notes` of your home folder, write the path `@{HOME}/notes/target/exact-linux/*/*/app`. The profile restricts nothing, and other programs keep the rule of the system.

## Name your app to a local service

A service on the same computer can require a header, so that an ordinary web page cannot use it. Give the app's request the `X-Exact-Loopback-Client` header:

```text
source inbox() -> string:
  url "http://127.0.0.1:4100/inbox"
  header "X-Exact-Loopback-Client" "mail-reader"

component App:
  resource letters = inbox() as shape string
  view:
    text letters
```

Linux and Windows send it with `GET`, `POST` and `PATCH`, only to `http://127.0.0.1` or `http://[::1]`. The value is fixed text of up to 64 letters, digits, dots, hyphens and underscores. `exact check` refuses it at any other address.

The service must refuse a request without the header, allow no other site to send it through CORS, and check that `Host` is its own address. The header is no password: any program on the computer can send it.

For a [page read](../contract.md#read-a-resource) over HTTPS or loopback HTTP, a `GET` can also send headers such as `header "Authorization" "Bearer {token}"`. Declare `token: string` on the source and pass the token when you call it. The window supplies `Accept` and follows no redirects. `exact check` refuses `{secret:…}` on an ordinary read and refuses these extra headers with `POST` and `PATCH`.

## Draw an app into your own program's picture

A Rust program can draw an app's pictures into a frame of its own, for example to lay graphics over live video. The `frames` feature of the `exact-linux` crate gives it the pixels in memory, with a clear background. No window, display server or GPU is needed.

```rust
use exact_linux::frames::{Frames, Size};
use std::time::Duration;

let app = contract::compile(source).map_err(|error| error.to_string())?;
let mut frames = Frames::open(app, Size { width: 1920, height: 1080, scale: 1.0 })?;
frames.advance(Duration::from_millis(20))?;
let frame = frames.frame();
```

`frame.pixels` holds premultiplied BGRA in rows of `frame.stride` bytes, and what the app does not paint is clear. `frame.damage` is the rectangle that changed since the last call, or `None`. The app's clock moves only with `advance`, so the same steps give the same bytes on one computer. `frames.surround` sets what the app finds around it: the time of day, the time zone, dark or light, and reduced motion.

The CPU draws the picture. A program that composites on a GPU uploads it to a texture of its own. With a 900 by 140 pixel caption over a clear 1920 by 1080 frame, a step in which one number changes takes about 0.7 ms on one core of a laptop processor, and a step in which nothing changes takes less than 0.01 ms.

Frames show boxes, text, images, buttons, boxes that scroll up and down, and dialogs, and animate `opacity`, `translate`, `scale`, `rotate` and `background-color`. A ticker moves smoothly between pixels. `Frames::open` refuses an app that needs more, and names what to remove. [The host's README](https://github.com/expo/exact/blob/main/host/linux/README.md#draw-an-app-into-your-own-frame) has a complete program and the rest of the interface: surroundings, presses, scrolling, keys, routes, actions, images and data.

The round corners of a box blend into your picture. When someone presses a link to another site, `frames.take_links()` gives your program its address to open. A link to one of the app's routes goes there in the frame.

## Open an app's window from your own program

A Rust program can open an app in a window of its own process, for example beside the local service that the app reads. It chooses the first size of the window and the folder of the app's fonts.

```rust
use exact_linux::desktop::{present_providers, Embedded, LaunchUrl};

present_providers(Embedded {
    bundle: include_bytes!(concat!(env!("OUT_DIR"), "/app.exact")),
    identity: *include_bytes!(concat!(env!("OUT_DIR"), "/app.sha256")),
    release: include_bytes!(concat!(env!("OUT_DIR"), "/release.json")),
    packages: vec![],
    factories: &[],
    entry: LaunchUrl::default(),
    folder: "/usr/share/notes".as_ref(),
    size: Some((900, 640)),
})?;
```

The call returns when the window closes. The app must use `copyText`, `writeText` or a native module, and can have web sources. [The host's README](https://github.com/expo/exact/blob/main/host/linux/README.md#open-an-apps-window-from-your-own-program) has the build script that packs the app and the features to select.

## Show large photos

An `image` can show a JPEG straight from a phone or a camera, from the web, from the app's package or from a file that the person chose. Nothing needs to be set. Linux reads it at 1/2, 1/4 or 1/8 of its size, the smallest that still covers the box on the display, and reads it again when the box grows. The layout keeps the size of the original, and the photo is turned as the camera recorded. A file name such as `IMG_0001.JPG` can keep its case, and records that the camera appended to the photo do no harm. A PNG or a WebP with an EXIF orientation is turned too. As in a browser, a PNG needs its EXIF data before its pixels.

| Picture | Largest file | Most pixels |
| --- | --- | --- |
| Baseline JPEG, the usual kind, in color or gray | 32 MiB | 64 megapixels |
| Progressive or CMYK JPEG, PNG and static WebP | 8 MiB | 4 megapixels |

A picture above 4 megapixels uses at most 8 megapixels in the window, so a larger box stretches it. The build reduces a photo in the app's package to at most 4 megapixels, and all packaged pictures share 16 MiB and 8 megapixels.

When a picture cannot be shown, its `error` action runs once. The action's `string` parameter names the limit that the picture exceeds, and `exact dev linux` prints the same reason.

## Show a picture that a module saved

A function of a [native module](../../../@main/modules/AUTHORING.md) can save a picture under its context's `data_dir()` and answer the address `app:/data/modules/<name>/<file>`. Declare the function with `read`:

```contract modules/snapshots/module.contract
module:
  read still(number: number) -> string
```

Use the answer as the source of an `image`:

```contract
use still from "local/snapshots"

component App:
  resource shot = still(number=1) as shape string else empty()
  view:
    main:
      if shot != "":
        image shot alt="Camera still"
```

The file can be a PNG, a JPEG or a still WebP of up to 32 MiB, 16 megapixels and 8192 pixels on a side, or a [HEIC or AVIF photo](#show-heic-and-avif-photos) within the limits of a packaged one. All pictures in a window share 16 megapixels, and one that gives way to another counts until the other is there. Save small copies for a grid, and pictures of up to 8 megapixels for a viewer. Finish writing the file before you answer, and give each new picture a new name, because the page does not notice a change under the same name. When a file is missing or too large, the `error` action runs and `exact dev linux` prints the reason.

**Use your own decoder on Linux.** If the computer cannot read a format, the Rust provider can decode the original file directly. For example, a photo library can save a decrypted HEIC under `data_dir()` and return its address. Linux tries the installed codec first. The module can then use a crate to read the photo without writing a second file as PNG.

Here is a small format to try with the page above. Every file contains the three bytes `DOT` and describes a blue picture of 4000 by 3000 pixels. Put this in `modules/snapshots/rust/lib.rs` and set the image’s `width=100 height=100`.

```rust
use super::api::{Context, Operations, StillArgs};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn still(&mut self, context: &Context, _: StillArgs) -> Result<String, String> {
        let dir = context.data_dir()?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("blue.dot"), b"DOT").map_err(|e| e.to_string())?;
        Ok("app:/data/modules/snapshots/blue.dot".into())
    }

    #[cfg(target_os = "linux")]
    const IMAGE_DECODER: Option<super::api::picture::ImageDecoder> = Some(|file, (width, height)| {
        use super::api::picture::Srgb;
        if file != b"DOT" {
            return None;
        }
        let width = width.clamp(1, 4000);
        let height = height.clamp(1, 3000);
        let rgba = [0, 0, 255, 255].repeat((width * height) as usize);
        Some(Ok(Srgb { natural: (4000, 3000), width, height, rgba }))
    });
}
```

Only Linux has `IMAGE_DECODER` and `api::picture`. The `#[cfg(target_os = "linux")]` lets the same `rust/lib.rs` compile for the app's other platforms.

The worker calls the decoder only for files under this module’s folder after a call has opened the module. Return `None` for an unknown signature and `Some(Err(reason))` for a damaged still. The image’s `error` action gets the reason. A panic or a wrong buffer length also runs the `error` action.

The target is the box in device pixels, or `u32::MAX` on both axes for original size. It is 2048 on both axes while the page does not know the box yet, as with `height="auto"`, and always with the uniform renderer. A decoder can return fewer pixels than the target. When the box outgrows the target and the original has more pixels, the worker asks again. Return the whole upright picture, with four bytes per pixel in RGBA order, straight alpha and sRGB colour, top row first. Give the original upright dimensions in `natural` so that fit and layout use the right proportions. Two images of the same address share one result. The example uses 40,000 bytes of the window’s pixel budget.

## Show HEIC and AVIF photos

An `image` can show a HEIC or AVIF still from the web, from the app's package or from a file that the person chose in a file input. GTK decodes it with what is installed on the computer.

| System | HEIC | AVIF |
| --- | --- | --- |
| Debian 13, Ubuntu 24.04 or later | `heif-gdk-pixbuf` and `libheif-plugin-libde265` | `heif-gdk-pixbuf` |
| Fedora 43 or later | `libheif-freeworld` from [RPM Fusion](https://rpmfusion.org/Configuration) | Included |

Not every computer has them. Without them the image's place stays empty and its `error` action runs, so the page can show another picture or a text there. Screen readers still read the `alt`. The rest of the app goes on, and `exact dev linux` prints one line with the reason and the packages. A `.deb` with such a photo in the app's package recommends the two Debian packages, and `apt` installs them with the app by default.

A photo can have 8 MiB and 16 megapixels. Its longer side is reduced to 1024 pixels, or to 2048 pixels when it comes from the app's package. The place on the page keeps the proportions and the size of the original. To show a photo on every computer, package a JPEG, PNG or WebP.

## Signed updates

Place the release operator's [`delivery.json`](../../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates) in the app directory. For the first build, match `domain` to `app.id`, set `target` to `"linux"` and omit `embedded_bundle_id`. Use runtime ABI 1, the current plan format, schema version 1 and empty grants and linked capabilities.

For an ordinary GTK app, run this command from the clone to install the update presenter beside `exact`. The presenter requires `signed-live`, `signed-network` and `orientation` even for next-launch updates, because an update can use more than the first release. The first two enable `signed-updates` automatically.

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-updates --features signed-live,signed-network,orientation
```

Choose one mode under `host.linux.updates` in `app.json`. In `nextLaunch` mode, the app uses a verified update the next time it starts.

```json
{
  "host": {
    "linux": {
      "updates": { "mode": "nextLaunch" }
    }
  }
}
```

In `live` mode, the app can check for an update with `deliveryCheck()` and switch to it in the open window with `deliveryActivate()`. This configuration works with the [`exactDelivery()` example](../../../@main/modules/BUILTINS.md#read-the-apps-release), which has no root state.

```json
{
  "host": {
    "linux": {
      "buildNumber": "1",
      "updates": {
        "mode": "live",
        "slots": {}
      }
    }
  }
}
```

To carry state across live updates, map each transferable root `state` name to a unique, nonblank ID of at most 128 UTF-8 bytes, such as `"slots": { "filter": "filter.v1" }`. Keep the ID stable while the value has the same meaning.

An update brings no font files. A live update can use the installed [`font` declarations](../styles.md#bundled-fonts) in other lists of families, and its text has them as soon as it shows. To add a font file, install a new build. A drawing app with other fonts or lists of families shows them at its next start.

Linux updates exclude collections, `app.ts` and `app.ibc`. Ordinary GTK apps must be self-contained Contract apps without a Rust query worker. Live mode requires `exactDelivery()` and allows optional `exactViewport()` reads. The allowed commands are `deliveryCheck()`, `deliveryActivate()`, `setScheme(scheme)` and `setMode(axis, value)`. A live update keeps the scheme, and each [mode](../forma.md) that the new release still declares. Linux drawing apps build their own presenter, keep `"slots": {}` in live mode and can also call `reload()`.

Run `exact check linux` on any computer. On Linux x86-64 with GTK 4, inspect the plan with `exact build linux --release --plan --json`, then run `exact build linux --release`. Save the build's copy of `delivery.json` for [checking and staging updates](../../../@main/toolchain/guides/app.md#check-one-pair-of-updates). It identifies the installed presenter and embedded app.
