# Develop and build for Windows

The Windows host is an alpha. It shows an app in a native window on Windows 11 on x64 and Arm. Check an app for Windows on any computer, then run and build it on Windows.

## Check an app for Windows

`exact check windows` works on any computer. It reports everything the host cannot show yet, with the line in your app:

```sh
exact check windows
```

For example, a shadow around a box produces this message.

```text
Windows does not draw the style `box-shadow` yet.
```

The build and the window apply the same check, so an app that passes opens.

## Run tests for Windows

Run the hostless tests alongside the Windows check on Windows, macOS or Linux.

```sh
exact check windows --strict
exact test --strict
exact test --target windows --strict
```

The first test run uses your shared files. The [Windows target](../testing.md#run-the-tests-as-another-platform) loads the Windows versions of your files and sets `exactPage().platform` to `"windows"`. Neither run opens a window.

## Install the tools

On Windows x64 or Arm, install [Git](https://git-scm.com), [rustup](https://rustup.rs/), [Bun](https://bun.com/) and the [Visual Studio C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). On Arm, select the ARM64 build tools in the Visual Studio installer. Follow [Install Exact](../start.md#install-exact). The `exact` command looks beside itself for six programs, one of which it copies into each app. Install them from the clone.

```sh
cargo install --locked --path host/windows/app --bin exact-windows-plain
cargo install --locked --path host/windows/app --bin exact-windows-standard --features standard
cargo install --locked --path host/windows/app --bin exact-windows-script --features script
cargo install --locked --path host/windows/app --bin exact-windows-web --features web
cargo install --locked --path host/windows/app --bin exact-windows-streams --features streams
cargo install --locked --path host/windows/app --bin exact-windows-sockets --features sockets
```

`exact-windows-web` shows an [`iframe`](#show-an-html-document), and `exact-windows-streams` also [follows a declared stream](../../../@main/web/DATA.md#follow-a-declared-stream). `exact-windows-sockets` also [opens a WebSocket](../../../@main/contract/reference/docs/recipes/socket-ticket.md). All three run `app.ts`, as `exact-windows-script` does. These four need LLVM’s `clang-cl` and the [TypeScript tools](../start.md#typescript-tools). Before building them, set `CC_aarch64_pc_windows_msvc=clang-cl` on Arm or `CC_x86_64_pc_windows_msvc=clang-cl` on x64. Skip them if your apps have no `app.ts`, no `iframe`, no declared stream and no WebSocket: `exact setup` then names them as missing, and other apps still build.

Building most apps copies one of these programs and compiles nothing in C++ or Rust. These apps compile a program of their own on your computer:

- An app that [answers live resource queries in Rust](../rust-data.md#live-queries). Use the same checkout for the CLI and both Exact dependencies.
- An app that uses a native module, such as one that [calls Win32](#call-win32) or pastes a picture with [`readImage`](../../../@main/modules/PACKAGES.md#paste-a-picture).
- An app with a [GPU canvas](../../../@main/contract/reference/docs/recipes/gpu-module.md), which also needs the `spirv-val` tool that its recipe names.
- An app that sets `"renderer": "uniform"` in `app.json` to [draw with Exact's renderer](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer).

They need Rust and the C++ build tools from the list above. An app that has an `app.ts`, an `iframe`, a declared stream or a WebSocket also needs the `clang-cl` setting above. The build reads the source of the Windows host, so keep the clone that you installed `exact` from.

## Run the app

```sh
exact dev windows
```

The app opens in its own window and restarts after each valid change. After an error, the previous window stays open and the terminal shows the message. An app that saves data closes before its next copy opens, so that two copies never write the same files.

## Build the app

```sh
exact build windows
```

The build writes a folder, `target/exact-windows/build/<app.name>/`, with the app's program and an `app.exact` file that it needs beside it. Move the folder anywhere and open the program. It needs no installer. The first time it opens on a computer, Windows can scan it for up to a minute because it is unsigned. To replace a build that is running, close the app first.

Add `--release` to also write a zip of the folder. The program is not signed, so Windows can warn people who download it. There is no installer or automatic update yet.

For an app with a Rust surface, live Rust queries, a native module or the uniform renderer, give `--out` an unused file name ending in `.exe` to share just the program. For example, from the meter app’s folder run

```powershell
exact build windows --release --out Meter.exe
.\Meter.exe --verify
```

This builds one unsigned executable instead of a folder and zip. It reads the app from memory. Windows loads native libraries from files, so the program caches its embedded DLLs under `%LOCALAPPDATA%\Exact\libraries` by SHA-256 and checks each copy before use. It restores damaged copies from the executable and refuses links and junctions in the cache. It needs no files beside it. You can delete the cache when the apps are closed.

## Build Hello from source

`apps/hello` in the checkout that built your CLI is an exception. There, on Windows with MSVC and the Windows SDK, `exact build windows` compiles one executable that holds the app. Start in the root of the checkout.

```powershell
cargo fetch --locked
cd apps/hello
exact build windows --plan --json
exact build windows
.\.exact\build\windows\Hello.exe
```

The plan checks the source and host. The build also checks that the executable can load its embedded plan. If that check fails, fix the reported error in `app.contract` and build again. The previous executable stays in place.

Copy just `Hello.exe` to try it elsewhere. This build is unsigned. Release builds of Hello and toolchains selected through `EXACT_TOOLCHAIN_ROOT` remain blocked.

## Set the window

In `app.json`, set the opening content size and the smallest size under `host.windows.window`. The defaults are 960 by 720, and 320 by 240.

```json
{
  "host": {
    "windows": {
      "window": { "width": 1100, "height": 760, "minWidth": 360, "minHeight": 420 }
    }
  }
}
```

The app opens where the person last left it, and maximized if they left it so. Its title is `app.name` until a `head` in the app sets another.

## Keep running without a window

An app ends when the person closes its window. Set `keepRunning` to hide the window instead:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "host": { "windows": { "window": { "keepRunning": true } } }
}
```

`hideWindow()` hides the window from an action. State, timers and requests go on while it is hidden, and `exactPage()` reads `visibilityState` as `"hidden"`.

A hidden window has no taskbar button. Opening the app again shows it, and so does `focus()` without an argument. `exactPage().restores` counts each return. Give the app a button that calls `close()`, which ends it.

The check refuses `hideWindow()` in an app that has neither `keepRunning` nor an icon in the notification area.

## Cover every display

For a tool that marks or measures the screen, open the window over all displays. It has no frame, stays above other windows and has no taskbar button:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "host": { "windows": { "window": { "kind": "overlay", "keepRunning": true } } }
}
```

The person sees the desktop wherever the page paints nothing. The window still takes every click, also there. Give the root a `background-color` to cover the desktop.

Nothing on the window closes it, so write a way out:

```text
button "Done" aria-keyshortcuts="Escape" press=leave
```

Here `leave` is an action that calls `hideWindow()`, or `close()` to end the app. Opening the app again, or `focus()` without an argument, shows the window over the displays that are connected then.

One page covers all displays, at one scale. The check refuses `width`, `height`, `minWidth` and `minHeight` beside `overlay`. An overlay shows no menu bar. The check also refuses an [`iframe`](#show-an-html-document) in an app with an overlay. To show a document, remove `kind` so that the window has a frame.

## Show a hint

Name an element in `interestfor` to show its text beside a button or link:

```contract
component App:
  state copies = 0
  action save:
    copies = copies + 1
  view:
    column gap=8:
      button "Save" press=save interestfor="save-tip" aria-describedby="save-tip"
      text "Saves a copy of the draft" id="save-tip" role="tooltip" popover="hint"
      text `Copies: ${copies}`
```

The hint opens when the pointer rests on the button or a key moves the focus to it. It closes when the pointer or the focus leaves, and on Escape, a press or a scroll. With `aria-describedby`, a screen reader reads it with the button.

Windows shows a tooltip in the system's font and colors, so the check refuses a picture or a control inside it. Give the hint a `width` to break a long text into lines, and a `position-area` such as `right` to choose its side.

The hint waits for 500 ms. Set other delays in `app.json`:

```json
{ "web_tooltips": { "hover_delay_ms": 300, "focus_delay_ms": 800 } }
```

## Add a menu bar

Write `-exact-menu` on a button to repeat it in the window's menu bar:

```contract
component App:
  state draft = ""
  state saved = ""
  action edit(value: string):
    draft = value
  action save:
    saved = draft
  action discard:
    draft = saved
  view:
    column gap=8:
      input value=draft input=edit aria-label="Note"
      button "Save" -exact-menu="file" aria-keyshortcuts="Mod+S" press=save
      button "Discard" -exact-menu="file separator" disabled=(draft == saved) press=discard
      text `Saved: ${saved}`
```

The values are `file`, `app`, `edit`, `view`, `go`, `window`, `help`, `about` and `menu(Title)` for a menu of your own. `app` puts the button in File and `about` puts it in Help. `separator` draws a line above it. The row shows the button's label, its `disabled` and `aria-checked` state and its shortcut.

In an app with a text field, Edit also has Undo, Redo, Cut, Copy, Paste and Select All for the focused field. Alt and F10 move to the bar, and Windows underlines a letter of each row to choose it by.

`aria-keyshortcuts` also works on a button without `-exact-menu`. Write `Mod` for Ctrl. Windows keeps the Windows key and F10, and Alt with a letter opens a menu.

The check refuses a shortcut if every chord in it uses `Meta`, `F10`, or `Alt` without an arrow key. Include a chord that Windows sends to the app, such as `Mod+S`. Alt with an arrow key, as in `aria-keyshortcuts="Alt+ArrowLeft"`, works while no text field has the focus.

The titles of the standard menus and the field's commands are in English. The bar is light in a dark window too.

## Put an icon in the notification area

Write `-exact-menu="status"` on a button to show it beside the taskbar's clock instead of in the page:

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

A click on the icon runs `press`. A right click opens the menu that `popovertarget` names, and so does a click when the button has no `press`. The menu holds buttons and `hr` lines, and shows `disabled` and `aria-checked`. Its last row ends the app. It reads **Exit**, or in another language the word that Windows uses for closing a window. To write your own, leave it out with `-exact-menu-remove="status-quit"` on the root view and add a button that calls `close()`.

The icon is the button's first `image` or `svg`. A `symbol:` image takes the color of the taskbar's text. Pointing at the icon shows the button's `title`, or its label when it has none.

While the app has an icon, closing the window hides it, without `keepRunning`. Opening the app again brings its window forward. Windows may keep a new icon behind the arrow of the notification area, and only the person can move it out.

To add **Start at login**, run `exact module install login-item`. Import
`loginItem`, `LoginItem` and `setLoginItem` from `"@exact/login-item"`. Read
`resource login = loginItem() as shape LoginItem` and bind the menu row's
`aria-checked` to `login.enabled` once `current(login)` is true. From the
row's press action, send `setLoginItem(enabled=!login.enabled)`.

Windows starts the registered executable with its tray window hidden.
Wait for `current(login)` and check `!login.launchedAtLogin` before starting
work such as a screen capture. Changing the setting leaves the launch reason
alone. Opening an already running app brings its window forward.

The setting tracks registration for this user and executable. Turn it off
before moving the executable. Windows can also block a registered app in
**Settings → Apps → Startup**. Call `openLoginItemSettings()` to open that page.

## Hear a shortcut in any program

A shortcut in `aria-keyshortcuts` works while the app's window has the focus. The `global-shortcuts` module hears one while the person works in another program. Install it from the app's folder:

```sh
exact module install global-shortcuts
```

Add `"device.global-shortcuts"` to `grants` in `app.json`, and open the shortcut as a resource:

```contract
use GlobalShortcut, globalShortcut from "local/global-shortcuts"

component App:
  resource show = globalShortcut(keys="Control+Shift+F9") as shape GlobalShortcut
  task follow key=show.presses:
    change(pressed)
  action pressed:
    if show.presses > 0:
      focus()
  view:
    text (show.reason == "" ? "Press Ctrl+Shift+F9 in any program" : "Those keys are not free")
```

`presses` counts the presses, and the task runs an action when the count grows. A key that is held down counts once, and releases are not reported. The app has the keys while the resource is open, and a `when` gate opens and closes it. Combine it with [an icon](#put-an-icon-in-the-notification-area) or `keepRunning`, so that the app also hears the keys without a window.

Write the keys as in `aria-keyshortcuts`, with `Mod` or `Control` for Ctrl and `Meta` for the Windows key. No other program hears them while the app has them, so a key that people type or move with needs Ctrl, Alt or the Windows key. If the app cannot have the keys, `registered` is `false` and `reason` says why:

| `reason` | Meaning |
| --- | --- |
| `taken` | Another program, or another resource of the app, has them. |
| `reserved` | Print Screen alone opens the screen capture of Windows. The person can turn that off in Settings under Accessibility, Keyboard. |
| `unsupported` | They are not a shortcut that Windows accepts. |

The module is a Rust file in your app, so the build needs the tools that [an app's own module](#call-win32) needs.

## Take a picture of every display

The `screen-capture` module takes a still of all displays at one moment, when your app asks. Together with an [overlay](#cover-every-display) and a [shortcut](#hear-a-shortcut-in-any-program), it can freeze the screen for a color picker, a ruler or a screenshot tool. Install both modules from the app's folder:

```sh
exact module install global-shortcuts
exact module install screen-capture
```

Add both grants to `app.json`, and make the window an overlay that outlives its closing:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "grants": ["device.global-shortcuts", "device.screen-capture"],
  "host": { "windows": { "window": { "kind": "overlay", "keepRunning": true } } },
  "packages": ["local/global-shortcuts", "local/screen-capture"]
}
```

This page takes the stills when the person presses Ctrl+Shift+F9, lays each one over its display and names the pixel under a press:

```contract
use GlobalShortcut, globalShortcut from "local/global-shortcuts"
use Snapshot, captureScreens, releaseScreens from "local/screen-capture"

type Size = { width: number }
type Page = { visibilityState: string }

component App:
  state picked = "Press a pixel"
  resource keys = globalShortcut(keys="Control+Shift+F9") as shape GlobalShortcut
  resource window = exactViewport() as shape Size
  resource page = exactPage() as shape Page
  mutation released as shape bool then dismiss on failed(e):
    hideWindow()
  mutation taken as shape Snapshot then show
    on failed(e):
      focus()
  task follow key=keys.presses:
    change(pressed)
  action pressed:
    // While the window is open, it would be in the picture.
    if keys.presses > 0 && page.visibilityState == "hidden":
      send taken = captureScreens()
  action show:
    picked = "Press a pixel"
    focus()
  action pick(left: number, top: number, size: number, e: MouseEvent):
    picked = `Pixel ${left + floor(e.offsetX * size + 0.5)}, ${top + floor(e.offsetY * size + 0.5)}`
  action leave:
    send released = releaseScreens()
  action dismiss:
    hideWindow()
  view:
    column position="absolute" inset=0:
      if failed(taken):
        text "Windows gave no picture"
      else:
        match taken:
          some(all):
            // The display's pixels in one pixel of the page.
            let size = all.width / window.width
            for d in all.displays key=d.image:
              button position="absolute" left=((d.left - all.left) / size) top=((d.top - all.top) / size) press=pick(d.left, d.top, size):
                image `${d.image}` width=(d.width / size) height=(d.height / size) alt="A display"
            text `Pointer ${all.pointerX}, ${all.pointerY}`
            text picked
          none:
            text (keys.registered ? "Press Done. Then press Ctrl+Shift+F9 at any time." : "Ctrl+Shift+F9 is not free")
      button "Done" aria-keyshortcuts="Escape" press=leave
```

`captureScreens()` answers after it has saved a PNG for each display, and the overlay opens then. `left`, `top`, `width` and `height` are pixels of the display, also in the snapshot around all of them. A display to the left of or above the primary one has negative values. `scale` is the display's scale in Windows, such as 1.5, and the primary display comes first.

To read the pixels in a Windows Rust canvas, add `"fs.read app:/data/modules/screen-capture"` to the grants in `app.json`. Pass the address with `canvas surface=editor(source=d.image)` and declare `Arg::string("source")` in the drawer’s `ARGS`. In `Surface::args`, open the PNG while the snapshot is live.

```rust
let file = cx.open_granted_file(args.string("source")?)?;
let input = std::io::BufReader::new(file);
```

Pass `input` to your PNG decoder. The file is read-only. Drop the decoder when you have the pixels so that its handle won’t keep the file alive after `releaseScreens()`.

The overlay uses one scale for all displays. Divide the snapshot width in pixels by the window width in layout units to get that scale. DirectWrite uses whole layout cells for hit testing. The `pointerdown`, `pointermove`, `pointerup` and `press` events report fractional offsets. Finish a drag with the offsets from `pointerup` because the pointer can travel beyond the last move. The bitmap renderer scales coordinates by the displayed frame size. Multiply each offset by the scale and round to the nearest pixel before adding the display origin. At 150% scale, offsets of 0 and ⅔ in the same layout cell identify pixels 0 and 1.

### Save an existing screenshot

To save an existing PNG without opening a picker, run `exact module install screenshots`. In `app.json`, give the app permission to read the source and create files in Screenshots. For this example, set `"grants": ["fs.read app:/data/shot.png", "fs.write screenshots:/"]`. Write `fs.write screenshots:/` exactly as shown, with one space. The file must already exist in the app’s data folder.

```contract
use saveScreenshot from "local/screenshots"

component App:
  mutation result as shape string
  action save:
    send result = saveScreenshot(path="app:/data/shot.png", destination="screenshots:/Shot.png")
  view:
    column:
      button "Save" press=save disabled=pending(result)
      if failed(result):
        text "Save failed"
      else:
        text (result ?? "")
```

Windows supplies the current Screenshots folder on each save, including when it points to OneDrive. Give `destination` a single file name after `screenshots:/`. The result is `"saved"` for a new file or `"exists"` if the name was taken. The first file stays intact. Other errors fail the mutation.

### Mark a region

With [`pointerdown`, `pointermove` and `pointerup`](../interactions.md#track-one-hold), a selection can follow the mouse. Here `Region` is a layer that can lie over the stills above. It also gets the moves outside its box, until the person lets go:

```contract
component App:
  view:
    Region(size=1)

component Region(size: number):
  state held = false
  state left = 0
  state top = 0
  state x = 0
  state y = 0
  action start(e: PointerEvent):
    held = true
    left = e.offsetX
    top = e.offsetY
    x = e.offsetX
    y = e.offsetY
  action pull(e: PointerEvent):
    if held:
      x = e.offsetX
      y = e.offsetY
  action finish(e: PointerEvent):
    held = false
    x = e.offsetX
    y = e.offsetY
  view:
    let wide = max(left, x) - min(left, x)
    let tall = max(top, y) - min(top, y)
    box position="absolute" inset=0 pointerdown=start pointermove=pull pointerup=finish:
      box position="absolute" left=min(left, x) top=min(top, y) width=wide height=tall background-color="#3366ff55"
      text `${floor(wide * size)} by ${floor(tall * size)} pixels`
```

In the page above, add `Region` below `App`, and put `Region(size=size)` after the loop over the displays. The layer takes the press in place of the stills, so make each `button` a `box` without `press`. A region starts at `all.left + floor(min(left, x) * size)` and `all.top + floor(min(top, y) * size)` in the pixels of all displays.

### What is in the picture

The picture shows what the displays show, without the pointer. Hide your own window first, as the page does. A window that [protects its content](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity), as some video players and password managers do, is black or missing. On an HDR display the colors are those Windows gives to programs without HDR. An `image` shows a still of 3840 by 2160. It can show a larger one of up to 16 megapixels if the PNG is at most 32 MiB, and none of 7680 by 4320.

Call `releaseScreens()` on cancel or after a successful copy or save. It closes the module's handles to the last capture without taking a picture. It returns true if it held any stills and false otherwise. Done and Escape wait for the call to finish and hide the window even if the call fails. If saving fails, skip the call so the person can retry.

Windows deletes each PNG in the app's folder under `%LOCALAPPDATA%` when its last handle closes. The next `captureScreens()` call or process exit also closes the handles, even if capture fails or the app crashes. After a power loss, the next capture cleans up any remaining files.

### How long it takes

On a small Windows 11 desktop computer, the page called the module 33 ms after the shortcut. Windows then copies the screen, and the picture is fixed. Microsoft publishes no time for this copy, and it depends on the graphics card and the number of pixels. Saving comes after it: a still of 3840 by 2160 took 105 ms with windows and text, and 470 ms with a photo over the whole display. The person sees the overlay after that.

To time the copy on your own displays, run this in Windows PowerShell. It copies the screen five times, keeps no picture and prints only the milliseconds:

```powershell
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace Win -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[void][Win.Dpi]::SetProcessDPIAware()
$all = [Windows.Forms.SystemInformation]::VirtualScreen
$copy = New-Object Drawing.Bitmap $all.Width, $all.Height
$to = [Drawing.Graphics]::FromImage($copy)
1..5 | ForEach-Object { (Measure-Command { $to.CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size) }).TotalMilliseconds }
$to.Dispose(); $copy.Dispose()
```

## What Windows shows

| Area | Runs | Refused by the check |
| --- | --- | --- |
| Text | Headings, paragraphs with mixed styles, inline links, `press` and `hover`, lists, `sans-serif`, `serif` and `monospace`, [bundled fonts](../styles.md#bundled-fonts), spacing, underline and line limits | `text-transform`, and a `font-family` that starts with a font the app does not bundle |
| Layout | Columns, rows, grids, `scroll`, long lists with `reachstart` and `reachend`, sticky headers and scroll snapping | A scrolling `overflow` that changes with state |
| Fields | Text, search, email, telephone, URL, number and password fields and `textarea` with optional `rows`, any number of them | `markup` and `field-sizing="content"` in a `textarea`, and date, time and color inputs |
| Files | `input type="file"` with `accept` and `multiple` | `webkitdirectory` and `showPicker` |
| Controls | Buttons, checkboxes, radio buttons, switches, sliders, `select`, progress bars, and `details` with a `summary`, `open` and `toggle` | `details` missing `open` or `toggle` |
| Pointer | `press` (use `stopPropagation()` to keep a press or key from reaching an enclosing control), `hover`, and [`pointerdown`, `pointermove`, `pointerup` and `pointercancel`](../interactions.md#track-one-hold) from the mouse | `wheel`, `pan`, `dblclick`, `longpress` and the swipes |
| Pictures | Packaged PNG, JPEG and static WebP, pictures over HTTP, [JPEG photos up to 64 megapixels](#show-large-photos), [HEIC and AVIF photos](#show-heic-and-avif-photos), `symbol:` icons, and SVG whose [shapes follow data](../motion.md#animate-a-drawing) | Animated vectors |
| Documents | [`iframe`](#show-an-html-document) with an HTML file of the app, a `data:text/html` source or a [web page](#show-a-web-page), `reload`, `navigate`, `traverseHistory`, `stopLoading`, the [events of a web page](../contract-grammar.md#frames-and-canvases), and [messages](#exchange-messages-with-a-document) between a document's scripts and the app | The events of a web page on a document of the app, except `navigate` with `sandbox=""` |
| Motion | `transition="none"`, `translate`, `rotate`, [`scale`](../motion.md#animate-a-change-with-transition), a 2D `transform` list and `transform-origin`. Changes appear at once. | Animations, other transitions, 3D transforms, `box-shadow`, `text-shadow` and `filter` |
| Dialogs | `dialog`, alerts, `showModal(id)`, `close(id)` and [hints](#show-a-hint) | Popovers, except a [hint](#show-a-hint) and the menu of an [icon](#put-an-icon-in-the-notification-area) |
| Commands | `copyText`, `openURL`, `saveFile` with text, `setScheme`, [`setLocale`](../contract.md#translated-text), `focus`, `blur`, `scrollIntoView`, `scrollBy`, `close()`, `hideWindow()`, `exitFullscreen()` and [`requestFullscreen()`](../windows.md#show-the-window-full-screen) for the window | `scrollIntoView` with a row number, `openWindow` and other host commands |
| Facts | `exactTime()`, `exactViewport()`, `exactPage()` (whose `platform` is `"windows"`), `exactFrames()` (`updates` and `late` are both `0`), `exactGeometry()` for `scroll.visibleKeys` alone, and `exactSurface()` in an app with a Rust `canvas` | `exactDelivery()`, `exactCanvasPerformance()`, `exactSurface()` without a Rust `canvas`, other `exactGeometry()` fields, and `exactViewport()` orientation or `prefersReducedResourceUsage` |
| Keys | [`keydown`](../interactions.md#keyboard), `aria-keyshortcuts` and [`tabindex`](../accessibility.md#focus) | `keyup`, `keycapture` |
| Canvas | A `canvas` whose Rust drawer is listed under [`surfaces`](../../../@main/contract/reference/APP-JSON.md#packages-and-modules) in `app.json`, with `postMessage`, `message`, `error`, `exactSurface()`, literal `touch-action` (`auto`, `none`, `pan-x` or `pan-y`), `inputmode` (`"text"` or `"none"`), and [saving a PNG](../contract-grammar.md#save-a-picture-of-a-canvas) with `captureScreenshot` and `capture` | A bare `canvas`, a game under `worlds`, `@exact/shader`, `color(…)` arguments, a `canvas` in a transformed box or in an app with `"renderer": "uniform"` or `host.windows.pictureCache`, and `captureScreenshot` or `capture` without a Rust surface |
| Logic | Actions, routes, [TypeScript functions](../typescript.md), which can [send a request](../typescript.md#what-a-function-can-use) in a mutation, and the app's [own Rust](#call-win32), including [GPU canvases](../../../@main/contract/reference/docs/recipes/gpu-module.md). A Contract action can call [`writeImage`](../../../@main/modules/PACKAGES.md#copy-a-picture-by-its-address) from `@exact/clipboard`. A button press can also call [`readImage`](../../../@main/modules/PACKAGES.md#paste-a-picture). | Native views and other `@exact/` package operations |

To hang an awning from its top edge, set the origin there. The stretch and shear leave that edge in place and move the bottom edge about 4.4 pixels to the left.

```contract
component App:
  view:
    box width=200 height=80 background-color="red" transform="skewX(-3deg) scaleY(1.06)" transform-origin="50% 0"
```

The transform moves text, pictures, vectors, children and clips together. Presses and hover follow the drawn shape. For `translate` and `transform-origin`, use a literal or a choice of literals such as `translate=(open ? "12px 0" : "0 0")`. For a conditional rotation, test a boolean or compare a number in state, as in `rotate=(open ? 45 : 0)`. To turn inline text, transform the box around the paragraph. Keep text fields, sliders, `iframe`, `canvas`, scroll views, lists and sticky or fixed boxes outside the transformed box. For a dialog, transform a box inside it.

A field's Enter key, input method and undo work as in other Windows programs. Links to web addresses open in the person's browser. The window follows the system's light or dark setting until the app calls `setScheme`. The system's text size enlarges the whole page, and a contrast theme replaces the app's colors with the person's. A [run-time dial](../forma.md#let-a-person-change-a-dial) recolors text, fills, borders, drawings, tinted pictures, text fields and buttons. Screen readers can read the page and use its controls through UI Automation.

Click a file input or focus it and press Enter or Space to open the system **Open** dialog. Windows reads `accept` each time to build the **Matching files** filter. Try choosing two pictures, then press **Choose CSV instead** and press the file button again. You can switch to **All files** in the dialog, so check the contents before importing.

```contract
component Import:
  state types = "image/*"
  state names = ""
  state problem = ""
  action csv:
    types = ".csv, text/csv"
  action picked(files: Picked[]):
    names = files.slice(0, 64).map(f => f.name).join(", ")
    problem = ""
  action failed(message: string):
    problem = message
  view:
    column:
      button "Choose CSV instead" press=csv testId="csv"
      input type="file" accept=types multiple change=picked error=failed aria-label="Import files" testId="files"
      text names
      text problem
```

Cancel keeps the previous selection. If any copy fails, only `error` runs. Choose up to 64 files at once. The window keeps up to 10,000 files or 512 MiB in all. To [send a file](../typescript.md#send-an-app-file), use the `path` of its [`Picked` record](../contract-grammar.md#records-and-lists) in the same window.

A `progress` bar reports its percentage to screen readers. Without a value, it shows a still ring and reports no percentage.

If a picture needs a token, [declare a source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header). The resource holds the picture in memory. To reuse a thumbnail across launches and token changes, set `host.windows.pictureCache` as in that example and install its program from the clone. `exact setup` does not ask for it.

```sh
cargo install --locked --path host/windows/app --bin exact-windows-picture-cache --features picture-cache
```

For a file you manage yourself, [save the reply to an app file](../typescript.md#save-a-reply-to-an-app-file) from a mutation in `app.ts`. Set a unique `app.id` in `app.json` so the files belong to this app. Give the function a grant for the server and one for the folder.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://photos.example.com
fs.write app:/data/photos`;

export function cover(token: string): string {
  const reply = fetch("https://photos.example.com/thumbs/1", {
    headers: { Authorization: "Bearer " + token },
    exactBodyTo: "app:/data/photos/7/1.png"
  });
  if (!reply.exactBodyTo) throw new Error("Could not load the cover");
  return reply.exactBodyTo.path;
}
```

Show the returned path in an `image`. Here `7` identifies the account. Give each account and picture version its own path, since changing a file under the same name does not update a visible picture. When the token changes, keep showing the same path. Each call downloads the file again. Remove the picture from the page on sign-out. The file stays on disk.

## Show large photos

An `image` can show a JPEG straight from a phone or a camera. Nothing needs to be set. Windows reads it at 1/2, 1/4 or 1/8 of its size, the smallest that still covers the box on the display, and reads it again when the box grows. The layout keeps the size of the original, and the photo is turned as the camera recorded. A PNG or a WebP with an EXIF orientation is turned too.

For network photos, the window shares 32 MiB between downloaded files and decoded pictures. When a reduced picture and its file fit together, the window can show more detail as the box grows without downloading the file again. To make room, it drops older files first, then older pictures. If the pair alone exceeds the budget, the window keeps the picture and downloads the file again when it needs more detail.

| Picture | Largest file | Most pixels |
| --- | --- | --- |
| Baseline JPEG, the usual kind, in color or gray | 32 MiB | 64 megapixels |
| Progressive or CMYK JPEG, PNG and static WebP | 8 MiB | 4 megapixels |

The files of an app's package share 16 MiB. A picture above 4 megapixels uses at most 8 megapixels in the window, so a larger box stretches it. A picture that [a module saved](#call-win32) has limits of its own.

When a picture cannot be shown, its place stays empty and its `error` action runs once. The action's `string` parameter names the limit that the picture exceeds, and `exact dev windows` prints the same reason.

```contract
component App:
  state problem = ""
  action failed(reason: string):
    problem = reason
  view:
    column:
      image "https://example.com/IMG_0001.jpg" width="100%" height=400 object-fit="contain" alt="The lake at dawn" error=failed
      if problem != "":
        text problem
```

## Show HEIC and AVIF photos

An `image` can show a HEIC or AVIF still from the web, or one that the app's [own Rust](#call-win32) saved. Windows decodes it with extensions from the Microsoft Store: the HEIF Image Extensions, and the HEVC Video Extensions for HEIC or the AV1 Video Extension for AVIF.

Not every computer has them. Without them the image's place stays empty and its `error` action runs, so the page can show another picture or a text there. Screen readers still read the `alt`. The rest of the app goes on, and `exact dev windows` prints one line with the reason and the extensions. To show the photo there, decode it [with a Rust crate](#use-a-rust-crate).

A photo from the web can have 8 MiB and 16 megapixels, and Windows reduces its longer side to 1024 pixels. The check refuses a HEIC or AVIF in the app's package, because it cannot know what the person has installed. Package a JPEG, PNG or WebP.

## Show an HTML document

An `iframe` shows an HTML file from the app's folder, such as its terms or a help page.

```contract
component App:
  state ready = false
  action loaded:
    ready = true
  view:
    column gap=12:
      text (ready ? "Terms of use" : "Opening the terms")
      iframe src="pages/terms.html" sandbox="" load=loaded width=480 aria-label="Terms of use"
```

With `sandbox=""` the document runs no script. It loads nothing from the web, and its links lead only to places in it. To open a link in the browser, [take it with `navigate=`](../contract-grammar.md#frames-and-canvases). The file can have 1 MB, with its styles and with pictures as `data:` addresses. Without a `height`, the `iframe` is as tall as its document. `load` runs once for each document.

The check refuses `opacity`, `padding` and `border-radius` on an `iframe`. Put it in a box that has them. While the pointer is over a document, the mouse wheel scrolls the document and not the page, and an open dialog hides the document behind it.

Tab goes into a document and, past its last link, on to the next control of the page. While a document has the keyboard, the app's [shortcuts](#add-a-menu-bar) with Ctrl or a function key work. Escape, keys that type, and Ctrl with A, C, V, X, Y or Z, also with Shift, belong to the document.

The document appears through the Microsoft Edge WebView2 Runtime. Windows 11 has it. If a computer does not, the place of the `iframe` says so and names [the download](https://developer.microsoft.com/microsoft-edge/webview2), and the rest of the app works.

### Exchange messages with a document

With `sandbox="allow-scripts"` and a `message` or `navigate` handler, a document runs its own scripts. With `message`, it can send the app a text. The app sends it one with `postMessage`.

```contract
component App:
  state count = 0
  action moved(data: string):
    let next = data == "move" ? count + 1 : count
    count = next
    postMessage(`Moves: ${next}`, "board")
  view:
    column gap=12:
      iframe src="pages/board.html" id="board" sandbox="allow-scripts" message=moved width=480 aria-label="Board"
      text `Moves: ${count}`
```

`pages/board.html` can be as follows.

```html
<button onclick="parent.postMessage('move', '*')">Move</button>
<p id="score"></p>
<script>
  addEventListener("message", event => {
    if (event.source === window) return;
    score.textContent = event.data;
  });
  parent.postMessage("ready", "*");
</script>
```

The document has no page above it, so `parent` is its own window, and it hears what it sends itself. `event.source === window` tells its own messages from those of the app.

- A message to the app is a string of at most 4096 bytes in UTF-8. The app gets up to 64 of them in a second for each document. Others are lost.
- `postMessage` in Contract names the `id` of one `iframe`. Up to 64 posts wait for documents that are still loading. A post to an `iframe` that is not on the page, or that has `sandbox=""`, is lost.
- `close` runs once, when the document calls `window.close()` or its process ends. No message follows it.
- A new `src` ends the messages of the old document. The posts of the same action go to the new one.

`reload("board")` opens the document again, as it was at first. `load` runs again too.

To open the links of such a document in the browser, [take them with `navigate=`](../contract-grammar.md#frames-and-canvases).

The scripts can use nothing outside the document: no network, no other file, no saved data, no `alert`, no new window and no permission such as the camera. Put scripts and pictures into the HTML file itself.

### Show a web page

An `iframe` can show a page of the web.

```contract
component App:
  state loaded = false
  action ready:
    loaded = true
  action again:
    loaded = false
    reload("status")
  view:
    column gap=12:
      iframe "https://status.example.com/" id="status" sandbox="allow-scripts" load=ready width=600 height=400 aria-label="Service status"
      button "Reload" press=again
      if !loaded:
        text "Loading"
```

- The address starts with `https://`. The app names it, or each one that it can choose from. An address that the app gets from elsewhere, such as from a server, shows as unavailable.
- `sandbox="allow-scripts"` runs the scripts of the page and `sandbox=""` keeps them off. A web page exchanges no messages with the app.
- Give the `iframe` a `width` and a `height`. The page scrolls inside it.
- A person can follow links to other pages in the same place. `load` runs for each page that has loaded. A new window, a download, an `alert`, another program and a permission such as the camera are refused. So is a server's question for a password or a certificate that the browser itself would ask.
- If a page fails, the browser's own error page says why and `load` does not run. `reload(id)` loads the page again that is there now. With `ignoreCache=true` it also asks the server again for what the browser has kept.
- `navigate("status", address)` goes to any `http://` or `https://` address, such as one that the person typed, or to `about:blank`. The page stays as it is when the address is of another kind. `traverseHistory("status", -1)` goes back a page and `1` goes forward, if there is one. `stopLoading("status")` stops a page that is on its way. A new `src` starts with an empty history.
- `currententrychange`, `navigatesuccess`, `navigateerror` and `navigate` tell the app where the page is, its title, whether it can go back or forward, why it failed and which link the person follows. [Frames and canvases](../contract-grammar.md#frames-and-canvases) shows the page of a browser tab with them. The page cannot tell that the app listens. The app gets each address whole, with what its query carries.
- Cookies and other data of the pages stay in the app's folder on this computer, so the app needs an `app.id` in `app.json`.

If the process of a page or a document ends, the place of the `iframe` says that it stopped working. `reload(id)` or a new `src` starts it again.

## Data

- **Small values.** A root `state` or a run-time dial with `persist` keeps its value between launches.
- **HTTP.** A `source` can `GET`, and `POST` or `PATCH` with a JSON body, over HTTPS or to `127.0.0.1` and `[::1]`. A page loads its data with `GET`, or with a [`POST` that only reads](../contract.md#read-a-resource). A request to `127.0.0.1` or `[::1]` can [name the app to a local service](linux.md#name-your-app-to-a-local-service). A page's `GET` can also send `header "Authorization" "Bearer {token}"` with a `token: string` argument. The window supplies `Accept` and follows no redirects. Windows refuses `{secret:…}`, extra headers on `POST` and `PATCH`, and paths relative to the serving origin. Windows never sends a write twice. If the app stops before the answer arrives, the next launch says that the last change may not have been saved.
- **Sample rows.** `local` under `host.windows` in `app.json` serves an address from a file in the app and keeps the person's edits, as [Notes](https://github.com/expo/exact/blob/main/apps/notes/app.json) does.
- **Collections.** An app with a `collection` is refused.

An app that saves anything needs an `app.id` in `app.json`. A built app keeps its data in `%LOCALAPPDATA%\Exact\apps\<app.id>`, and `exact dev windows` keeps separate data in `%LOCALAPPDATA%\Exact\dev\<app.id>`. Opening an app that saves data a second time brings its window forward.

## Call Win32

An app can call Windows itself from a [module of its own](../../../@main/modules/AUTHORING.md). Declare the module's functions in `modules/<name>/module.contract`, and list `local/<name>` under `packages` in `app.json`.

```text
module:
  async computerName() -> string
```

Write them for Windows in one file, `modules/<name>/windows/lib.rs`. The build generates `super::api` from the declaration. It has the trait to implement, a type for the arguments of each function, and `windows_sys`, which is the [windows-sys](https://docs.rs/windows-sys) crate.

```rust
use super::api::windows_sys::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW,
};
use super::api::{ComputerNameArgs, Context, Operations};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn computer_name(&mut self, _: &Context, _: ComputerNameArgs) -> Result<String, String> {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let kind = ComputerNamePhysicalDnsHostname;
        let ok = unsafe { GetComputerNameExW(kind, name.as_mut_ptr(), &mut length) };
        if ok == 0 {
            return Err("Windows did not give a name.".into());
        }
        Ok(String::from_utf16_lossy(&name[..length as usize]))
    }
}
```

In the page, write `use computerName from "local/<name>"` and call it from an action. To fill a resource, declare the function with `read` instead of `async`. The page then asks again when an argument changes.

Functions run on a thread of their own, one at a time, so a slow one does not stop the window. Check `cancelled()` on the context in a long one. Save files under the context's `data_dir()`. An app with a module runs one copy at a time, so two copies never write there. A function can take text, numbers and booleans. It can return one of them or a record, and a record can hold lists, optional values and other records. The app's `app.json` lists what the module may use under `grants`, which on Windows can be `clipboard.write` and `device` lines.

A page can show a picture that the module saved. Let the function answer the file's address, `app:/data/modules/<name>/<file>`, and use it as the source of an `image`. The file can be a PNG, a JPEG, a still WebP or a [HEIC or AVIF photo](#show-heic-and-avif-photos) of up to 32 MiB, 16 megapixels and 8192 pixels on a side, which is enough for a display of 3840 by 2160. A baseline JPEG can have [64 megapixels](#show-large-photos). Finish writing the file before you answer, and give each new picture a new name, because the page does not notice a change under the same name. A file that is missing or too large runs the image's `error` action, and `exact dev windows` prints the reason.

A function declared as a `stream` reports values at any time, for example `stream presses: number latest-value`. It also receives a `Sender` and returns at once, and a thread of its own calls `send`. The page opens the stream as a resource, and a `task` with `change` acts on its values. `send` fails after the page has closed the stream, and `on_close` can wake a thread that waits for something else.

- `lossless(n)`: `send` waits while the page has `n` values to take.
- `loss-tolerant(n)`: `send` does not wait. When `n` values are waiting, the oldest gives way to the new one.
- `latest-value`: keeps only the newest value for the page.

The stream ends when the last sender is dropped, and the resource keeps the last value. The [shortcut module](#hear-a-shortcut-in-any-program) is a complete example.

`exact check windows` reads the declaration on any computer. `exact build windows` and `exact dev windows` compile the file, so they need Rust, the C++ build tools and, for some apps, `clang-cl`, as [Install the tools](#install-the-tools) explains. The build names what is missing. The first build compiles the Windows host and takes several minutes.

## Use a Rust crate

A module can use crates when its provider is in `modules/<name>/rust/` instead of `windows/`. It answers `async` and `read` functions and [sends streams](../../../@main/modules/AUTHORING.md#send-a-stream-from-rust) on iOS, macOS, Android, Linux and Windows. Without a stream, [the same provider also runs on the web](../../../@main/modules/AUTHORING.md#write-a-provider-in-rust).

This one shows a HEIC photo on a computer without the [extensions from the Microsoft Store](#show-heic-and-avif-photos). It decodes the photo with a crate and saves a PNG for the page. In `app.json`, list `local/photo` under `packages` and give the app an `app.id`. Then declare the function in `modules/photo/module.contract`.

```contract modules/photo/module.contract
module:
  read picture(path: string) -> string
```

Write it in `modules/photo/rust/lib.rs`.

```rust
use super::api::{Context, Operations, PictureArgs};
use heic_rs::{DecodeOptions, PixelLayout, decode};
use std::{fs, io::BufWriter, path::Path};

#[derive(Default)]
pub struct Provider {
    saved: u32,
}

impl Operations for Provider {
    fn picture(&mut self, context: &Context, args: PictureArgs) -> Result<String, String> {
        self.saved += 1;
        let name = format!("{}.png", self.saved);
        let png = context.data_dir()?.join(&name);
        save(Path::new(&args.path), &png).map_err(|e| e.to_string())?;
        Ok(format!("app:/data/modules/photo/{name}"))
    }
}

fn save(photo: &Path, png: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let options = DecodeOptions::default().with_layout(PixelLayout::Rgba8);
    let image = decode(&fs::read(photo)?, &options)?;
    fs::create_dir_all(png.parent().ok_or("no folder")?)?;
    let file = BufWriter::new(fs::File::create(png)?);
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.data)?;
    Ok(writer.finish()?)
}
```

Name the crates in `modules/photo/rust/Cargo.toml`. Then run `cargo generate-lockfile` in that folder and check in the `Cargo.lock`, which the build needs.

```toml
[package]
name = "photo"
version = "0.1.0"
edition = "2024"

[lib]
path = "lib.rs"

[dependencies]
heic-rs = "0.2"
png = "0.18"

[workspace]
```

The page asks for the picture and shows the file that the module saved.

```contract
use picture from "local/photo"

component App:
  resource shown = picture(path="C:/Users/me/Pictures/IMG_0001.heic") as shape string
  view:
    main:
      if failed(shown):
        text "This photo cannot be shown"
      elif pending(shown):
        text "Opening the photo"
      else:
        image shown alt="The lake at dawn"
```

The module numbers its files, because the page does not notice a change under the same name. The address `app:/data/modules/photo/` is the folder of its `data_dir()` on Windows and Linux. An `image` takes a PNG of up to 32 MiB, 16 megapixels and 8192 pixels on a side, so reduce a larger photo before you save it.

On Linux the module can also [decode its own files on the image worker](linux.md#show-a-picture-that-a-module-saved) and skip the PNG.

The [`heic-rs`](https://crates.io/crates/heic-rs) crate is written in Rust and has the MIT or the Apache-2.0 license. Exact does not include it. Read the license of every crate that you ship.

`exact build windows` puts the provider in a DLL beside the app's program. Share the whole folder or the zip file that `--release` writes. With `--release --out App.exe`, share just `App.exe`. With `--release`, File Explorer shows `app.version` and the largest square PNG in `icons` of `app.json` on the program.

An installer can check a copy before it replaces an older version. Run the app's program with `--verify`. It opens no window and calls no provider. If a provider's DLL or `app.exact` is missing, or a DLL is not the one from the build, it prints the reason to standard error and ends with exit code 1. A complete copy gives 0. Signing a DLL after the build changes the file, so `--verify` then refuses it.

### Open a dialog over the app's window

A dialog of Windows needs the window that it belongs to. On Windows, `context.app_window()` gives the provider the `HWND` of the app's window, or `None` if the app has none. This provider asks a question with version 0.62 of the [`windows`](https://crates.io/crates/windows) crate and its feature `Win32_UI_WindowsAndMessaging`. The module declares `async ask() -> boolean`.

```rust
use super::api::{AskArgs, Context, Operations};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_YESNO, MessageBoxW};
use windows::core::w;

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn ask(&mut self, context: &Context, _: AskArgs) -> Result<bool, String> {
        let window = context.app_window().ok_or("the app has no window")?;
        let (text, title) = (w!("Start the recording?"), w!("Clips"));
        let answer = unsafe { MessageBoxW(Some(HWND(window)), text, title, MB_YESNO) };
        Ok(answer == IDYES)
    }
}
```

The person cannot use the page until the question is answered, and the module's other calls wait too. A provider for several systems keeps such a call behind `#[cfg(windows)]`.

## Build an app with its own Windows host

These five apps build their own executables with the `exact-windows` crate. Each embeds its plan, enables the Cargo features it needs and supplies its own functions. To try Files, run these commands from the root of the clone on Windows.

```powershell
cargo build --release -p exact-windows --features files --bin exact-files
.\target\release\exact-files.exe
```

| Example | Feature | Binary | What it adds |
| --- | --- | --- | --- |
| Files | `files` | `exact-files` | A folder picker, a text filter, picture previews and `copyText` |
| Player | `player` | `exact-player` | WAV, MP3 and MP4 playback, sliders and Windows media controls |
| Sheet | `sheet` | `exact-sheet` | Text fields, TypeScript functions, saving a text file and a warning before closing unsaved work |
| Chat | `chat` | `exact-chat` | A text field, TypeScript functions and pictures inside the conversation |
| Local Chat | `local-chat` | `exact-local-chat` | HTTP requests to a model server on the same computer |

These examples draw text with DirectWrite. To build Sheet, Chat or Local Chat, follow the [Windows TypeScript build setup](https://github.com/expo/exact/blob/main/host/windows/README.md#calculate-a-table) for the pinned tools (`EXACT_TS_TOOLS_DIR`) and LLVM's `clang-cl` (use the [compiler setting for your processor](#install-the-tools)). In these examples HTTP reaches only `127.0.0.1`.

The [Windows notes](https://github.com/expo/exact/blob/main/host/windows/README.md) describe each feature, a separate forms runner with native text fields and how to write a host for your own app.

## Before you ship

Try the app on the oldest computer you support. By default, Windows draws the page with the CPU, so a very large window full of text costs more there.

An app that sets `"renderer": "uniform"` in `app.json` draws its page with Direct3D 11 instead, on the GPU or, when no suitable GPU driver is available, on the CPU. The host still paints text fields and other form controls with the CPU, and `exact check windows` refuses [a canvas or a transformed box](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) in such an app.

On the boxes, buttons and text that it draws, the uniform renderer shows these [state styles](../styles.md#states). Each change shows at once:

- `:hover` and `:focus-visible` draw `background-color`, `color`, `border-color` and `opacity`, on the element or a named child (`#name:`). `exact check windows` refuses `scale` there. It accepts `box-shadow` and `outline`, but they draw nothing.
- `:active` draws `background-color`. `exact check windows` refuses `opacity`, `scale`, `color`, `cursor` and `#name:` there.
- In a Windows contrast theme, the system's colours replace the colours that these states set. Their `opacity` still applies.

The host has been tried on Windows 11 on x64 and Arm. Windows 10 and signed delivery are still being qualified. Windows does not [show a game in an app](index.md#not-there-yet) yet.
