# LLP 1009: The GPU canvas

**Type:** RFC
**Status:** Partly built: the trait, its test stage, the grid of text cells and the iOS, Android, macOS, Linux, Windows and web hosts
**Systems:** a canvas's drawer (`gpu/surface`); a grid of text cells for one (`gpu/cells`); its adapter to the frame thread (`game/surface`); the build's shader bake (`gpu/bake`); the Apple world table (`apple/world`); the Vulkan library (`game/surface/linux`) and the desktop hosts that load it; the browser's worker (`gpu/surface/web`)
**Related:** LLP 1172 (P9, P11, P12); LLP 1183 D0 to D2; LLP 1187.000 A14; LLP 1221.000 D6
**Governs:** `gpu/surface/`, `gpu/cells/`, `game/surface/`, `gpu/bake/src/surface.rs`, `apple/world/src/surface.rs`, `apple/surface/`, `apple/tool/src/build/surface.rs`, `apple/tool/src/build/surface/`, `contract/cli/src/surfaces.rs`, `cli/src/web_surfaces.rs`, `web/src/world_surface.rs`, `game/os-text/src/apple_glyphs.rs`, `game/surface/linux/`, `host/linux/api/src/surfaces.rs`, `host/linux/src/desktop/surface.rs`, `cli/src/ops/linux/surface.rs`, `host/windows/src/surfaces.rs`, `cli/src/ops/windows.rs`, `apps/surface-meter/`, `apps/surface-terminal/`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1009/rest-draws-nothing` | A surface that returned `Next::Rest` draws nothing until an input, a resize or a wake (D3). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test stage` | holds |
| `1009/one-wake-one-draw` | Wakes before a draw ask for one draw together, and a wake during a draw asks for one more (D4). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test stage` | holds |
| `1009/arguments-once` | A surface gets the newest arguments once before a draw, before a message of the same turn, and not at all when none changed (D3). | `cargo test --manifest-path game/Cargo.toml -p exact-game-surface` | holds |
| `1009/colours-of-the-place` | A surface gets the colour that a box in its place shows, and one new set of arguments when the scheme changes it (D6). | `CHROME_NO_SANDBOX=1 bun test gpu/surface/web/tests/surface-browser.test.mjs` | holds |
| `1009/messages-in-order` | The app gets every message that `send` accepted, in order. The 65th that waits is refused, and `send` never waits (D6). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test args` | holds |
| `1009/wheel-as-one` | Wheel and pinch steps that come before a frame arrive as one of each phase, and take no place from a key (D14). | `cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test surface_link` | holds |
| `1009/contacts-end` | Every contact that a surface heard go down ends with `Up` or `Cancel` (D14). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test input` | holds |
| `1009/android-edits` | A tap on an Android canvas with `inputmode="text"` starts an editor for that mount. It sends drafts, commits and deletions only while the mount owns the focus (D14). | `cargo test -p exact-android --test jvm_regressions app_surface:: -- --include-ignored` | holds |
| `1009/keys-in-order` | A held key repeats its press and has one release, which finds room in a busy frame. Wheel steps with other modifiers stay apart (D14). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test input` | holds |
| `1009/android-keys` | On Android a surface with the focus hears each hardware key with its layout text and modifiers. Back, the volume keys and chords with Meta stay with Android, and Control+Tab leaves the canvas (D14). | `cargo test -p exact-android --test jvm_regressions app_surface:: -- --include-ignored` | holds |
| `1009/web-keys` | On the web a key has its layout text and modifiers in the cases of `1009/android-keys`, a wheel step its modifiers, and a pointer its kind (D14). | `CHROME_NO_SANDBOX=1 bun test gpu/surface/web/tests/surface-browser.test.mjs` | holds |
| `1009/windows-keys` | On Windows a key, a wheel step and a pointer say what they say on the web. `1009/linux-canvas` checks the same on Linux (D14). | `cargo test -p exact-windows --lib --features canvas-capture surfaces` | holds |
| `1009/loss-redraws` | After a device loss `device` runs again and the picture is the same (D3). | `cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test metal_surface` | holds |
| `1009/canvases-apart` | Canvases of one name each get their own arguments and send their own messages, removing one leaves the others, and a fifth is refused by name (D18, D19). | `cargo test -p exact-macos --test surface_panes` | holds |
| `1009/cells-upload-changes` | A grid uploads its changed rows and no others (D12). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-cells --test grid` | holds |
| `1009/visible-rows` | A grid sends only the visible text to an active reader, at most once a second, including the last change before rest (D15). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-cells --test grid` | holds |
| `1009/touch-rows` | On iOS each visible row is an element that stays the same when its text changes, and the rows with the cursor or the selection are marked (D15). | `cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test touch_rows` | holds |
| `1009/cells-keep-their-glyphs` | No cell shows the glyph of another, however many characters pass (D13). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-cells --test grid` | holds |
| `1009/glyphs-by-name` | A surface draws in the font that it names: the system's monospaced one, whose ASCII characters are all as wide as its metrics say, or one that the Contract declares (D11). | `cargo test --manifest-path game/Cargo.toml -p exact-game-os-text apple_glyphs` | holds |
| `1009/linux-canvas` | On Linux a surface draws in the size and place of its canvas, hears the wheel, a press, keys with their text and a message, and answers through `message=` and `error=`. In ten seconds at rest it draws nothing and the window gets no picture. Four terminals run beside a live Rust query, each with its own lines, size and rest, and a fifth says why it does not (D3, D16, D18). | `xvfb-run -a -s "-screen 0 1280x1024x24" dbus-run-session -- python3 host/linux/trials/gtk/surface_test.py "$EXACT"` | holds |
| `1009/linux-canvas-wayland` | On Wayland, at scales of 1, 1.25, 1.5 and 2, a surface has the monitor's pixels, each drawn in one pixel of the monitor, and hears a press in the pixel under the pointer. After a change of scale or of its place it is right again. At rest and without opacity it draws nothing and asks for no frame. In a minimised window it draws only the single frames that the shell asks for (D3, D16). | `python3 host/linux/trials/gtk/surface_wayland_test.py "$EXACT"` | holds |
| `1009/web-rests` | In a browser a surface at rest asks for no animation frame, and one without WebGPU tells `error=` once (D17). | `bun test gpu/surface/web/tests/surface-browser.test.mjs` | holds |

## Summary

An app that is not a game declares a `canvas` in Contract and draws it in Rust with its own
shaders. The case that sets the bar is a terminal: 200 by 60 cells, up to 120 Hz while output
streams, and no work at rest. An app without such a canvas ships the same bytes (P9).

The [authors' page](../contract/reference/docs/recipes/gpu-module.md) shows a whole app.

## 1. The trait

**D1. The app implements `Surface`, from a crate that depends on `gpu/device` alone.** `app.json`
names the type for each canvas surface: `"surfaces": { "meter": "meter_view::Meter" }`.

**D2. A host mounts it as a `World`.** The adapter `game/surface` implements the interface that a
game's world has, so `game/mount` paces, sleeps, recovers and presents for both. A second mount
would repeat the hardest code (P11). `surfaces` and `worlds` share one generated table on iOS and
macOS, and an app can have both there. The adapter links no game session. `toolchain/surfaces` reads
`app.json`, checks the canvases and bakes the shaders for every host, as Metal or as SPIR-V.

On macOS and iOS an app can drive a `World` offscreen with `SharedWorld` in
`game/surface`. The app supplies the clock and owns the readers. The Metal target
(LLP 1187 D4.2) supplies completed pictures and bounds their number. A turn with
commands alone still submits them and hands out no picture. Heat lowers the rate and
does not shrink the picture, since the pool has one size.

**D3. Each method has one time to run.**

| Item | When it runs |
|---|---|
| `ARGS`, `PIPELINES` | The build reads them, and refuses a `canvas` that passes other arguments. |
| `new(cx)` | Once for each mount. State on the CPU only. |
| `device(gpu)` | After `new`, and again after each device loss. Makes buffers and textures. |
| `args(args, cx)` | Before the first draw, and when a value changed. The latest values win. |
| `input(input, cx)` | For each pointer event, wheel or pinch step, key, edit, focus change and message. |
| `draw(view, gpu)` | Once after any of the above, after a resize or a wake, and when `Next` asks. A draw with no pass leaves the picture as it is. |

- `Next` is `Rest`, `At(time)` or `Frame`, at up to 120 Hz.
- `View` has the size in pixels, the scale, the frame's clock and whether the surface has focus.
- `Gpu` holds the declared pipelines and writes a `gpu/device` `Frame`. k bytes written are k bytes
  uploaded.
- When the display skips a picture, the adapter presents it again. The author does not see it.
- On iOS and macOS the page shows through transparent pixels of an app surface. A pass that
  clears to `[0.0; 4]` leaves the page visible wherever nothing draws. The iOS surface opts
  into compositing when it attaches, even when the app uses no appearance styles.

A canvas passes numbers, strings and booleans by name. The build checks each known type against
`ARGS`. Native hosts and the web worker encode a boolean as one byte, 0 for false or 1 for true.
The engine evaluates the arguments of each mounted `canvas` after every turn. The mount holds the
newest set and drops one that equals the last, so a turn that changes none costs the surface
nothing. The adapter hands a set over at the start of a frame, and before each input, so a message
never meets arguments older than the turn that posted it. A surface with `ARGS` draws nothing until
it has them. A Contract edited since the build can pass others; the surface then keeps the ones it
has, and the log gets the refusal.

On iOS and macOS, `captureScreenshot` reads the mounted surface's texture at display scale,
including its alpha channel (LLP 1020.002 D7). The host sends the turn's arguments before it
requests the picture. The frame thread takes requests before arguments and reads after the
draw. A surface at rest keeps its last texture. A hidden or suspended surface cancels pending
reads and refuses new ones. If the display supplies no frame for a requested draw, the
mount cancels the reads waiting for that draw so later requests on other surfaces can finish.
A serial writer saves PNGs off the main thread in command order, even when the surfaces
answer out of order. Each `capture` event names the requested path. Only an app that issues
the command links the reader and writer.

The `canvas` of a game in `worlds` takes no arguments, and the check of each host with games refuses
them by name. A game changes only by recorded inputs, so a value goes in as a message. On the web, a
built game of `web_worlds` takes literal arguments as its start options.

## 2. Ownership and wake-up

**D4. The app's own thread wakes the surface.** `cx.waker()` is `Send` and `Clone`. `wake()` asks for
one frame, however often it is called before that frame, and does nothing after the unmount. The
mount holds one coalesced flag for it, which survives a wake during a draw. `waker.send(text)` sends a
message from that thread. A title or the end of a connection arrives there, and not with an input, and a
hidden surface has no draw that could pass it on.

**D5. The mounted surface owns its state, on its own frame thread.** Nothing is process-wide (P12).
The state lives as long as the `canvas` node. While hidden it stays and draws nothing. A surface has
no save file, since two surfaces of one name would need one lock (LLP 1187.000 A14).

**D6. Bulk data stays out of Contract.** A terminal's crate opens its connection, parses the bytes and
keeps the scrollback. Contract passes settings in and hears events.

- **In:** `surface=name(arg=value)` for settings, and `postMessage(text, name)` for events, within the
  mount's queue of 64 entries and 64 KiB.
- **A colour** is `surface=name(arg=color("…"))`, with a token, a colour role or a CSS colour as a
  literal. The app resolves its own tokens, and the surface receives four 8-bit sRGB numbers. The plan
  keeps the token's name as the argument's text and marks the argument in `surface_colors`, a table
  that only such a plan has. The host resolves the text for the canvas's place, so the nearest
  `color-scheme` and `setScheme` count, and a changed result is a changed argument. On iOS and macOS the
  surface view supplies its appearance and system colours when the session reads the arguments.
  The host compares the resolved bytes before waking the drawer. On Android the
  engine's scene gives the scheme and the palette gives the roles. On Linux both come from the
  palette that paints a box in the canvas's place. On the web each colour is a
  registered custom property in the style of the canvas. The browser resolves it, and its transition
  tells the page of a new value. `AccentColor` is the nearest `accent-color`, else the design's colour
  for it, else the system's. On Linux a surface and a box take the
  desktop's accent only inside `accent-color: auto`, and elsewhere show the fallback blue. An Android or Linux box whose design sets `AccentColor` does not follow the
  nearest `accent-color` yet, so there the canvas can differ from it. A colour is no value of Contract, so it cannot travel through state as
  text. A token that follows a mode or a dial is refused, as is every colour on Windows.
- **Out:** `cx.send(text)` runs the action of `message=` for each text, in order. The queue holds 64
  messages and 64 KiB; a full one answers `Err(Full)`, since a frame thread that waited for the app
  would hold up its own drawing. `cx.publish(json)` keeps only the newest object, which
  `exactSurface(name)` reads.
- **Failure:** an error at run time ends the surface, not the app, and runs the action of `error=` with
  the reason, after every message that the surface sent.

A message or a failure also reaches a canvas behind another page, as a module view's does (LLP
1172.023.000). It waits while the host shows no page that it could name.

**D7. An edit to Rust or WGSL rebuilds the app and restarts it.** An edit to Contract keeps the surface
mounted while its `canvas` node survives.

**D14. A device that moves without pause cannot fill the queue.** Hover, wheel and pinch steps wait
beside the mount's queue, one of each phase: deltas add up, scales multiply, and the newest hover
stands. Wheel steps add up only with those of the same modifiers, because one with Control zooms
where a plain one scrolls. A scroll and the momentum after it stay apart. A third gesture that starts before the surface
heard the second one end goes on with it, so a busy surface finds a few steps.

The moves of a contact keep their places in the queue, since a drawing needs each, and leave the last
16 free for the ends of presses and keys. A surface that hides or loses its window hears `Cancel` for
each contact that is down. A surface starts visible. After releasing held input it hears
`Visibility(false)` once when it hides, then `Visibility(true)` once when every reason for
hiding clears. The web combines document visibility with viewport intersection. Native mounts
combine window visibility with app suspension.

A gesture that starts on the canvas is the surface's, also inside a page that scrolls.
`touch-action` leaves directions to the page. For example, `pan-y` leaves up and down to the page,
and `auto` leaves all four. On macOS, a trackpad can start at rest. The first movement decides
who receives the start, the rest of the scroll and its momentum. A wheel step decides for itself.
Check `a_surface_hears_the_mouse_the_wheel_and_a_pinch`.

On Android, a mounted canvas receives points through the same projection as a local tap.
The topmost canvas under the mouse or pen receives `Hover`. Moving onto another element or out of
the view sends `Leave` at the last local point. Hover leaves keyboard focus unchanged. A page
scroll cancels its contacts on the first move the scroller takes. Until then the scroller alone
watches the touch, and no element around the canvas is pressed. Back, a hidden window, and a page,
dialog or sheet over the canvas cancel the contacts too. During a predictive back the surface takes
no new touch. When the surface loses the focus, its held keys are released once. The frame thread
takes up to 256 queued contact samples, reserving the last 16 slots for releases.

`Pointer.kind` distinguishes a finger, mouse and pen even on contact zero. On Android,
each contact keeps its `MotionEvent` tool and press button through release or cancellation.
A stylus and its eraser both give `Pen`. The two barrel buttons act like the right and
middle mouse buttons. Hover and leave keep the pointing device and carry no press button.
The event supplies the modifiers.

A key has the `code` and the `key` of a `KeyboardEvent`. Every host fills `key`
and the key and wheel modifiers. On Apple hosts the layout supplies text, including composed
characters. An accepted touch on an interactive iOS canvas asks for keyboard focus.
A shader takes no keys. Losing first responder releases held keys in typing order
without ending active contacts. Hiding, suspension and window focus loss also clear
the host's held keys so a later release passes on. Control and Command keep
their flags and use the shortcut letter. Named keys and Apple function-key characters
give no text. A refused press stays with the responder chain. Option drops out
when it selects a character. AppKit keeps Shift in the comparison string. UIKit
removes it, so the comparison uses uppercase letters and US shifted symbols. An empty layout result on a printable press gives `Dead`.
Check `a_canvas_hears_text_and_shortcuts`.

`repeat`, and the `key` of a release, come from the keys that the surface already holds, on every
host. On Android, iOS and macOS keys and edits wait together beside the mount's queue.
The drawer hears them in order even when two keyboards are in use. A press takes one of 63
places, and the release of a press that was taken always has room. A press that arrives before the
surface hears of its focus or its window waits for them, but not past the next loss of focus.

On Android, when Alt chose the character, as AltGr does, the key has no `alt`. An accent joins the next
character that the surface takes, and never a chord. Backspace, Escape and Enter discard the accent.
The surface hears Tab, and Control+Tab moves the focus.

On Linux `GtkIMContextSimple` joins accents and the sequences of the Compose key, and hears no
chord. A key without a character, such as Escape, takes the accent back. On Windows the text is what
`TranslateMessage` made of the press. A chord makes none, so `ToUnicode` answers the letter that the
layout has without Control and Alt. Windows sends AltGr as Control and Alt, and a key that typed
something with both has neither, on its press and its release. A browser gives the `key` itself, and
Option on a Mac counts as AltGr there. None of the three passes on the drafts of an input method.

On Linux GDK names the pointer's device, and Windows signs the mouse messages that it makes from a
finger or a pen.

On iOS and Android, a tap on a surface with `inputmode="text"` opens the software keyboard.
The page makes room as it does for a field. On Android the page scales the last buffer to the
canvas while the keyboard moves. Vulkan resizes once when the motion ends.

On macOS the focused text surface gives the key to `NSTextInputContext` first. Its
`NSTextInputClient` takes marked text, insertions and deletions. On iOS the surface is
a `UITextInput`. Shortcuts take the physical key path except when the Mac input method
uses one during composition. AppKit can mark part of the draft. Its next replacement
without an explicit range replaces only that part. A key that yields an edit produces
no second character. `Waker::set_text_cursor` gives the top of the caret and the
line height in canvas points. AppKit needs the rectangle in screen coordinates and UIKit
in the view's coordinates. AppKit keeps the candidate anchor inside the canvas during
a resize. Only the latest position matters. When the drawer moves the
caret, the focused surface invalidates AppKit's coordinates or tells UIKit's input
delegate that the selection moved. UIKit also hears when the host cancels marked text.
Switching to `inputmode="none"` on iOS leaves the surface with physical key focus.

On all three hosts the drawer owns the document and cursor. The input method owns only a
draft. Each `Input::Edit` replaces the draft and its marked range, commits text once or
deletes around the cursor.
Selection, marked text and replacement use UTF-16 offsets. An offset between the halves of
a surrogate pair moves to the start of the pair. Losing focus, even to another element of
the same view, cancels the draft and retires the connection. A tap on a second text surface
keeps the keyboard open. Only an app with a text surface links the editor. A world canvas
alone selects neither the editor nor keyboard motion. Up to 64 edits and 64 KiB can wait
together per mount, with the last slot reserved for cancelling a draft.

**D15. The canvas's accessible name is its `aria-label`.** A picture has one value, the newest text of
`cx.describe`. On iOS a canvas with elements inside it gives those instead, because an element hides
its children there.

On Android an accessibility service starting or stopping wakes the mounted surface. The page
exposes the latest text on the canvas node and signals a change only for a visible node of the
same generation. The polite live region lets a reader finish speaking first.

For a grid on iOS and macOS, VoiceOver or Switch Control starting or stopping wakes the surface.
While either runs, `Grid::upload` describes the visible rows and the selection or cursor. It sends
at most one update per second. If a change must wait, the grid asks for a frame at the deadline,
so the last change arrives even if output stops. A reader that stops and starts again gets the
rows at once. The text uses the same 65,536-byte limit as `cx.describe`. On iOS the canvas groups
the lines for reading one by one. On macOS a single text element answers line and range queries in
UTF-16 units.

## 3. Shaders

**D8. There is one WGSL source, and the build compiles it.** The build compiles the surface's crate for
the build machine, reads `PIPELINES`, bakes the platform's shaders with `gpu/bake` and puts them in the
generated table. The author runs nothing. The crate must therefore build on the build machine, which
`cargo test` needs too.

**D9. A native release build holds no WGSL.** There `wgsl!` expands to the file's name alone, and the
baked bundle gives each pipeline's shader key by the pipeline's place in `PIPELINES`. The list must
therefore be the same for every target. A bundle baked for a list of another length is refused, and so
is a shader that `draw` makes from WGSL.

On the web the browser compiles the WGSL, so the module keeps it, and the build checks each shader
without baking it.

**D10. Render pipelines only.** Compute waits for a user.

## 4. Text

**D11. A surface draws text through the trait `Glyphs`.** It measures a font and draws one cluster in a
family, weight, slant and pixel size, as coverage or in colour. `gpu/surface` declares it and the host
supplies one. `cx.glyphs()` answers one that the surface owns, because `draw` has no `cx`. It keeps at
most 16 fonts and no bitmaps, which belong in the surface's atlas. A `Stage` draws every cluster as a
box, so that a test does not depend on the fonts of its machine. An app may bring its own.

On Apple platforms `game/os-text` implements it with Core Text:

- `ui-monospace` and `system-ui` come from
  [`UIFont`](https://developer.apple.com/documentation/uikit/uifont/monospacedsystemfont(ofsize:weight:))
  or [`NSFont`](https://developer.apple.com/documentation/appkit/nsfont/monospacedsystemfont(ofsize:weight:)),
  since Core Text names no monospaced system font.
- A `font` of the Contract comes from its file in the bundle. The build writes the plan's faces into the
  generated table, because the name in the file need not be the declared one.
- Any other name is a font that the device has, or else `system-ui`.
- The nearest face is the one with the right slant, then with the nearest weight. A style without a face
  is not imitated, as in the app's text.
- A character that the font lacks comes from Core Text's fallback fonts. One that no font has gives no
  bitmap, and the grid leaves its cell blank.

On Android the surface's frame thread measures `0` and draws each cluster with the same `Paint`.
The font size includes the display density. The activity shares its font registry with its surfaces.
Android supplies installed faces and fallback. An unmapped character leaves the cluster blank.
If the view is gone or the call fails, measurement uses the same box as a `Stage`.
A white mask gives coverage. Other ink keeps
the premultiplied RGBA pixels from `Canvas`. Each grid upload draws at most 64 new clusters,
so a cold grid of 80 by 24 cells repeating 94 printable characters fills in two uploads.
An unfinished row keeps its places and asks for the next frame. A full atlas waits for a change.

In a browser a 2D canvas in the surface's worker draws the text. The worker does not see the page's
fonts, so it loads the Contract's faces itself before `new`. A browser imitates a style that a family
lacks, so the worker picks the nearest face by the rule above and asks for that face's own style.

The host hands the source over at run time, so every app with a surface links it, which is 12 KB of code.

On Linux `game/surface/linux` implements it with Pango, as the rest of the window's text. The window loads
no `font` files, so neither does a surface.

**D12. `gpu/cells` is a grid of text cells for any `Surface`.** The 2D canvas is no short cut to one: a
text operation for each cell would be about 2 MB a frame. The surface lists the grid's two pipelines
beside its own and paints the grid in its pass.

- A cell has 16 bytes: glyph, foreground, background and flags. The flags that LLP 1211.002's packed cell
  has too are the same bits.
- One instanced draw covers the backgrounds and one the glyphs. Both read the same buffer.
- The rows are a ring in that buffer. At 200 by 60 cells a full screen uploads 192,000 bytes and a uniform
  of 128, a changed row 3,200, a new line one row and the uniform, and a scroll by pixels the uniform alone.
- A steady cursor asks for no draw. A blinking one asks for two a second, and for none without focus.
- U+2500 to U+259F are drawn as shapes of the cell's exact size, so that they meet at its edges.

**D13. The atlas has places of one size, and a place on the screen is never reused.** One texture holds
coverage and grows to 2048 by 2048 pixels; one holds colour and grows to 1024 by 1024. A place counts the
cells that show it. When a texture is full, the place that has been off the screen longest is reused. When
the screen shows every place, a further glyph stays blank until one leaves. A wide character takes two
cells and two places, so every place has the same size. The shader reads whole pixels, so the places need
no gap between them.

## 5. Hosts

| Host | State |
|---|---|
| iOS, macOS | Built. A view in the canvas's node, arguments, fingers, mouse, wheel, pinch, keys, input method edits (D14), focus, `postMessage`, `message=`, `error=`, `exactSurface`, the described text and glyphs. iOS gives no momentum after a scroll with a trackpad. |
| Linux | Built for the GTK window (D16). As iOS and macOS, except that glyphs come from installed fonts alone and input methods send no drafts. |
| Web | Built. A worker for each canvas. Input methods send no drafts. The browser gives no phase and no momentum of a scroll, and no pinch of a trackpad in Safari. |
| Android | Built from API 30, the level that a game needs. Vulkan presents to a `TextureView`. The main page draws it at the displayed canvas size, in paint order and inside the same clips as stacked video. Android refuses a surface in a dialog or sheet. An empty canvas keeps its state. A dimension above the device texture limit or 8192 pixels ends the surface and raises `error=` once. Only a new mount can restart it. It has arguments, `postMessage`, `message=`, `error=`, `exactSurface`, contacts, pinch, wheel, mouse and pen hover and, after a press, physical keys with their layout text and modifiers. The canvas is a polite live region with its label and newest description. It draws glyphs (D11). A tap with `inputmode="text"` opens the software keyboard for text and composition (D14). An app has `surfaces` or `worlds`, not both. |
| Windows | The packaged window uses the Vulkan library of D16. It sends arguments, mouse input, wheel steps, physical keys, focus and messages. It delivers records and failures. DirectWrite selects glyphs from installed fonts. The accessibility tree uses the canvas label. |

On Windows the build writes `surface.dll` beside the app and links its digest into the app's
program (LLP 1271.008). The program verifies the library before opening the window. Each mounted
canvas has its own thread and device. In both the software and Direct3D paths the painter places
its latest picture in document order, clipped as an image. The program of an app without these
canvases links neither the worker nor the library.

On the Windows frame thread, `Cx::open_granted_file` takes an `app:/data/` address.
The window opens the file under the app’s data folder with the same `fs.read` grants
as the file viewer. The Windows V2 open entry gives the drawer a callback that transfers
one read-only handle per successful call. It returns `INVALID_HANDLE_VALUE` for a missing
grant and null for other failures, including an empty name. A drawer test can supply
its own opener with `Stage::set_file_opener` before passing arguments.
A capture stays on disk until the module and
all readers close their handles (LLP 1271.008 D10).

On Windows only a plan that calls `captureScreenshot` links `canvas-capture` and keeps a
second copy of the surface pixels. The host binds the canvas node and generation when it
takes the command from the displayed revision. Before asking for pixels, the host checks
the app write grant and compares the clip with the layout size. It queues the read after the turn sends
its arguments. A draw answers only the reads queued when it took its inputs.
At rest the worker shares the last RGBA picture of the same pixel size. Suspension and
unmount cancel pending reads. Off the window thread, the writer converts premultiplied
pixels to straight alpha and atomically replaces a file under `fs.write`. The writer opens
the destination folder before waiting for pixels and scales a clip from layout units to
the physical drawing. A refused grant reports `NotAllowedError`. A missing folder or a
failed write reports `UnknownError` with the cause. The app supplies any subfolders below
the three app roots. The writer wakes the window for each result in order. Only the requesting generation receives
`FrameCapture`, including on failure. A failed draw cancels reads even when the window
has no room for another message.

A press focuses the canvas. Windows accepts `inputmode="text"` and `inputmode="none"` on a
surface. Neither hint opens a software keyboard. The drawer hears physical keys, including Tab.
Ctrl+Tab and Ctrl+Shift+Tab leave the canvas in either direction. A failed canvas takes no input or focus.
The page's pointer and `keydown` handlers still run. A wheel step goes only to the drawer unless
`touch-action` leaves that axis to the page. DirectWrite shapes each cluster on the surface thread.
Direct2D draws its colour layers on transparent black. A white glyph gives the drawer an alpha
mask to tint. A coloured glyph gives it premultiplied RGBA. If the font or bitmap cannot be
created, the glyph stays blank.

**D16. On Linux the surfaces are a library beside the app.** The window's program comes from the
toolchain and cannot link the app's crate. `exact build linux` therefore compiles the crate and its
SPIR-V to `surface.so` and writes the digest of that file into the app, which the window checks before
it loads the file. The window and the library meet at a versioned C interface, as for a game (LLP
1231.000 D11). The surface draws on a Vulkan device of its own, on its own thread, and hands the window
a copy of the pixels in the canvas's physical size. A surface at rest hands over nothing.

An app may have such canvases beside its live Rust queries (LLP 1231.000 D28), its own modules (LLP
1231.000 D29) or a device-local collection. A change to the collection's rows leaves the surfaces as they
are: each lives as long as its canvas. An account's collection has none yet, because its window shows
several sessions, in which two canvases can have the same node. The worker of the queries is a file of its own beside `surface.so`, and the presenter that
the build links for a module opens `surface.so` as any other does. It uses the system's `dlopen` and no
crate for that, so such an app needs no other lock file of the SDK.

At a scale such as 1.25 a canvas can start between two pixels of the monitor. The window draws the copy
from the nearest pixel on and does not resize it, so a line of one pixel stays one. A pointer's place
counts from there too. The copy can therefore reach up to half a pixel past the canvas, and the window
cuts it only where the app clips.

**D17. A browser runs a surface in a worker, over `gpu/ring`.** `gpu/surface/web` is a WebAssembly host
for any `Surface`. It drives `Runner` itself, because the mount of D2 paces a native frame thread and
would bring the games' session with it.

- `exact build web` links the surfaces of one app into one module, in the order of their names, and a
  canvas's options say which one it is. The files are published under the digest of their contents.
- The worker and the module load when the canvas first meets the screen. The worker presents to the
  canvas through an `OffscreenCanvas`, and asks for no frame while the canvas is off the screen or has
  no size, or while its page is hidden.
- On a faster display the worker leaves out the updates that would take `Next` past 120 Hz. A frame for
  an event, a resize or a wake does not wait, because it shows what a person just did.
- `session_new` only allocates. `open` then mounts the surface, because the glue of wasm-bindgen takes
  the module's exports after it is instantiated, and `new` may call it.
- The publisher runs no compiler, so the CLI hands it a function that runs Cargo, on a crate that it
  writes under the app's `target`. Cargo lists the sources of a build that passed. After one that failed,
  `exact dev` watches the surfaces' crates and every local crate that they take.
- A crate that uses wasm-bindgen gets that tool's glue beside the module. Another crate needs no tool.
- An app that mounts no surface publishes the bytes that it had.

## 6. Several surfaces

**D18. Up to four surfaces run in a session on Android, iOS, macOS, Linux and Windows, each with its own device and thread.**
The view that would be the fifth ends with a reason that names it, and `error=` hears it. It does not
start when another leaves, as no ended surface does. An ended one leaves its place to another. The host
counts the running surfaces among the session's views, so nothing is process-wide. On Android and Linux the window
hears which canvases a turn of the app removed before it mounts the new ones, so a pane can take the place
of another in one turn. A browser gives each canvas a worker without a limit, where several have not been
tried. In the iOS simulator each one more adds 3 to 4 MB
to the app's memory, and about 2 s of CPU time to a minute in which every cell of 200 by 60 changes in
each frame. Four then draw 3 % fewer frames than one, and at rest none wakes the app (the recipe
`gpu-module` has the table). A device that they share would save little of that, so it stays deferred
(LLP 1221.000 D6). A phone with a 120 Hz display is not measured.

**D19. Canvases of one name are apart by their nodes.** Arguments, input, `message=` and `error=` belong to
the canvas. `postMessage` and `exactSurface` go by the name, because the Contract calls them outside of a
canvas: every canvas of the name hears the message, and the record is the newest that one of them published.
An app that wants two records gives the type two names.
