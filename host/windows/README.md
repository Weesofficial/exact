# The Windows desktop host

To develop an app for Windows, use `exact check windows`, `exact dev windows` and
`exact build windows` ([guide](../../docs/site/pages/platforms/windows.md),
[LLP 1271](../../llp/1271-windows-as-an-app-target.research.md)). Those commands copy a
prebuilt program from [`app/`](app). [`api/`](api) decides which apps it accepts.

This page covers the library under that program, and the executables that are each
built for one app. The host runs a compiled Contract plan in one resizable window. It
uses the shared engine and defaults to the CPU painter. The Windows x64 developer toolchain and this
app host have separate release criteria.

For remote checks, [reuse one SSH connection](../../llp/1197.001-reusing-ssh-for-windows-tests.research.md)
for the build, tests and file transfers. Wait on Windows. Interactive
tests need the signed-in desktop and run one at a time. Record
[private desktop and foreground results separately](../../llp/1197-the-windows-host-in-exact3.rfc.md#d7-native-windows-msvc-ci-by-capability-class-and-m3-platform-order).

## Draw a canvas with an app surface

Name the Rust type in the app's `surfaces` table and put a `canvas` at the point where the
picture belongs. The [meter](../../apps/surface-meter/) builds its drawer in the app crate.

```contract
canvas surface=meter(level=level) message=heard error=failed width=320 height=48 aria-label="Input level"
```

Build on Windows x64 with Cargo, the Windows SDK and the C++ build tools. For shaders put
`spirv-val` from SPIRV-Tools 2025.1 or later on the path or set `EXACT_SPIRV_VAL` to its location.
Ship `surface.dll` with the program and `app.exact`, or use `--release --out Meter.exe` to embed both files. Each canvas draws on a Vulkan device,
including when the window uses software painting. Use `error=` to show the reason if the
device cannot open. A press puts the keyboard on that canvas. Wheel turns go to it unless
its `touch-action` leaves that direction to the page.

Tab and Shift+Tab stay with the canvas. Use Ctrl+Tab to move to the next control and
Ctrl+Shift+Tab to move to the previous one. The page can listen for `keydown` and pointer
events on the canvas while the drawer handles the same input. A failed canvas releases
focus and takes no further input. DirectWrite uses installed fonts for surface text.
Colour emoji keep their colours. Other glyphs take the ink of the cell.

To check both presenters, set `EXACT_SURFACE_SAMPLES` to an absolute output folder.
In each of `apps/surface-meter` and `apps/surface-terminal`, run
`exact build windows --out "$env:EXACT_SURFACE_SAMPLES\software"`.
For the second build only, add `"exact-windows/surface-readback"` to the `surfaces` feature
in `host/windows/app/Cargo.toml` and use `--out "$env:EXACT_SURFACE_SAMPLES\d3d"`.
This test feature selects Direct3D with WARP and lets the test read the app's back buffer.
From the checkout root in a signed-in session, run the following command. The windows
open on a private desktop.

```powershell
cargo test -p exact-windows --test window desktop::surface::seeded_a_surface_draws_on_a_private_desktop -- --ignored --exact
```

## Open one compiled plan

The checkout's own Hello builds differently, into one executable. From `apps/hello`
in the checkout that built the CLI, use Windows x64 MSVC with the Windows SDK and
Cargo dependencies cached locally.

```powershell
exact build windows --plan --json
exact build windows
.\.exact\build\windows\Hello.exe
```

Copy just `Hello.exe` to run it elsewhere. It contains the compiled plan.
Use `--out DIR` to choose another output directory. The executable is
unsigned and for local development only. A blocked plan lists prerequisites
and builds nothing. Installed toolchains and release builds of Hello remain blocked.

For a plain preview of a compiled plan with the Contract compiler and
the small runner, run these commands in your app directory.

```powershell
contract build app.contract --target windows -o app.plan
exact-windows app.plan
```

These apps call Windows directly, so each has its own executable.
Each guide below includes the build command.

| App | Edit the interface | Edit the logic |
| --- | --- | --- |
| [Notes](#open-a-markdown-note) | [Search](../../apps/notes/document/search.contract) | Contract |
| [Files](#browse-a-folder) | [Folder view](../../apps/files/app.contract) | Contract |
| [Sheet](#calculate-a-table) | [Grid](../../apps/sheet/app.contract) | [Formulas](../../apps/sheet/app.ts) |
| [Chat](#read-a-conversation-offline) | [Conversation](../../apps/chat/app.contract) | [History](../../apps/chat/app.ts) |
| [Local Chat](#ask-a-local-model) | [Draft and review](../../apps/local-chat/app.contract) | [Transcript](../../apps/local-chat/app.ts) |
| [Player](#play-local-audio-and-video) | [Playback](../../apps/player/app.contract) | [Review](../../apps/player/review.contract) |

For apps with an `app.ts`, [set up the TypeScript tools](#use-a-typescript-function).
Run the same build command after editing. If the build fails, look for
the app path in Cargo's output. For example, this error points to line 3,
column 10 of the Contract file.

```text
apps/local-chat/app.contract:3:10 [type-unknown-name] unknown name `missingValue`
```

To split Windows text in Contract, write `"\u000d\n"` for CRLF.
The string `"\\r"` matches a backslash followed by r.
[Chat](../../apps/chat/app.contract) handles CRLF, LF and CR while
keeping the original message for copying.

Windows checks the whole plan before opening a window, including
hidden branches. It supports [dragging plain text](#drag-text-to-an-editor)
from a packaged link. The [Notes editor](#drop-text-into-a-note)
can accept plain text. Windows plans cannot declare drop handlers.

## Name a display window

Put one `head` directly inside the root column or row. Bind its
`title` to the whole caption you want users to see in the task
switcher. For example, [Player](../../apps/player/app.contract)
uses the current track.

```text
      head title=(track.title == "" ? "Player" : `${track.title} — Player`)
```

Keep the head mounted. Only the title is supported. An absent or
empty title, a null character or more than 4,096 UTF-8 bytes gives
the window the default title, **Exact**.

[Files](../../apps/files/app.contract) includes the path within the chosen
folder. [Sheet](../../apps/sheet/app.contract) marks applied changes as
unsaved until you undo them all. Typing a draft leaves the title alone.

## Toggle full screen

Enable `full-screen` on `exact-windows` and set `Sources::FULL_SCREEN`
to true. Press F11 with the display focused to fill its monitor.
Press F11 again or Escape to restore the window. A maximized window
returns maximized. The host keeps the same window and resizes its
content. A native input keeps its own keys. Finish a pointer drag
before switching.

## Protect a draft on close

Enable `before-unload` on `exact-windows`. Put one `beforeunload` listener
on the permanent root view. The app decides whether to keep the window
open. In [Sheet](../../apps/sheet/app.contract), the action calls
`preventDefault()` when the table has edits or the draft has changed.
It focuses **Keep editing** and leaves the native input mounted.
The **Discard and close** button calls `close()` to exit directly.

Check the decision in the action that calls `close()`. Withdraw the offer
when an edit arrives. Windows checks the native draft revision again
before exiting. Finish text composition or a save before retrying Close.
This hook covers ordinary window close requests. A crash or Windows
shutdown can still lose work.

## Share the title bar with the page

Enable the `titlebar` feature, which selects DirectWrite text, and set
`COMMAND_BUTTONS` and `TITLE_BAR` to `true` in your
[`Sources` implementation](chat/service.rs). The page then starts at the top of
the window, as in [Local Chat](../../apps/local-chat/app.contract). A build with
`quads` or `warp` keeps the usual title bar. Windows still draws and handles its
own Minimize, Maximize and Close buttons. On Windows 11 they sit on the colour
of the page beside them. Earlier versions show a dark or a light frame there.

Drag or double-click the space beside your buttons to move or maximize the
window. Use only named buttons in this row, because the host reads their
places from the buttons it exposes to UI Automation. Leave about 140 pixels
free at the right for the system buttons and eight at the top for resizing.
The taskbar still shows the [window title](#name-a-display-window).

In a signed-in Windows session, compare the shared title bar with the one
Windows reports before the change:

```powershell
cargo test -p exact-windows --features titlebar --test titlebar -- --ignored
```

## Follow the Windows colour scheme

Enable `system-theme` for a packaged display. The native form host,
Files, Player, Sheet and Chat already enable it. Put the light colour
first in `light-dark()`.
For example, Sheet uses `background-color="light-dark(#f4f6f9, #171e28)"`.
Check the foreground and background together. A local
`color-scheme="light"` keeps a subtree light.

With the app open, change the Windows app mode in **Settings →
Personalization → Colors**. The display follows the new mode without
reloading the document. Windows draws the title bar. A dark input or
textarea uses the desktop Field and FieldText colours. Changing the
scheme keeps the native editor and its draft. In Notes, try switching
modes with a few words selected. The page, labels and editing surface
should change together. Native toolbar buttons and menus keep the
colours Windows gives them. In a contrast theme the form uses the
system window and text colours.

## Adjust a value on a slider

Enable `slider` on `exact-windows`. Give a horizontal range input a
label, a numeric value, bounds, a step and room for the thumb.

```text
component Level:
  state level = 4
  action setLevel(v: number):
    level = v
  view:
    column padding=12:
      input type="range" value=level min=0 max=10 step=2 change=setLevel aria-label="Level" width="100%" height=28
      text `Level ${level}`
```

Dragging previews the position locally. Release to commit. Escape
cancels the drag. A committed adjustment dispatches `input` and then
`change` with the value rounded to the step. Update the bound value
in your handler. Use `change` alone for work such as a media seek.
The focused slider takes the arrows, Page Up, Page Down, Home and
End before other unmodified shortcuts. Each key press makes one
adjustment.

For Windows UI Automation, enable both `slider` and `button-access`.
Set these two constants in your [`Sources` implementation](player/main.rs).

```rust
const COMMAND_BUTTONS: bool = true;
const RANGE_CONTROLS: bool = true;
```

Find **Level** by name and read its [RangeValue](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-implementingrangevalue)
pattern. A request for 5.8 should produce 6 in this example.
Wait for the value change or read it back after presentation.
An accepted request can expire if the control changes before delivery.
A drag only updates the accessible value on release. The client
can request keyboard focus independently.

Give the slider a new key when its target changes. In
[Player](../../apps/player/app.contract), **Volume percent** stays
with the window. Find **Playback position in seconds** again after
each track change or replay. Check that it is enabled before seeking.

## Expose command buttons to Windows UI Automation

Enable the `button-access` feature and set `const COMMAND_BUTTONS: bool = true;`
in your [`Sources` implementation](player/main.rs). Give each Contract
button a visible title or an `aria-label` that describes the action.
For example, [Player](../../apps/player/app.contract) names the speed
button **Change speed. Normal**. Invoking it changes the name to
**Change speed. 1.25 times** on the same element.

When a button confirms a choice, give it a new key each time the choice
changes. [Local Chat](../../apps/local-chat/app.contract) keys **Send once**
by `reviewVersion`. Changing the messages or delivery options retires the
old button. An earlier request to invoke it cannot send the revised draft.
The draft field keeps its native identity.

Changing a Contract button's `id` alone can leave an old UI Automation
reference live. When the button changes purpose, key it by the target
and the next action. [Files](../../apps/files/app.contract) uses the
open file and the view the button will show.

```text
for next in [formatted ? "Source" : "Reading view"] key=`${reading}-${next}`:
  button next press=toggleFormat aria-keyshortcuts="Control+R"
```

Use `aria-keyshortcuts` to expose keyboard commands through
[AcceleratorKey](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-automation-element-propids).
The property keeps the authored spelling and the space between
alternatives. For example, [Player](../../apps/player/app.contract)
declares `Space MediaPlayPause` on Play. A client can read the keys
separately from the name. In Files, look for `F5` on Refresh and
`Control+C` on Copy name after selecting a file.

The first request schedules a presentation, even in an idle window.
A client can then find visible buttons, check their bounds and enabled
state, request focus or invoke them. Only the active window reports
keyboard focus. The preview supports up to one native input.
Selection state is outside this preview.

A successful UI Automation request queues a command. Check the result
on the control before sending another command. In Player, a clock
update waits for queued commands. During the update a new request
can return `UIA_E_INVALIDOPERATION`. A track change can also retire a
queued command. Read the current track and action again before deciding
whether to invoke Play or Pause. Repeating a toggle can undo the first
request.

This coordination covers the Windows provider. If you capture a
message yourself with `Watch`, delivery still requires the same
presentation. A clock update can expire a message you hold.

[Files](files/main.rs) keeps **Filter names** as a native edit control.
Read or set its value, then find the new buttons by their accessible
names. An old file button expires even if clearing the filter brings
the file back. Search results can include excerpts in their labels.
Keep full paths and private text out of labels. Menu tracking and
text composition block button commands. Clipboard writes still
require focus in the active parent window.

By default, buttons and sliders inside scrolling content stay private. With
`COMMAND_BUTTONS`, set `const SCROLL_BUTTONS: bool = true;` to expose
the visible portion of each control there too. Give list items stable
keys and label commands with information the reader should hear.
Player exposes track titles and formats. It leaves out directory paths.
A command that scrolls entirely out of view expires. Find it again
after scrolling back.

From a signed-in Windows session, check the volume change and its
notification. Change the speed, scroll to the last track and back,
and invoke Play next. Try the old command again after closing Player.
The test uses its own desktop and leaves playback stopped.

```sh
cargo test -p exact-windows --features player --test window -- --ignored --exact desktop::player::seeded_player_invokes_speed_without_starting_audio
```

Check the native filter, stale commands and shortcut menu in Files
from a signed-in session on a private desktop.

```sh
cargo test -p exact-windows --features files --test window -- --ignored --exact desktop::files::seeded_filter_expires_folder_commands
```

## Answer a Contract resource in a packaged app

Embed the trusted plan in the product. Give each window an implementation
of [Calls](../linux/src/host.rs) and declare the function names it answers
in [Sources](src/lib.rs). Pass both the plan and the provider to
`exact_windows::run_with_calls`. The loose-plan runner has no provider.

Copy the arguments a worker needs before returning from `call`.
Move the `Answer` to the worker and call `give` once with the result
or an error. The window wakes when the answer arrives. The provider
owns any permission to access files. A string in a plan cannot grant
that permission. Keep the provider separate from any plan loader.

[Test without a window](tests/window.rs) with `Display::with_calls`.
Deliver `Input::Tick` when the wake callback fires.

## Use a TypeScript function

Enable `script` for a trusted product with bundled TypeScript. Compile
and type-check `app.ts` at build time against the Contract declarations
(LLP 1208). On Windows, put LLVM's `clang-cl` on the build path. The
interpreter needs Clang. The installed product needs no compiler.

Make one `Script::verified(&plan, bytecode, &[])` per window. Keep it
in the window's provider. List the function names in `Sources::NAMES`
and forward the call, arguments and answer to `script.call`. Verification
rejects a missing export before launch. See the [typed example](tests/window.rs).

If your product also has native bindings, pass their exact source names
as the last argument and handle those names yourself. Keep application
state in Contract. A call can start in a fresh interpreter. Closing a
window retires pending replies.

For a packaged document with several functions, list both sets of
names in [build.rs](build.rs). Sheet uses
`script("sheet", ["tableText"], ["calculate", "sortRows"])`.
Keep all three names in the product's `SOURCES`. The document
worker answers `tableText` from the snapshot and calls both exports
in the same verified module. Use `array.at(index)` to read a
computed index. To reorder a slice, use `splice` with the reordered
elements. The compiler rejects writes through dynamic property keys.

## Play local audio and video

Build [Player](../../apps/player/app.contract) on Windows.

```powershell
cargo build --release -p exact-windows --features player --bin exact-player
.\target\release\exact-player.exe
```

Select WAV, MP3 or MP4 files in the dialog, or pass the paths
on the command line. Choose up to 32 files. At 64 MiB total or less,
Player takes snapshots at launch. Later edits take effect the next time
you open the files.

For larger selections, choose **Yes** in **Play from disk** to stream
up to 64 GiB in total. Choose **No** to exit. Use local files on a
drive with a letter. Close editors first. Player keeps the files open
and blocks new writers until you close it. Renaming a file or putting a
different file at the same path leaves playback on the original file.
Avoid junctions, symbolic links and files stored only in the cloud.

To open a saved order, choose one UTF-8 `.m3u8` file. Review the track
names, then press Ctrl+O or click **Choose tracks**. In the next picker,
select all the listed files. Hold Ctrl to add individual files.
Player reads only the files you select and starts paused.

To skip review, select the playlist and its tracks together. In
PowerShell, pass the tracks and playlist in any order.

```powershell
.\target\release\exact-player.exe Morning.wav Evening.mp3 Mix.m3u8
```

Put the following two lines in Mix.m3u8.

```text
Evening.mp3
Morning.wav
```

Use one exact filename per line, including the extension and original
case. Use unique names even when ignoring case. Leave out paths, URLs,
directives, blank lines, leading and trailing spaces, `#` and `%`.
Keep the list within 64 KiB. Player accepts LF or CRLF and an optional
UTF-8 byte order mark. A missing or extra track prevents playback.

Space activates the focused button. With no button focused, Space
plays or pauses the track. Ctrl+Left and Ctrl+Right move through
the queue. Once the duration appears, click the timeline or drag its thumb.
Release to seek. Escape cancels a drag. With the timeline focused, use
the arrows for one second at a time. Page Up goes forward about a tenth
of the track. Page Down goes back. Home and End go to the ends.
When neither slider has focus, Left and Right skip ten seconds.
Press 0 to return to the start, 5 for halfway or 9 for 90 percent.
Each digit jumps to that tenth of the track, rounded down to a whole
second. Use the number pad with Num Lock on or a key that produces
the digit without Shift. A jump keeps the track paused or playing.

Each ten-second skip starts from the time on the screen, even if the decoder
is still catching up. The timeline and buttons work while paused too.
Player aims for the start or the last full second near the ends. The decoder
can land nearby. Select a track title to play it. Playback continues
while minimized and stops at the end of the queue by default.

For video, choose **Expand** or press Ctrl+E to hide the queue.
Press F11 to fill the monitor, even while paused. The video can
use the extra space. The timeline, volume and playback controls
stay together near the centre. Press Escape once
to restore the window. Press it again or choose **Show queue**
to return to the playing row.
Changing tracks also brings the queue back. With hardware Direct3D 11
and DirectComposition, Player keeps the video at the file's resolution.
Expanding or resizing the window scales the current frame, even while
paused. Seek while paused to inspect a different frame.

Choose **Mark** or press Ctrl+B to remember the position on the
timeline. **Go to** shows the saved time. Press Ctrl+J or choose
that time to jump back while playing or paused. **Replace mark**
moves it to the current position. Each track keeps one mark in
this window, even after Shuffle. Marks stay out of saved playlists.

Use the shorter slider to set the volume for this window. The arrows
move one percentage point at a time. Choose **Mute** or press Ctrl+M
to silence playback. While muted, adjust the slider to choose how loud
the next unmute will be. Both settings carry over to the next track.

Choose **Speed** or press Ctrl+K to cycle through 1.25×, 1.5×,
2×, 0.75× and 1×. Press Ctrl+Shift+K for normal speed. Each window
keeps your choice across tracks. If the decoder declines a speed,
**Kept** shows the previous speed for that track.

Choose **Repeat off** or press Ctrl+R to cycle through **Repeat all**,
**Repeat one** and **Repeat off**. Repeat all returns to the first
track after the last. Repeat one replays the current track until
you change modes or select a different track. Next and Previous
work in all three modes when you have more than one track.
With one track, both stay disabled. Press Play to replay a finished
track. A playback error stops even in repeat mode. Choose another
track or press Play to retry.

To finish the current track and stop, choose **Stop at end** or press
Ctrl+Shift+R. **Cancel stop** or the same shortcut restores normal
playback. A scheduled stop survives pausing and reordering the queue.
The current row reads **Stops here** and then **Finished**. The track
stops even with Repeat on. Press Play to replay it with your previous
Repeat setting. Changing tracks or a playback error clears the stop.

With the queue visible, press Home or End to focus the first or
last title. Use Up and Down to browse from the focused title or
the current track. Enter plays the focused track. Escape on a title
returns to the current track without changing playback. A focused
slider keeps its own navigation keys.

Choose **Move** beside a track. **First** and **Last** send it to
either end of the queue. **Up** and **Down** move it one place.
Choose **Done** or press Escape to hide the controls. Each move
takes effect immediately.

You can also Tab to **Move** and press Ctrl+Up or Ctrl+Down.
Focus follows the track. Moving it keeps playback at the same time.
To put another track immediately after it, choose **Play next**.
Previous, Next and automatic playback follow the new order.
**Restore** returns to the opening order and keeps the current
track and time. Choose **Undo** or press Ctrl+Z to undo one queue
change, including a shuffle or a restore. Choose **Redo** or press
Ctrl+Y to put it back. Player remembers the last 32 changes in this
window. A new change clears Redo. Undo leaves saved playlists alone.

With at least three tracks, choose **Shuffle** or press Ctrl+H
in the queue. The playing or paused track moves to the top.
Every other track follows in a new order, including any you already
played. Shuffle changes the order once. Repeat all uses this same
order each time. You can still move tracks or restore the original
order.

To keep this order, choose **Save playlist** and enter a new
`.m3u8` name. Only the filenames in their current order go into the
file. To reopen, choose the new playlist and select its tracks.
If the tracks have duplicate names or a filename the playlist cannot
represent, you can still play them. Use unique, plain filenames to
enable saving. Close the window to discard unsaved changes.

With Player active, try the play, pause, previous and next keys on your
keyboard. Player responds when Windows sends the command to its window.
Changing tracks brings the selected row into view.

To add playback to a packaged app, implement [Sources::audio](src/lib.rs)
with a map of private IDs to media bytes. Bind one audio element's source
to an ID and set `paused` explicitly. Handle `ended` and `error` in Contract.
Set `Sources::MEDIA_KEYS` to accept Windows media commands. Add
`MediaPlayPause`, `MediaTrackPrevious` or `MediaTrackNext` to a button's
space-separated `aria-keyshortcuts`. Handle `MediaPlay` and `MediaPause`
in a `keydown` action to set the state directly.

Set `Sources::MEDIA_VOLUME` to bind `volume` and `muted` on audio
or video. Volume runs from 0 to 1 and defaults to 1. For example,
a percentage slider can supply the level even while paused.

```text
audio track.id paused=paused volume=(level / 100) muted=muted ended=finish error=reject
```

Set `Sources::MEDIA_RATE` to bind `playbackRate` on audio or video.
Use 1 for normal speed. The host clamps the ratio to 0.25–4. The
decoder can support a smaller range. After opening a track, the host
applies the latest request before playing. A confirmed speed sends
`ratechange`, whose action can take it as a number. If the decoder declines, `error` receives
`"playbackRate"` and the track remains playable. Keep this case separate
from a failed track.

To read directly from local files, implement `Sources::media` and return
`MediaFiles::Selected` with private IDs mapped to
[LocalTrack](src/win32/stream.rs) handles. Check the combined size
before launching the window. The [Player adapter](player/main.rs)
shows how to offer this choice when the selection exceeds a snapshot
budget. Keep the same IDs while changing the order in Contract.

Set `Sources::MEDIA_TIME` to receive `timeupdate` and `durationchange`
on either audio or video. Both pass seconds to a Contract action.
Display the elapsed whole seconds and leave the total unknown until
the first positive duration. The clock catches up on restore. Use
`ended` to advance the queue, even if the clock never reached the end.

```text
audio track.id paused=paused timeupdate=progress durationchange=onDuration ended=finish error=reject
```

With `Sources::MEDIA_TIME` and `Sources::MEDIA_SEEK`, name an audio or
video element with an `id` and call `fastSeek` from an action. Pass
the absolute position in seconds. Leave the control unavailable until
a positive duration arrives. A seek never starts playback. The position
reported by `timeupdate` can move backward after a seek. After the last
pending seek lands, expect a position even if the displayed second
did not change. Player keeps the latest target while waiting for this
event. Use the displayed target for relative skips so that two quick
presses advance twice.

```text
  action back:
    if duration > 0:
      fastSeek("song", max(0, elapsed - 10))
```

Use seekable local media. The error handler also covers a decoder that
refuses to seek, fails to acknowledge within five seconds or falls
more than sixteen seeks behind.

Player also sets `Sources::SYSTEM_PLAYBACK`. Start a song and minimize
the window. Where Windows offers media controls, try Pause and Play in
Quick Settings. They use the same `MediaPause` and `MediaPlay` actions.
Opt in only if other apps on the account may observe playback status.
The panel uses the title “Player” for every track.

For a queue that wraps in both directions, set `Sources::SYSTEM_TRACKS`
as well. Put one entry per track in the audio map and handle both
`MediaTrackNext` and `MediaTrackPrevious` in the view. With at least
two entries, minimizing the window gives the panel both commands.
Restore the window to use its own media keys again. Playback still
works without the panel.

For local video, set `Sources::VIDEO` and supply an MP4 snapshot with
MIME type `video/mp4`. Mount only one media element at a time. Use the
same pause and event bindings for audio and video. Give video a box and
use `object-fit="contain"` to show the whole frame.

```text
video track.id paused=paused ended=finish error=reject width="100%" height=190 object-fit="contain"
```

Try a short H.264 clip on a PC with hardware Direct3D 11. The Windows
decoder determines codec support. The preview accepts up to 8,192
pixels on either axis and 8,388,608 pixels in total. If the page draws
over the video, the painter takes over until the video is clear again.
It also handles video in `warp` and `quads` builds and when the hardware
swap chain is unavailable. The painter copies up to 960 by 540 pixels
while playing and fits a paused frame to its box. The video presenter
reserves the window's picture provider. Use a separate window for
`PicturePreview`.

These checks use the same silent 1080p clip. The first checks the painter.
Run the second from a signed-in Windows session with hardware acceleration.
It creates a private desktop and reads the video's own back buffer.

```powershell
cargo test -p exact-windows --features player --lib seeded_a_paused_clip -- --ignored
cargo test -p exact-windows --features player --lib seeded_video_retains_one_pixel_lines -- --ignored
```

## Retry a document request

Chat and Sheet keep the file contents they read at launch. If a
request fails after the window opens, choose **Try again**. Sheet
keeps the edits and draft in that window. It hides **Copy** and
**Save a copy** while the calculation has failed. You can also undo
the last change. Reopen a file to read changes made on disk.

In Contract, gate a derived request on `!pending(input) && !failed(input)`.
This lets an empty file reach the script once the read succeeds.
Use `refresh` on the failed resource to retry the same arguments.

## Ask a local model

Build [Local Chat](../../apps/local-chat/app.contract) with the same
[TypeScript tools as Sheet](#calculate-a-table) to ask a local model
questions and save the conversation.

```powershell
cargo build --release -p exact-windows --features local-chat --bin exact-local-chat
.\target\release\exact-local-chat.exe
```

Start Ollama separately. Choose **Connect** to request its
[model list](https://docs.ollama.com/api/tags). Any program
listening on 127.0.0.1 port 11434 can answer. Choose a service
and model you trust before sharing text.

Choose a model, write a message and select **Review**. Check the
model name, port and message. **Send once** submits just that message
by default. Any program listening on that port can keep what it receives.
You can keep typing while waiting for a reply. Ctrl+A selects the draft
for replacement. Editing cancels an open review.

Review puts keyboard focus on the messages to send. Press Page Down
or End to read a long question. Escape returns to the draft. Adding or
removing the previous exchange returns to the top of the review.
Changing the messages, streaming or taskbar flash cancels a held
press on **Send once**.

Check the window title while working in another app. **Replying**
changes to **Reply ready** when a complete answer arrives. After
Stop, a failed request or an invalid answer, look for **Reply incomplete**.
The title contains no message text or model name.

For one reply, choose **Flash off** in Review. Check that it reads
**Flash on**, send the question and minimize the window. When the
reply is ready, Local Chat asks Windows to flash the taskbar button
once. Restoring the window clears the request. A failed or stopped
reply stays quiet. Each new review starts with the option off.

To offer this in another packaged local form, enable `post-attention`.
Set `Sources::POST_ATTENTION` to the names of a boolean state for
consent and a boolean derive for a complete response. Start both
false. Reset consent on each new review. The display checks the
state when it admits the POST and checks the derive when it accepts
that request's final response.

To watch an answer arrive, choose **Stream off** during Review.
Check that it reads **Stream on**, then choose **Send once**.
The choice lasts until you change it or choose **Models**. Use
**Stop** to disconnect. An incomplete reply stays readable until
you send again or leave the model. Only complete replies can enter
history, a follow-up, a file or the clipboard.

When the first part fits, new lines stay in view as the answer grows.
Scroll up to read earlier lines. Return to the bottom or focus the
reply and press End to follow again. A long first part opens at the top.

After a complete reply, choose **New message** in the reading pane.
This clears the sent text and focuses the editor. Ctrl+Z restores
the text. The exchange stays visible. The command disappears if
you edit the draft, browse an earlier reply or start another review.

To revise a past question, select it in **History** and choose
**Read question**, then **Use in draft**. The draft must be empty
or still hold the untouched message from the latest complete exchange.
Ctrl+Z restores the draft. Reusing a question sends nothing.

For a follow-up, write a new message and choose **Review**, then
**Include previous exchange**. Check the three messages in order.
Choose **Remove previous exchange** to send only the draft. Only
the latest exchange is eligible. It needs a complete reply and all
three messages together must fit within 10,000 UTF-16 units.

The answer opens below a one-line preview of your question. Choose
**Read question** to see the full text and **Read reply** to return.
Page Up and Page Down move through the focused text. A reply can
arrive while you type without taking focus from the draft.

Choose **History** or press Ctrl+H to see earlier questions and
replies in order. Select an exchange to read the full answer.
Press Escape to return without changing the selection. **Older**,
**Newer** and **Latest** step through replies without changing
your draft. The window keeps up to eight earlier
complete exchanges of at most 10,000 UTF-16 units each. Starting
a review leaves history and shows just the draft.

Before clearing a conversation, **Models** offers **Keep chat** or
**Clear and switch**. Switching keeps the draft. Closing the window
clears both the chat and the draft. Press Escape at either prompt
to go back. Typing in the editor also cancels the choice.

To keep an unsent draft, close the window and choose **Save draft…**.
Pick a new Markdown file. This works before you connect. Saving or
canceling leaves the window open. **Discard and close** clears the
window. Export complete exchanges separately.

Choose **Format** to read a complete reply of up to 4,096 UTF-16
units without the Markdown marks. The [styled build](#format-read-only-markdown)
also draws headings, emphasis and code. The reader leaves links inactive.
Choose **Source** to see the original punctuation and link destinations.
Changing replies or switching to your question returns to source.

**Copy reply** puts just the original answer on the Windows
clipboard. In the formatted view the button says **Copy source**. Clipboard history may keep a copy. **Save as .md** lets
you choose a new file for the same text. Neither action includes
your question or draft. Both require a complete answer of at most
20,000 UTF-16 units without a null character.

Choose **Export chat** and press Tab to reach the messages. Page Down
scrolls the preview. Escape cancels and returns to **Export chat**.

The preview lists complete exchanges in this window, oldest first.
Check for a warning about missing exchanges.
To keep one question and reply, open that exchange first, then choose
**Export chat**. When the preview contains several exchanges, choose
**Only #1** for the oldest one if that was the exchange you opened.
The number follows the order in the preview. Check the question and
answer before saving. **All exchanges** restores the full preview.
An earlier pair can fit even if the latest reply is too long.

Editing the draft cancels the preview. **Save .json** opens a picker
for a new file. It contains the displayed pairs in plain text and
excludes your draft. Open it in [Chat](#read-a-conversation-offline)
to read and search the conversation after you close Local Chat.

To edit the conversation in [Notes](#open-a-markdown-note), choose
**Use Markdown** and then **Save .md**. Local Chat puts the original
messages under **You** and **Assistant** headings. Messages can contain
their own headings and links. Check the selected pairs before saving.
**Use JSON** switches back without changing the selection. Reopening
Export chat starts in JSON.

Both formats accept messages of up to 16,384 UTF-16 units with no
nulls. The complete file must fit in 64 KiB including formatting.

A slow model can exceed the default 15-second request limit. Streaming
allows a minute of inactivity and up to 20,000 UTF-16 units of text.
If the app cannot confirm a complete reply, the service may have
received your message. Only review and send again if you want another request.

### Load data over HTTP

Enable `reads` to run the declared `GET` sources in a plan, including
those that load as the window opens. The Contract URL is the grant.
Use HTTPS, or HTTP to `127.0.0.1` or `[::1]`. For a page read, pass
a token as a source argument and use it in the `Authorization` header.
The window supplies `Accept`. It refuses a request body, a header with
`{secret:…}` and a path relative to the serving origin before launch.
The [shared workers](../linux/src/reads.rs) follow no redirects, use no
proxy, stop after 15 seconds and accept up to 8 MiB. A display whose
`Sources` supplies `LocalGet` keeps the stricter rules below.

```powershell
cargo run -p exact-windows --features reads,fields -- target/feed.plan
```

Enable `web-pictures` to show images named by URL as well. It includes
`reads` and follows the same address rule. Pictures use
[their own workers](src/web_pictures.rs), so they cannot delay a
source. A picture is requested once while it is on screen. The window
keeps up to 32 MiB of decoded pictures for rows that scroll back. A
failed picture is tried again after ten seconds at the earliest. A
display whose `Sources` supplies `preview` keeps that provider.

### Declare a local request

Enable `loopback` for a fixed GET. Declare a no-argument source and
call it from a button using `send`. Give `LocalGet` the same URL
and the packaged app.json with an exact `net.fetch` origin grant.
Use 127.0.0.1, an explicit decimal port and path segments made of
ASCII letters, digits, hyphens or underscores.

By default return one JSON value per GET or POST. The loopback worker refuses
NDJSON, JSON sequences and server-sent events at the response headers.
Even a single complete row on a stream fails the exchange. A failed
POST may have reached the service.

For a transient question, enable `local-form`. Put a permanent
input or textarea in the view. Give [LocalForm](chat/local.rs)
the read endpoint and one distinct POST URL on the same origin.
Declare `body json` with typed parameters. Keep encoded requests
within 64 KiB and responses within 8 MiB. A single press can start
one exchange while the window is idle. The host refuses automatic
loads, query strings, credentials and custom headers. It cannot
recover or replay a submission after interruption.

### Stream a POST response

Enable `local-stream`. In [app.json](../../apps/local-chat/app.json)
declare one source under `ndjson_posts`. For example, the corresponding
[Contract](../../apps/local-chat/app.contract) declares an `ask` source
with a `stream` boolean parameter and an `Answer` result.

```json
{
  "ndjson_posts": {
    "ask": {
      "gate": "receiving",
      "when_body": "stream",
      "on_open": "opened",
      "on_record": "append",
      "idle_ms": 60000
    }
  }
}
```

Check the manifest against the compiled plan during packaging as in
[build.rs](build.rs). Keep the same origin grant and LocalForm.
Set the root boolean `receiving` to the value of `stream` in the
action that sends the request. False uses a single JSON reply.
True asks for HTTP 200 with Content-Type `application/x-ndjson`.
Set `receiving` to false to disconnect.

Use `opened` to mark the connection open and `append(part: Answer)`
to apply each record. End each line with LF or CRLF. Keep each JSON
record within 64 KiB and the full response within 8 MiB. The worker
waits for each batch to settle and applies `idle_ms` to transport I/O.
The mutation stays pending until the stream ends. It then holds the
last record or reports a failure through `failure(response)`.
Check the service's completion marker before accepting the answer.

### Follow new lines

Enable `follow-end` and use `scroll scrollFollowEnd=true` around a
passage that grows at the bottom. Use a literal boolean. Keep the
same scroll mounted through the last update to preserve the reader's
position. Use a new key for a different passage. See the [reply and
question views](../../apps/local-chat/app.contract).

### Keep a reply

To offer `copyText`, add the `copy-text` feature and grant
`clipboard.write`. For `saveFile` with text, use `text-export` and
grant `fs.write doc:/`. LocalForm checks both operations against the
same packaged app.json as the request. Each needs its own press.

When a button acts on a selection, give it an `id` that identifies
the action and its target. Keep a stable `testId` for focus.

```contract
button "Copy name" id=`copy-${picked}` press=copyName testId="copy"
```

In [Files](../../apps/files/app.contract), changing the selection
during a click cancels the copy, even if the user comes back to the
same file before releasing the mouse. The button stays mounted so a
second arrow key can move the selection again. Use the entry key,
without putting the name or contents in the ID.

Choose the parts of the ID that determine what leaves the app.
[Chat](../../apps/chat/app.contract) uses the original message
number. [Sheet](../../apps/sheet/app.contract) copies a range, so
it includes the range address, formula view and edit position.
Saving the whole table needs just the edit position.

Use a keyed region when the whole control should be replaced.
[Local Chat](../../apps/local-chat/app.contract) gives each review a
version so a press on an earlier review cannot send the new message.

```contract
for version in [reviewVersion] key=version:
  button "Send once" press=submit testId="send"
```

For a document computed in TypeScript, see the [combined provider](chat/service.rs).
Verify the script against the plan. The host routes the declared HTTP
operations to the local form. The worker handles the other application
functions. Prepare the document with a conditional resource and offer
the save button only when the result is ready. Only the new press can
open the picker.

## Choose a file at launch

Enable `file-picker` on `exact-windows`. Wrap the dialog and the
window in one call to `run_desktop`. It shows startup errors under
the supplied title and keeps UI Automation working when the dialog
gives way to the window.

```rust
fn main() -> Result<(), String> {
    exact_windows::run_desktop("Sheet", || {
        let file = exact_windows::choose_file("Open a table", ("Tables", "*.tsv;*.csv"))
            .map_err(|error| error.to_string())?;
        let Some(path) = file else { return Ok(()) };
        open_table(&path)
    })
}
```

Cancel returns `Ok(None)`. In `open_table`, check the selected
path and file contents just as you would a path argument.
The filter helps people find a file. It cannot validate a file.

Enable `new-document` to offer a blank document in the Open dialog.
Call `choose_file_or_new(title, filter, "New blank table")` in place
of `choose_file`. Match the returned `DocumentChoice`. Open the path
only for `Open(path)`. Build an in-memory document for `New` and exit
on `Cancel`. [Sheet](sheet/main.rs) uses the same parser for a new
table and an imported TSV.

Use `choose(title, Some(filter))` for multiple files and
`choose(title, None)` for one folder. Both return an empty list
on cancellation.

## Read a conversation offline

Build [Chat history](../../apps/chat/app.contract) with the same TypeScript
tools as [Sheet](#calculate-a-table).

With Windows UI Automation, find **Search messages** and set its value.
Look up the visible message buttons again after each search. Each name
includes the author, original message number and the same preview the
list displays, up to 96 UTF-16 units of message text. An attachment
without a caption says **Image**. Invoke a row to select it. Its name
now ends with **selected**. Open the message to read beyond the preview.
Button names never include attachment data.

```powershell
cargo build --release -p exact-windows --features chat --bin exact-chat
.\target\release\exact-chat.exe
```

Choose one local JSON file or pass its path at launch. The reader uses
a subset of the [chat request format](https://docs.ollama.com/api/chat).
For example, save this conversation as UTF-8.

```json
{"messages":[{"role":"user","content":"What is 6 × 7?"},{"role":"assistant","content":"42"}]}
```

Use system, user and assistant messages. The file can hold up to 4,096
messages in 1 MiB, with up to 16,384 UTF-16 units per message.
Tool calls and separate reasoning fields are unsupported.

Choose **Star** under a message or press Ctrl+D outside the search
field. **Starred** shows marked messages in conversation order.
Search within that list or combine it with the reply and image
filters. **Unstar** removes the mark. Stars belong to the open
window and disappear when it closes.

To keep the text together, choose **Starred** and check the count.
For two results, choose **Save 2 as one note** below the list.
Only the current results go into the new Markdown file. Each heading
gives the author, original message number and number of images
omitted. The body keeps its original Markdown. If the file would
exceed 64 KiB, narrow the results before saving. Open the saved
file in Notes.

A message can include an [images array](https://docs.ollama.com/capabilities/vision)
of up to eight base64 strings. If the file contains attachments,
choose **With images** to see just those messages. Leave search
empty to include images without captions. Combine this filter
with **Replies only** or type part of a caption. **Show in chat**
opens the surrounding conversation. **Back to results** returns
to the filtered message.

For an assistant reply up to 4,096 UTF-16 units, clear Search and
choose **Format** above the message to read Markdown. Choose **Source**
to see the original punctuation. Links stay inactive. The styled build
uses the [Markdown reader](#format-read-only-markdown). Larger replies
and the thread view always show the original text.

**Copy source** and **Save note** keep the whole reply, including
Markdown. Switching messages or searching returns to source, so a
search can find a link destination even when Format hides it.

Choose **View image** or press Right outside the search field.
Choose **Expand** or press Ctrl+E to give the picture more room.
Left and Right move between images. Press Escape to bring back
the message list and again to read the text. **Back to text**
returns in one step. Open still PNG, JPEG or WebP images up to
4 megapixels. The reader never follows a path or URL from the file.
Copy and Save note take only the message text.

Press Ctrl+F and type part of a message. The search covers the
whole conversation, including text beyond the previews. It ignores
case. The count beside the field is the number of matching messages.
Above the selected message, see a passage and its position among the
matches in that message. Press Enter in the field or choose **Next**
to see the next passage within this message. Press F3 to continue
through all matching messages or Shift+F3 to go back, even while
typing in Search. Both directions wrap within the current results.

In a message with several lines, choose **Read here** to highlight
the matching line in the message. Page Up and Page Down let you
read around it. The highlight follows **Next** and F3. Choose
**From top** to return to the beginning. A long line can wrap
onto several pages. The reader goes to the start of that line.
Copy and Save note still use the entire message. Press Ctrl+A and
Backspace to clear the field. Tab returns to the conversation.

Use Up and Down to move between matches. Home and End jump to the
first and last match. F5 switches between all messages and assistant
replies within the results.

Choose **Latest** in an unfiltered conversation to open its last
message. After choosing a message, use Page Up and Page Down to read
it without moving the list. Selecting another message starts at the
top. To give each message its own scroll position in Contract, key
the reading pane by message number and focus its scroll box.

Choose **Read thread** or press Ctrl+R outside the search field
to read consecutive messages. From a filtered list, choose
**Show in chat** first. In a wide window the conversation uses a
centred reading column. The search field stays in place when you
open **Details**. Page Up and Page Down move through the
text, even within one long reply. Home and End go to the beginning
and end. **Details** opens that message for images, copying or
export. Escape returns to the message where you started reading.
Ctrl+F starts a new search.

Choose **Show in chat** or press Ctrl+Enter outside the search field
to read the messages around a match. Use Up and Down to browse,
or press Ctrl+R to read the thread from that message. Press Escape
to return to its details. From either view, **Back to results** or
Ctrl+Enter takes you back to the same passage. If you removed that
message from Starred, the next result takes its place, or the previous
one at the end. Changing the search text keeps the filters.

Ctrl+C copies the full selected message.
Choose **Save note** or press Ctrl+Shift+S in the conversation to
save the selected message as a new Markdown file. Open that file
with Notes. The suggested name keeps the message number from the
original conversation. This preview cannot send messages or contact
a service.

The list keeps stable message numbers across filters. Enable
`list-seek` and call `scrollIntoView("timeline", key, block="nearest")`
to bring an offscreen row into view. Use a fixed row height for exact
placement. The host uses estimates until it measures other rows.

To move keyboard focus to a virtualized row, give its button a
unique id that matches the string key. Reveal the row first.

```text
    scrollIntoView("entries", item.id, block="nearest")
    focus(item.id)
```

When the button mounts, the display tries the focus request once
more. Scrolling elsewhere or moving focus cancels the request.

## Calculate a table

[Sheet](../../apps/sheet/app.contract) opens a local TSV or CSV file.
To start without a file, run Sheet and choose **New blank table**.
Select one cell with an empty draft. **Add row** takes you to a new
row at the bottom in the same column. **Add column** takes you to the
right edge in the same row. Press Ctrl+Z in the grid to undo either
change. Choose **Save a copy** to keep the expanded table.

[TypeScript](../../apps/sheet/app.ts) calculates numeric cells,
references such as `=B2*C2`, and sums such as `=SUM(D2:D7)`. Arithmetic
supports parentheses, addition, subtraction, multiplication and division.
Use `%` inside a formula to divide the preceding value by 100. It binds
before multiplication and division, so `=5/25%` gives 20. Enter `=25%`
for the number 0.25. Without the equals sign, `25%` is a label.
Formulas use floating-point numbers and show up to 12 significant digits.

Use the [pinned TypeScript tools](../../llp/1252-native-macos-appkit-host.rfc.md)
for this build. Use Node.js for the same processor as Rust (x64 or Arm64).
In PowerShell, prepare the tools from the root of the clone.

```powershell
$arch = node -p process.arch
$env:EXACT_TS_TOOLS_DIR = Join-Path $PWD "target/ts-tools"
$tools = $env:EXACT_TS_TOOLS_DIR
npm.cmd install --prefix $tools --ignore-scripts --no-audit --no-fund --save-exact "@esbuild/win32-$arch@0.28.2" "@typescript/typescript-win32-$arch@7.0.2"
New-Item -ItemType Directory -Force "$tools/bin" | Out-Null
Copy-Item "$tools/node_modules/@esbuild/win32-$arch/esbuild.exe" "$tools/bin/"
if ($arch -eq "arm64") {
    $env:CC_aarch64_pc_windows_msvc = "clang-cl"
} else {
    $env:CC_x86_64_pc_windows_msvc = "clang-cl"
}
```

Build and run Sheet in the same terminal.

```powershell
cargo build --release -p exact-windows --features sheet --bin exact-sheet
.\target\release\exact-sheet.exe
```

Choose **New blank table** in the Open dialog to start with six
columns and 20 rows. Select A1, type `=2*3` in **New value or formula**
and press Ctrl+Enter. Choose **Save a copy** to create a TSV.
Nothing is written until you save.

To open an existing table, choose one local TSV or CSV file or pass
its path at launch. For a guided example, choose [Market.tsv](../../apps/sheet/Market.tsv).
Select B2 and enter `=20+20` in **New value or formula**. Press
Ctrl+Enter or click **Apply to B2**. D2 becomes 140. Press End to see
426.5 after fees. The input keeps the last replacement. Select its
contents to type another. An empty input offers to clear the cell.

To select a rectangle, click one corner and Shift-click the other.
Keep holding Shift to move the second corner with a click or arrow
key. Press Escape to keep only the active cell. After Find or
**Go to**, Escape returns to your previous selection instead.

To select by address, press Ctrl+F, type `D2` or `B2:D4` and choose
**Go to**. With the keyboard, press Tab and then Enter. The last
cell in the address becomes active, even when you enter a range in
reverse. Both ends must be in the table. Press Escape in the grid
to return. Pressing Enter in Find still searches for the text.

To find a formula, start with the grid in [Market.tsv](../../apps/sheet/Market.tsv).
Press F5 to show formulas. Press Ctrl+F, type `b2*` and press Enter.
D2 should be selected. Find searches the text shown in cells, including
columns off screen. It ignores case. Press F3 or Shift+F3 in the grid
to move between matches. Both directions wrap.

Clear Find to step through formula errors with F3 and Shift+F3. Try
[Tickets.tsv](../../apps/sheet/Tickets.tsv). Change E2 to
`=ROUND(Z2*4.5%,2)` and choose **Apply**. Z2 is outside this table.
Follow the error into the net amount and the totals. Undo the edit
to restore the results.

Ctrl+F also works in **New value or formula**. Escape leaves Find
after a miss. F3 and Shift+F3 also work in either editor. While an
input method is composing text, finish the composition first.

Escape in the grid restores the selection you had before searching.
If you had a draft, **Back to** also takes you there. Extending the
range with Shift keeps the draft at its original cell. Click a cell
or move with the arrows without Shift to choose a new destination.
Only applying the draft changes the table.

To try sorting, open [Stock.tsv](../../apps/sheet/Stock.tsv).
Select B2 and hold Shift while pressing Down four times. Choose
**Sort rows**. Check that the panel says **Sort A2:G6 by B**. Leave
the heading out of the selection. Choose **Ascending**. Vase and
Bowl should come first in their original order. Tray stays last
because its count is blank. Move across to G to check the batches.
Ctrl+Z undoes the sort in one step.

Select two or more cells in one column of a table without formulas.
Sorting moves complete rows across all columns in that span. One
undo step can restore all 4,096 rows. Each row uses one UTF-16 unit
of edit history. Numbers come first, then text, then blanks.
The direction applies within
the number and text groups. Equal keys keep their order. Press
Escape to cancel. Editing the draft also cancels the choice.
Sorting leaves the draft and the original file alone.

To clear several cells, select a range, row or column. Choose **Clear**
or press Delete in the grid. Ctrl+Z restores the whole selection,
including formulas and cells outside the view. The draft stays intact.
Inside the input, Delete edits the draft.

To change one number in a formula, select D2 and press F2 or click
**Edit**. The draft now shows `=B2*C2`. Type `+1` at the end. Press
Ctrl+Enter in the draft to apply it and return to the grid. Enter
alone starts another row. Use the buttons to clear a cell, apply
only whitespace or expand the table. The selected cell changes only
when you apply the draft. To load another cell, first apply or clear
any different text you typed. In the grid, Escape reduces a range
to one cell.

To average the prices in the sample, select C8 and apply
`=AVERAGE(C1:C7)`. The heading in C1 is skipped. Try `=MIN(C2:C7)`,
`=MAX(C2:C7)`, `=COUNT(C2:C7)` or `=SUM(C2:C7)` in the same cell.
Each function takes one rectangular range. Labels and blanks are
ignored. Zeroes count and formula errors carry through. An empty
range gives zero except for `AVERAGE`, which gives `#DIV/0!`.

Open [Expenses.tsv](../../apps/sheet/Expenses.tsv). In E2,
`=COUNTIF($A$2:$A$6,D2)` counts two travel entries. In F2,
`=SUMIF($A$2:$A$6,D2,$B$2:$B$6)` includes a refund and gives 20.
Change A6 to Food. Travel rises to 24 and Food falls to 7.5.
The two totals in F5 and F6 still agree. Undo restores the refund
to Travel. To rebuild the groups, select E2 through F4 and press Ctrl+D.

Use a cell, a decimal or a quoted label such as `"Food"` as the
criterion. Double a quote inside a label. Sheet trims spaces,
ignores case and compares decimals as numbers. Use `=`, `<>`, `<`,
`<=`, `>` or `>=` before a decimal to compare numeric cells only.
Wildcards give `#VALUE!`.

Open [Tables.tsv](../../apps/sheet/Tables.tsv). D3 holds `>=3`.
In F3, `=ROUND(AVERAGEIF($B$2:$B$6,D3,$C$2:$C$6),2)` averages bills
for parties of three or more and rounds to the nearest cent.
Change B6 from 2 to 5. E3 rises from two
tables to three and the average falls from 84 to 64. Undo restores both.

SUMIF and AVERAGEIF read amounts only for matching cells. They include
zero and skip labels and blanks. An average with no numbers gives
`#DIV/0!`. Use two rectangles of the same shape. Omit the last range
to sum or average the matching numbers in the first range.

For several conditions, open [Sales.tsv](../../apps/sheet/Sales.tsv).
The report beside the orders groups payments by shop. In B3, change
Late to Paid. North's total rises from 60 to 138 and its mean from
30 to 46. All three North orders are now paid. South stays at 64.

- E2 adds North's payments with
  `=SUMIFS(C$2:C$7,A$2:A$7,D2,B$2:B$7,"Paid")`.
- F2 uses AVERAGEIFS with the same arguments.
- E6 counts orders with `=COUNTIFS($A$2:$A$7,$D6,$B$2:$B$7,E$5)`.

Start SUMIFS and AVERAGEIFS with the amounts. Then give each range
and its criterion together. COUNTIFS needs just the pairs. Keep all
ranges the same shape. A cell must pass every test. Sheet checks
them in order and skips later tests and the amount on a mismatch.

To track bike trips, put the travel mode in B and distance in C,
starting at row 2. Fill these formulas down for a running count,
total distance and mean distance.

- D2 counts trips with `=COUNTIF(B$2:B2,"Bike")`.
- E2 adds distances with `=SUMIF(B$2:B2,"Bike",C$2:C2)`.
- F2 averages them with `=AVERAGEIF(B$2:B2,"Bike",C$2:C2)`.

Keep the first row fixed with `$`. Each new day extends the previous
calculation. Editing an earlier distance updates the totals below.

Open [Tickets.tsv](../../apps/sheet/Tickets.tsv). A 4.5% fee applies
to each sale and refund. In E2, `=ROUND(D2*4.5%,2)` rounds 0.585 to
0.59. The three rounded fees add up to 1.18. Applying 4.5% to the
total sales instead gives 1.17. To rebuild the fees, clear E3 and E4,
select E2 through E4 and press Ctrl+D.

`ROUND(value, places)` changes the value used in later calculations.
A negative number of places rounds to the left of the decimal point.
Sheet drops the fractional part of the places argument and rounds
decimal ties away from zero. The input to ROUND still uses the
floating-point result of any earlier calculations.

Open [Restock.tsv](../../apps/sheet/Restock.tsv). In E2,
`=IF(B2<C2,C2-B2,0)` orders only the missing pencils. Change B2
from 6 to 14 and apply. E2 drops to zero and the total in F6 falls
from 52 to 28. Press Ctrl+Z in the grid to undo.

`IF` takes a test and two numeric expressions. Compare numbers with
`=`, `<>`, `<`, `<=`, `>` or `>=`. A number alone is false at zero.
Only the chosen expression reads cells. For example,
`=IF(B2=0,0,C2/B2)` skips division when B2 is zero. Sheet checks the
syntax of both expressions. Comparisons use the underlying numbers
before display rounding. Use whole units for exact comparisons.

To track payments, open [Invoices.tsv](../../apps/sheet/Invoices.tsv).
In E3, `=IF(B3="Paid",0,C3-D3)` subtracts the deposit from the bill
until the status is Paid. Change B3 from Late to Paid. The amount due
falls from 500 to 260 and the overdue amount falls from 400 to 160.
Undo restores both totals.

Use `=` or `<>` with a quoted label on either side of the test. Sheet
ignores case and surrounding spaces. A blank cell matches `""`. A
number differs from a quoted label, even if it looks the same. Double
a quote inside a label. An asterisk matches only an asterisk.

To quote an order, open [Printshop.tsv](../../apps/sheet/Printshop.tsv).
Column E finds each product's rate with
`=XLOOKUP(C2,$A$2:$A$5,$B$2:$B$5)`. Change the poster rate in B3
from 12 to 15. Both poster orders update and the quote rises from
104 to 119. Press Ctrl+Z in the grid to restore the original rates.

Give XLOOKUP a cell, number or quoted label and two ranges of the
same shape. Use one row or one column. The first exact match wins.
Text ignores case and surrounding spaces. A blank price gives zero.
A text price gives `#VALUE!`. A missing product gives `#N/A` unless
you supply a fourth argument, such as `=XLOOKUP(C2,A2:A5,B2:B5,0)`.
Only use zero if a missing product should be free.

For a long price list, use the same key range for each order.
Keep both ends fixed with dollar signs when filling down.
Sheet remembers the first match for each product it sees during
one calculation. An edit or undo starts with fresh prices.

For a total below the prices, select C2 and press Shift+Down five
times. Choose **Sum in C8** beside the range address. This enters
`=SUM(C2:C7)` in C8 and selects the result. Ctrl+Z removes it.
For a row the total goes on the right. Select at least two cells
in one row or column. Leave the input empty. Sheet can write into
an empty cell or add one row or column at the edge of the table.

For example, open a three-row table and select B2 through B3.
**Add sum · B4** creates row 4 and writes `=SUM(B2:B3)` in B4.
Ctrl+Z removes both the formula and the new row. Sheet offers
the command only when the enlarged table fits the same limits
as a paste.

To total several columns, open Budget.tsv and select B2 through C3.
Choose **Sum 2 columns**. Row 4 shows 32 for each day. Change a lunch
cost to update that day's total. With space below the selection, Sheet
offers the command only when every destination is empty. One undo
removes the entire set of totals immediately after you add them.

For a running total, put `=SUM(D$2:D2)` in E2. Select E2 and press
Shift+Down twice. Choose **Fill down** or press Ctrl+D in the grid.
E4 now contains `=SUM(D$2:D4)`. The dollar sign fixes the first row.
An edit to D2 changes all three totals.

Fill down copies the top row of the selection into the rows below.
It works in either selection direction and across columns, including
columns outside the view. Empty cells clear the cells below them.
In formulas, `A2` and `$A2` advance by one row per step. `A$2` and
`$A$2` stay fixed. For example, filling `=SUM(C1000:E1000)` down
one row gives `=SUM(C1001:E1001)`. A reference beyond the table
gives `#REF!`.
The command leaves the input alone. Press Ctrl+Z once to undo the fill.

For a monthly forecast, put the months across row 1, quantities in row 2
and prices in row 3. Apply `=A2*A3` to A4. Click the number 4 to select
the row and press Ctrl+R in the grid. Each month now uses its own
quantity and price. To see the running total, apply `=SUM($A4:A4)` to
A5, select row 5 and choose **Fill right**. In L5 the formula reads
`=SUM($A4:L4)`. Include all five rows in the file before opening it.

Fill right copies the leftmost column of the selection across every
selected row, including columns outside the view. In formulas, `A1`
and `A$1` advance to the right. `$A1` and `$A$1` keep column A. A
reference past Z appears as AA or later and gives `#REF!`. If either
fill would take a cell past 256 characters, that command is disabled.

To add a similar display shortcut, declare `aria-keyshortcuts="Control+D"`
on a visible button. The display accepts Control with A through Z
and checks each modifier. It leaves Ctrl+Alt letters to Windows for
AltGr input. The native field handles its own editing shortcuts.

To change several cells, select one starting cell. Replace the input
with tab-separated rows or type a column using Enter between rows.
For example, start at B2, enter 50, press Enter and enter 27. Check
the destination **B2:B3** below the grid. Choose **Apply 2 cells**.
Undo restores both quantities. A blank cell clears the old value.
Pasting keeps formula references exactly as entered.
Apply stays disabled when the whole destination matches the draft.

You can also select the destination first. Select B3, hold Shift
and press Up. The same two values fill B2 and B3 from top to bottom.
The draft must have exactly as many rows and columns as the selection.
Press Escape to return to one starting cell.

Paste a rectangle in the input. Each row needs the same
number of columns. One final line break ends the last row. The
entire replacement, including tabs and line breaks, must fit in
4,096 UTF-16 units after Windows converts CRLF to LF. For example,
512 rows of seven digits each fit with a line break after every row.
A longer paste leaves the previous draft intact. Check the destination
and draft before applying it. Each cell still has a 256-unit limit.

To paste past the edge, select one starting cell. **Apply** stays
disabled. Check the destination at the bottom, then choose **Expand
and apply**. Sheet adds only the rows and columns needed for the
paste. Ctrl+Z in the grid restores the previous size and cells in
one step. The table must still fit in 4,096 rows, 26 columns and
6,144 cells including blanks.

Sheet keeps up to 128 changes in this window. Ctrl+Z and Ctrl+Y undo
and redo a change in the grid. Inside the input, they edit the
draft. A new change after Undo drops the redo history.
Sheet reserves 256 UTF-16 units for each edit. Larger pastes can
share another 32,768 units in this window. If a paste needs more
space, undo a large paste or save a copy and reopen it.

Apply the draft before choosing **Save a copy** or pressing
Ctrl+Shift+S in the grid. Choose a new `.tsv` name. The copy keeps
formulas even when the grid shows their values. It includes empty
cells through the last column of every row. That padding counts
towards the 64 KiB limit. The original stays unchanged. Sheet still
asks before discarding changes when you close the window. The
prompt appears below Find, keeping both inputs in place. Choose
**Keep editing** or press Escape to return to the table. To discard
the changes, tab from **Keep editing** to **Discard and close** and
press Enter.

Use the arrows, Home and End to move. In the grid, Ctrl+Arrow moves
to the end of a block of values. Across a gap it finds the next
filled cell, or the table edge if the rest is empty. A formula
counts as filled even when it reports an error.
Press Page Down or Page Up to move through long columns. Sheet
leaves one row in common between full pages. In a table with at least
13 rows, start at B3 in the original window size. Page Down takes
you to B8. Shift+Page Down selects B8 through B13.

Hold Shift while moving to select a rectangle. Press Ctrl+A or choose
**All** to select the table. Escape returns to the active cell.
Click a column letter or press Ctrl+Space in the grid to select the
whole column. Click a row number or press Shift+Space for the whole
row. The field keeps its own shortcuts. Copy includes hidden cells.
To paste, match the entire selection, even for a one-cell column.
If the draft would exceed 4,096 UTF-16 units, select a smaller range.

To set every selected cell to one value, select the range and
enter a number or plain text in the draft. Check the address on
**Set** before choosing it. In [Sales.tsv](../../apps/sheet/Sales.tsv),
set B3:B6 to `Paid`. North totals 138 and South totals 159. Ctrl+Z
in the grid undoes the whole change. For formulas, use Fill down or
Fill right. Apply and Ctrl+Enter still require a matching block.

With an empty draft, select a range to see the sum, average and
number of numeric cells in the status line. Try B2 through B7 in
[Market.tsv](../../apps/sheet/Market.tsv). The six quantities total
139 and average 23.1667. Press Escape to return to one cell.

The summary uses displayed values, even in formula view. It includes
zeroes, skips labels and blanks, and reports errors in place of a
partial total. It rounds to four decimal places and keeps tiny
nonzero values visible. A formula can use more precision. Edit
instructions and size warnings take priority over the summary.

Sheet starts with room for six columns. Widen the window to see
more. At 1,200 logical pixels, a table with twelve columns fits
across the grid. Choose **Wider** to use that space for six longer
values. **Compact** restores the twelve columns.

Use the arrows beside the column letters to browse without moving
the selection. Choose **Show** and the cell address to return.
For example, at the starting size, press Shift+Right six times
from A1 to select A1 through G1. The grid shows B through G.
Copy includes A1 even though it is out of view.

For a table with column names in row 1, choose **Headers**.
Each letter stays visible beside its heading as you scroll. A blank
heading leaves the letter alone. A formula shows its result even in
formula view. Choose **Letters** to hide the headings. Row 1 still
belongs to the table. Leave it out of a sort selection.

Switching between **Wider** and **Compact** brings the active cell
back into view and keeps the range, draft and edit history. When
browsing, one column stays in view between pages. More can stay
visible at the edge of the table.

F5 switches between values and formulas. Numbers line up on the
right. Labels, errors and formula expressions start on the left.
Press Ctrl+C or choose
**Copy cell** or **Copy range** to copy the displayed text. Sheet
preserves empty cells and separates columns with tabs. If the text
exceeds 64 KiB, select a smaller range.
When copying several rows of one column, Sheet adds a final line
break if the last cell is empty. Pasting the column then clears
the corresponding cell at the destination.

Give a virtualized list a positive literal row estimate such as
`estimated-item-height=42`. A state value or a computed height can
trigger `list.estimate` before Windows opens the display. Use a fixed
estimate even when individual rows have different heights.

When building a virtualized grid, use `listStyle="none"` on the list.
This lets the header and the rows use the same widths without a
platform list inset shifting the cells.

Drop a UTF-8 `.tsv` or `.csv` file onto the executable. The extension
chooses tabs or commas. In CSV, put double quotes around a field that
contains a comma. Double any quote inside it. For example,
`"Tea, 12"" box",3,4,=B1*C1` puts `Tea, 12" box` in A1 and 12 in D1.
Keep each record on one line. Remove tabs from CSV fields so copying a
row preserves its shape. Sheet accepts CRLF, LF or CR between records.

CSV opens with **Save TSV**. This writes a new tab-separated file
with the decoded cells. CSV quotes do not disable formulas. Sheet
keeps their source even if the calculation fails. Check the sources
in Show formulas before using the copy in another spreadsheet.

The preview opens up to 64 KiB, 4,096 rows, 26 columns and 6,144 cells.
Count every row at the width of the widest row. One column can hold
4,096 readings. Two columns fit 3,072 rows, six fit 1,024 rows and
all 26 fit 236 rows. Press End to reach the last cell even when
its column starts outside the view.
Omit null characters. The original file stays unchanged.

[Sheet](../../apps/sheet/app.contract) can keep rows above an edit
when no formula in those rows reads across the boundary. Try this
four-row CSV. Change A4 to 10.

```csv
1,=SUM(A1:A2)
2,
3,=SUM(A3:A4)
4,
```

The second total rises from 7 to 13. The first stays at 3.

The worker returns rows 3 and 4 together because B3 reads A4.
The first pair stays in the grid. Change B1 to `=SUM(A1:A2)+B3`.
Now editing A4 returns all four rows. [TypeScript](../../apps/sheet/app.ts)
replays the input and applied edits and evaluates every formula in
order. This preserves the same read limit and error results even
when the [reply contains only two rows](tests/sheet/history.rs).

For a packaged app that needs to copy text, enable `copy-text` and
embed [app.json](../../apps/sheet/app.json) in `Sources::MANIFEST`.
List `clipboard.write` in its grants. Use `copyText(text)` in a
button's press action. A result that arrives later cannot copy text.
The window must keep focus until the write completes. The display
accepts plain text up to 64 KiB of UTF-8 without embedded nulls.
It cannot read the clipboard.

## Export a text file

Enable `text-export` in the Windows embedding, set `Sources::TEXT_EXPORT`
and provide `Sources::MANIFEST` with the `fs.write doc:/` grant.
Call the text form of `saveFile` in a press action.

```text
  action saveCopy:
    saveFile("export", text=body, suggestedName="Draft.md")
```

Use one filename ending in `.txt`, `.md`, `.tsv` or `.json` and up to 64 KiB
of UTF-8 without nulls. Only a foreground press can open the picker.
Windows creates the new file at the chosen location. The extension
must match. Cancellation leaves the folder unchanged. A failed write
shows an error. The action receives no path or success indication.
Keep edits available for another attempt.

To export a playlist, enable `player` and provide
`Sources::playlist_names` in addition to the export grant. Construct
[`PlaylistNames`](src/playlist.rs) from the media selection. Use
`names()` to supply the filenames to Contract. Pass their current
order to `saveFile` as one name per line with a suggested name
ending in `.m3u8`. The picker opens only for a complete permutation
of those names. On import, `order()` returns indices into the original
selection. See [Player](player/main.rs) and its
[save action](../../apps/player/app.contract).

## Drag text to an editor

Enable `text-drag` on `exact-windows`, set `Sources::DRAG_TEXT` to
`true` and grant `clipboard.write` in the packaged app. Include a
[copy command](#keep-a-reply) so the same text is available by
keyboard. Use a link to the reader as the mouse grip.

```contract
      link href="#reader" draggable=true dataTransfer=DataTransfer(text=content) press=readPreview:
        text "Drag text"
```

In [Files](../../apps/files/app.contract), a click opens the reader.
Moving the held mouse beyond the system threshold offers the open
text to other apps. A target can read it during hover, even if the
user then presses Escape. Only offer content the user chose to share.

Windows offers a copy as Unicode text. Use a nonempty string of up
to 64 KiB in UTF-8 without a null character. The host converts line
breaks to CRLF without opening the clipboard. It sends no paths,
HTML or private items. The link must stay visible with the same ID
and presentation until the drag starts.

## Browse a folder

Build [Files](../../apps/files/app.contract) on Windows.

```powershell
cargo build --release -p exact-windows --features files --bin exact-files
.\target\release\exact-files.exe
```

Choose a local folder at launch or pass its path as the only argument.
Use a Unicode path on a local drive. Files rejects network drives and
reparse points, including junctions anywhere in the selected path.
For a linked folder, choose the original folder instead.

Drop one folder on the file list in an open window. Check the path,
then choose **Yes** to open a second window. **No** cancels. The first
window keeps its current folder and filter. Use the picker for paths
longer than 512 UTF-16 units. The shell can show a drop cursor even
for a file or several folders. Files checks the offer on release.

To accept folder drops, link `folder-drop` and set
`Sources::OPEN_FOLDER`. The callback runs on a worker after native
confirmation. Validate the folder there. Keep the original session's
grants unchanged. Files passes the opened directory as the new
process's standard input handle. Its command line contains no path
to the selected folder.

Choose **A–Z** beside the folder name to reverse the order. **Z–A**
switches back. Files uses Windows shell order, so Day 2.md comes
before Day 10.md. It sorts all names before showing the first page.
Changing order clears the selection and keeps your filter and search.
For text searches, it reads the files on the new first page.
Back restores the parent folder's page and order.

Choose **Newest on page** to see recently modified files first, with
their dates and times in UTC. Files with unknown dates follow dated
files. Press F5 to pick up changes made since the page opened.
Choose **Largest on page** to see the biggest files first.

Both sorts put folders after files. Choose the active sort again to
return to name order. A single selection and its preview stay open.
Changing the sort clears a group selection. Each page still contains
the same names. To compare files across pages, narrow the folder search to
128 results or fewer. Text results and **All names** stay in name order.

Press Ctrl+F or click **Filter names** and type part of a name. The
filter applies to the current page of up to 128 items. Changing the
search term shows the first match, even after End. Paging and Refresh
keep the filter active. Press Ctrl+A and Backspace in the
field to clear it. Press Tab to return to the folder controls.

Press Enter in the filter or choose **Search folder** to find names
on every page of this folder.
The search skips subfolders' contents. Files shows the applied term and
total above the list. The count below the list is for this page.
Next, Previous and Refresh keep the search. If the last page disappears,
Files shows the last page still available.

In a folder with 129 to 8,192 items, choose **All names** or press
Ctrl+G. In a name search choose **All matches**. If you selected
one item, the list starts at that name when it is still present.
Otherwise it starts at the top. Filter the list with Ctrl+F.
In the list, use Home, End or the up and down arrows. Press Page Down
or Page Up to move by a screen of names with one row of overlap.
At the initial window height, each press moves six names. Make
the window taller to move farther.
Click a name or choose **Show on page** to reveal it without opening
it. The button’s accessible label includes the selected name. Moving the
highlight cancels a held press. Escape returns to the page and keeps
your filter.

The [worker](files/main.rs) reads names without fetching file details
or replacing the page's keys. [Contract](../../apps/files/app.contract)
filters the names locally. Revealing an entry reads its current page
and selects the exact name. A new file with that name can take the
place of the old one. Use pages for larger folders or when the names
exceed 1 MiB including four bytes per name.

To find a passage in notes, type the words and choose **Find in .md
and .txt**. Files checks up to 128 names with those extensions in
this folder per page. It reads complete UTF-8 files up to 12 KiB,
skipping unavailable, oversized and non-text entries. The search
matches a literal phrase on one line after lowercasing both sides.
Each result shows the first matching line number and an excerpt.

Hit and skip counts apply to this page. Try Next even if the page
has no hits. Next, Previous and Refresh read the selected page again.
Preview reads the file again. It highlights the first matching
line in this copy and shows its current number. When possible,
it shows a line of context above and below the match. If the phrase
is gone, the preview says so and shows the updated text.
Choose **Expand** or press Ctrl+Enter to read more. Press F3
or Shift+F3 to move between matching lines. Both wrap. A line
with several matches counts once. Escape returns to the list.
The preview and reader keep the same match until you hide the
preview or select another file. Press Enter in the field
to switch back to searching names.

Typing filters the current results immediately. Choose **Search folder**
again to run a new search. Clear the field to see every result on this
page. **End search** or opening a folder shows all names on the page.
The text stays in the field. Edit it to filter again or press Enter in
the field to search the new folder. In Photos, return to **List** to
reach the search controls.

Click a folder to enter it or a file to see its byte count.
Right-click a row to open a folder or preview a file. The menu also
offers **Copy name** and **Refresh**. Files cannot change your files.

To group files, select a file and press Shift+F10. Choose **Select
same extension on page**. For example, selecting Walk.md also marks
Winter.trip.MD. It skips folders, Walk.md.txt and files outside the
filtered page. A leading dot alone gives no extension. The command
needs at least two matches. Press Ctrl+C to copy their names in
list order or Escape to clear the group.

Select a nonempty `.md` file in a name listing. Press Enter to
preview it and Ctrl+Enter to expand it. Press Ctrl+R for **Reading
view**, then again for **Source**. The [styled build](#format-read-only-markdown)
also shows headings, emphasis and code. Links stay inactive.
**Copy source** and **Drag source** include the Markdown punctuation.
Text search keeps the source lines so F3 can find each match.

In an expanded Markdown or text file, press Left or Right to open
the previous or next .md or .txt file on this page. The reader
uses the current sort and filter. Each file opens in source view.
If the file is gone or too large, keep moving with the arrows.
Escape returns to the list with that file selected.

In a text preview, choose **Copy text** or press Ctrl+Shift+C to
copy the whole open text. This includes lines outside the window
and leaves out search highlighting and line numbers. To pick up
edits on disk, close and reopen the preview first. Ctrl+C copies
the file name when the filter is out of focus. To send the open
text directly to an editor, [drag from **Drag text**](#drag-text-to-an-editor).
The receiving app can read the text before you release the button.

In a folder with more than 128 items, press End to select the last
row on the first page. Press Down for the first row on the next page.
Press Up to go back. Check the name before pressing Enter. The
contents of the folder can change between pages.

The arrows also cross pages after **Search folder**. While filtering
one page or reading text search results, use Ctrl+Page Down and
Ctrl+Page Up to change pages.

Select a file to read its byte count. Rows show sizes in binary
units. A KiB is 1,024 bytes. For a range of files, the count includes
a combined size, rounded once. A folder or unavailable item in the
range hides the total. Refresh the page to check for size changes.

To copy a list of names, click a file or select a row with an arrow.
Hold Shift and click the last row. A folder joins the selection
without opening. Keep holding Shift and click another row to move
the same end, or press Up, Down, Home or End.

Ctrl-click to add or remove a single row. Ctrl+Shift-click adds
the rows from the anchor through the clicked row. Ctrl-click
sets the anchor to the active row.
Use Ctrl+Shift with Up, Down, Home or End to add rows from the
keyboard. Shift alone starts a range from the anchor and drops
any other rows. Removing the active row makes the first remaining
row active. Check marks identify the selected rows when you
choose several entries.

To pick separate entries with the keyboard, select the first with
Up or Down. Hold Ctrl and use Up or Down to move the outline to
another row. Press Ctrl+Space to add that row. Press it again to
remove the row. Copy names follows the selection, so you can move
the outline to inspect another row before copying.

Outside the filter, Ctrl+A selects all
matching rows on the current page, up to 128. Check the count and
choose **Copy names** or press Ctrl+C. Paste into a text editor to
see one name per line in list order. Clipboard history can keep a
copy. If the list exceeds 21,845 UTF-16 units including line breaks,
select fewer rows.

Press Escape or choose **Clear** to drop the range. A plain arrow
returns to one row. Right-click selects only the row under the
pointer. Filtering, changing pages and Refresh clear the range.
While editing the filter, Ctrl+A and Ctrl+C act on its text.

Select a file and choose **Preview** to read UTF-8 text up to 12 KiB
or see a still PNG, JPEG, WebP, HEIC or AVIF. HEIC and AVIF require
the corresponding Windows codecs. If one is missing, the thumbnail
stays blank and the preview shows an error. Choose an image up to
8 MiB. The limit is 8,192 pixels per side and 4,194,304 in total for
PNG, WebP and progressive JPEG, 8,192 per side and 16,777,216 for
HEIC and AVIF, and 67,108,864 for sequential grayscale or RGB JPEG.
The dimensions above the preview include rotation and describe
the original image.
Select the file with the arrows and press Enter. Press Enter again
or Escape to close the preview. Choose **Clear** to deselect the file.
Changing the selection or filter closes it too. A preview shows the
file as it was when you opened it. Close and reopen it to read changes.

To fill the monitor, press F11 with the list or preview focused.
Press F11 again or Escape to restore the window. If you expanded
a preview, it stays expanded until you press Escape again.
On a wide display, the filter stays above the list. Expanded text
wraps in a narrower column. Pictures can use the full width.

To keep several rows aligned, give them a shared Contract style.
[Files](../../apps/files/app.contract) applies `style=[FolderColumn]`
to lists, controls and status messages. The style sets `width="100%"`,
`max-width=1120` and `align-self="center"`.

In an image preview, choose **Expand** or press Ctrl+Enter. Left and
Right move through pictures on the filtered page. Home and End jump
to the first and last picture on that page. You can move past an
unreadable file. Press Escape to return to the list or the matching
group in Photos. Files reloads that group's thumbnails when you
return. Press Escape again to hide the preview.

In a text preview, choose **Expand** or press Ctrl+Enter. Page Down,
Page Up, Home, End and the vertical arrows now scroll the text.
Press Escape or Ctrl+Enter to bring the selected row back into view
and keep the preview open. Press Escape again to close it. **Hide**
closes either view in one step.

When building a reading view, leave padding inside a focusable
scroll area. Windows draws the focus outline inside its edges.
Files reserves six pixels on each side of the expanded text.

Choose **Photos** to see up to four pictures from the filtered page.
Start at a selected picture or the first match. Left and Right move
one picture at a time across groups on this page. Press Enter to
preview a picture. Enlarge the window to see more detail. Left and
Right now open the adjacent previews.
Page Up and Page Down switch groups and close the preview.
Escape closes the preview, then returns to the list at the selected
file. Changing the filter also closes Photos.
An unavailable picture keeps its name and place. Choose **Preview**
to try reading it again. Files skips offline data in a chosen folder.

Files enables `paired-arrows` and sets `Sources::ROOT_ARROWS` to
keep two matching arrow presses queued on the same frame. Opt in
only when a single permanent root handles navigation and both steps
operate on the same collection. Consume each step with `preventDefault()`.
Changing focus cancels the second step. A fast reply to the first
step waits until the display checks the next queued message.
Modifiers and auto-repeat keep individual dispatch.

With `ROOT_ARROWS` or `ROOT_HORIZONTAL`, set `Sources::BUTTON_KEYS`
to bind the same action on buttons inside the root.
In [Files](../../apps/files/app.contract) the root binds `keydown=navigate(-1)` and each row button binds
`keydown=navigate(i)`. In `navigate(rowIndex: number, key: string,
event: KeyboardEvent)`, a negative index means the key reached
the root. A row calls `stopPropagation()`, because the key would
go on to the root and act twice. Tab moves focus without
requiring a second cursor in application state. A button listener
gets one key at a time.
Leave this option off for grids.

For a grid, enable `paired-arrows` and set `Sources::ROOT_GRID` to
the id or test id of its permanent focus target. [Sheet](../../apps/sheet/app.contract)
uses `selection`. Update the cursor synchronously in the root
handler, focus the target and call `preventDefault()` on every
move. With no focus yet, the first arrow can establish it if the
display shows just one eligible target. Up to four adjacent plain
arrows can share a frame, even when they change direction. In Sheet,
three Rights and a Down from A1 select D2. With the grid focused,
Home or End can also pair with one arrow. A field, a competing
shortcut, a focus change or a request ends the sequence.

For horizontal movement without a grid, enable `paired-arrows` and set
`Sources::ROOT_HORIZONTAL` to true. [Player](../../apps/player/app.contract)
binds its transport action on the root and on each queue title.
Check the modifiers and repeat flag, update the target synchronously and call
`preventDefault()` for each handled step. Keep the same navigation
scope and focus throughout, including when nothing has focus. Leave
shortcut bindings off those two keys. A focused slider takes its own
steps. At the root, up to four adjacent key presses can share one
frame. A title binds the row index for Up and Down, so its keys
dispatch individually.

To support a single image preview in a packaged app, enable
`picture-preview`. Give each window a [PicturePreview](src/picture.rs)
through `Sources::preview`. Clone it for that window's serial worker.
After checking the file grant and read limit, call `publish` on the
worker. Return the source key and dimensions in a resource reply.
Bind the key to one `image` with explicit dimensions and
`object-fit="contain"`, as in [Files](../../apps/files/app.contract).
Each publication replaces any unclaimed snapshot. The painter holds
the displayed picture until it unmounts. Ask for a fresh snapshot
when reopening the preview. The painter copies pixels directly at the
original size. When each displayed pixel covers at least eight source
pixels on both axes, it averages an eight-by-eight grid of samples.
Other sizes use bilinear filtering. Both filters weight colours by
alpha so transparent pixels leave no fringe.

For user-selected local files, enable `local-photos` and construct
the preview with `PicturePreview::local_files()`. Large sequential
JPEGs can then decode at a reduced size for the preview and each
thumbnail, and HEIC and AVIF stills decode with the installed Windows
codecs. Keep reads on the directory worker. Embedded images
and `PicturePreview::default()` keep the ordinary pixel limit.

For groups of up to four thumbnails, call `begin_thumbnails` with
`Answer::key()` before dispatch. On the serial worker, call
`thumbnails` with the same key, distinct file IDs and a function
that checks the grant and limits each read to 8 MiB. The reply lists
sources in order. Show a fallback for an empty source. Set
`Calls::cancellable` to true and forward retired keys to
`cancel_thumbnails`. Pass `None` on close. See the
[Files worker](files/main.rs) and [view](../../apps/files/app.contract).

For embedded pictures, enable `embedded-pictures` and declare a native
source in the [document binding](script_file.rs). Use
`Script::with_native` to run the source on the window's TypeScript
worker. Call `PicturePreview::embedded` with at most 1 MiB of base64.
It returns the same record as `PicturePreview::record` for a byte
slice. Declare `source: string`, `width: number` and `height: number`
in that order. See [Chat](../../apps/chat/app.contract) for the
resource gate and the loading and error states.

Use Up and Down to select a row. Home and End jump to the first and
last rows on the page. Enter opens the selected folder or toggles
the file preview. Ctrl+C copies the display name. Press Shift+F10 or
the Menu key for the shortcut menu. Escape dismisses it.
To return to a folder's results, choose **Back** or press Alt+Left
or Browser Back in the list. Files remembers up to 32 parent pages
and name searches. It keeps any new text you typed in the filter.
Back highlights the folder you left if its name is still visible.
Use Up or Down to continue from that row. Editing the filter while
the parent loads cancels the highlight.
Choose **Forward** or press Alt+Right or Browser Forward in the list
to retrace those steps. The folder must still appear on the current
page under the same name. After a text search, Forward opens page one
without scanning file contents. Opening a folder directly, Up, Home
and End search clear the forward history.
Alt+Up opens the parent folder on its first page without filters.
Ctrl+Home returns to the starting folder and clears the history.
F5 refreshes the listing. Ctrl+Page Down and Ctrl+Page Up change pages.

The [host](files/main.rs) embeds the Contract and holds the chosen
directory open. A worker filters and sorts the names for each listing,
then requests metadata for at most 128 entries. The Contract renders
the visible rows and handles the page filter, selection and paging.

With `file-picker` on Windows, use
[`exact_windows::sort_file_names(&mut names)`](src/win32/choose.rs)
on a worker before assigning row keys or selecting a page. Pass a
`Vec<String>` of leaf names. Windows compares numbers by value and
ignores case. Exact breaks ties by the original name. Use this order
for display only. It can change between Windows versions.

To offer a shortcut menu, enable `shortcut-menu` and set
`contextPopover` on the trigger to the id of a `popover="auto"`
column with `role="menu"`. Put one to 32 text buttons directly
inside it. Give each a press action, the same id as its
`popovertarget` and `popovertargetaction="hide"`. Use plain labels
of at most 256 UTF-8 bytes. The trigger's optional `contextmenu`
action can update selection before Windows reads the labels and
disabled states. See [Files](../../apps/files/app.contract).

## Filter a list with a native text input

Enable `fields` and set `const SINGLE_INPUT: bool = true;` in the
packaged app's [Sources](files/main.rs) implementation. The loose
runner selects this itself for a plan with an input. Put one
input or textarea outside the list. Give it a label. Its length is
at most 4,096 UTF-16 units, or `maxlength` if that is less. Bind its value to a local
string. The input action alone writes that string. Its first statement
must assign the argument directly to the bound state, before any reset.

```text
  state query = ""
  state cursor = 0
  action filterPage(value: string):
    query = value
    cursor = 0
  view:
    column:
      input value=query input=filterPage inputmode="search" aria-label="Filter this page" maxlength=128 height=34
```

The input can sit in a tab or an `if` branch. Showing it creates a
native editor from the bound string. Hiding it destroys that editor
with its selection and undo history, and moves keyboard focus to the
window. Edits still queued for the old editor are dropped. A repeated
body can contain the input if one copy is visible at a time. A second
visible copy closes the window with an error.

For one permanent single-line search field, set `inputmode="search"`
and `const FIND_KEYS: bool = true;` in the display's `Sources`
implementation. Leave `PICKER_SHORTCUT` unset. Handle F3 in Contract
`keydown` and use `event.shiftKey` for direction as in
[Chat history](../../apps/chat/app.contract). Move the result cursor
without setting focus. This keeps the caret in Search. The text
service gets the key first. A change of focus or draft revision
cancels a pending command.

For a primary click, a `press` action can take a `MouseEvent` after
its bound arguments. In [Files](../../apps/files/app.contract),
`press=choose(item, i)` calls
`action choose(item: Entry, index: number, event: MouseEvent)`.
Use `event.shiftKey` to extend the selection and `event.ctrlKey`
to add or remove rows. The other modifiers are `altKey` and `metaKey`.
`clientX` and `clientY` locate the release in layout pixels from
the top left of the client area. `offsetX` and `offsetY` measure from
the button’s padding edge. A double click gives `detail` 2 on its
second release. Keyboard and assistive activation supply false
modifiers, zero coordinates and a count of zero.

To start with a permanent input ready for typing, add
`autofocus=true`. Use a literal boolean. If two inputs request
focus, the first in reading order wins. This applies once when
the display opens. A later reply or resize leaves focus where
the user put it. See [Notes search](../../apps/notes/document/search.contract).

For two independent editors, enable `paired-fields` and set
`const INPUTS: usize = 2;` in the display's `Sources` implementation.
Give each field its own string and input action. Place both in fixed,
separate areas outside any scrolling or conditional content. Each
keeps its own text selection and undo history. In
[Sheet](../../apps/sheet/app.contract), Enter in the single-line
Find field runs a search without editing the multiline draft.

To give one textarea a Ctrl+Enter command, set the following constant
in `Sources`. The first id names the textarea. The second names a
button with a press action.

```rust
const CTRL_ENTER: Option<(&'static str, &'static str)> = Some(("draft", "commit"));
```

Use Contract `id` on both controls. Assign the button id only while
the action is appropriate. For example, Sheet removes the binding
when the draft becomes empty. The key acts only in the named editor
and requires a single enabled target. It leaves Enter available for
line breaks. A button's `aria-keyshortcuts` applies across the window.

Derive the matching rows in Contract. Track selection with a stable
row key to keep the same item across filters. To start at the first
match instead, follow `query = value` with `cursor = 0` in the same
action. After assigning the input, you can reset other transient
state with number, boolean or string literals or an empty list.
For example, Files clears selected keys with `subset = []`.
Write the reset directly. Calls and computed lists are rejected.

Windows runs your input action for each edit in order. During fast
typing it can draw the result of several edits together. Enter and
composition end the group. A click still belongs to the frame the
user saw when they pressed the button.
[Chat](../../apps/chat/app.contract) keys the results pane by query
so its scroll position resets with the cursor.

A display with fields reserves room for 4,096 queued edits that
insert up to four UTF-8 bytes outside composition. They share one
ordered queue with 256 other inputs, including releases, composition
and larger pastes. These limits count outstanding messages. Repeated
replacements can still exhaust a limit and end the preview.

The window keeps the editor mounted across frames. While the field has
focus, Windows handles text and editing shortcuts. Tab and Shift+Tab
use the display's reading order.

To reveal a row after a resource loads, use a keyed change task
like the one in [Files](../../apps/files/app.contract). [Sheet](../../apps/sheet/app.contract)
uses the same pattern with two native inputs to reveal a new row
after recalculation. The task can run one `scrollIntoView` command. Use
literal arguments or read state and derives directly. For example,
`block="start", offset=-26` leaves room for the preceding 26-pixel
row when available. Put the condition in the task gate. This keeps the task from writing the
draft, changing focus or triggering itself.

Add `submit=searchFolder` to a single-line input to handle Enter.
Use an action without parameters. Read the bound string there and
leave it unchanged. Windows delivers the edits before the action.
Enter used to commit an input method composition stays with the
editor. [Files](../../apps/files/app.contract) uses the same action
on its search button and ignores repeated searches while waiting.

Use a plain `textarea` to preserve line breaks when pasting text.
Windows converts CRLF to LF before sending the edit. Use LF in the
initial string. Enter inserts a line break. Tab leaves the field.

### Load text into a live editor

Enable `range-text` and give the target field a unique `id`.
[Sheet](../../apps/sheet/app.contract) uses
`setRangeText("draft", active.source, 0, 4096, "end")` to replace
the entire draft. The last offset is the field's maximum length.
Windows clamps both UTF-16 offsets to the current text. An offset
inside a surrogate pair cancels the edit.

Omit the offsets and mode to replace the current selection. With
offsets, choose `"select"`, `"start"`, `"end"` or the default
`"preserve"`. Use one call per action and omit `focus`. A successful
edit focuses the field. The input action receives changed text once.
Undo in the field restores the old text and selection. A newer draft,
an active composition or a result over `maxlength` cancels the request.

## Open a Markdown note

Build the [Notes document](../../apps/notes/document/app.contract) on Windows.

```powershell
cargo build --release -p exact-windows-form --features format-bar,note-search,field-drop --bin exact-notes
.\target\release\exact-notes.exe
```

You can copy `exact-notes.exe` on its own and rename it to `Notes.exe`.
It includes the editor and search plans. It ignores any `Notes.plan`
left by a previous version. For a portable upgrade, close all Notes
windows before switching executables. Keep your notes outside the
download folder.

Choose up to eight local
`.md` files or type a new name. You can also drop the files onto
the executable. Each opens in its own window. For example, to edit
two notes side by side, run `.\Notes.exe Saturday.md "River walk.md"`.

### Drop text into a note

In Files, preview a small text file. Hold the left mouse button on
**Drag text** and drag into the body of a note. Release when the
insertion bar appears where you want the text. A copy leaves the
original file and the clipboard alone. It leaves selected text intact.
Press Ctrl+Z to undo the insertion and restore your selection.

The optional `field-drop` feature accepts plain text from programs
that offer a Unicode copy. The limit is 64 KiB of UTF-8 after line
endings become LF. Scroll to the destination before dragging. Close
Find, Replace or the outline first. If the bar disappears, aim again.
You can also copy the text and press Ctrl+V.

### Search several notes

Press Ctrl+Shift+O in the editor or choose **File → Open notes folder**.
Pick a local folder of Markdown notes. Notes reads only the top level.
Numbered journals appear in Windows shell order, as in Files.
With up to 32 Markdown names (including `.MD`), you can search
names and saved text. For example, a 20 KiB journal appears as
**Name only** beside a short note. You can search for the journal
by name and open it. Only the short note offers a preview.
In a larger folder, start by searching names.
Press Enter to review the selected name, then Enter again to open
the current file with that name. It may have changed since you
chose the folder. The list fits up to 8,192 names and 1 MiB of
UTF-8 including four bytes per name.

To find a phrase without knowing a name, type it and choose
**Find in text**. Check the phrase and the number of names before
choosing **Search folder**. Notes starts at the first listed name,
even when a name filter hides it. It searches saved text only.
For example, search for `ferry back` in a folder of daily journals.

Each pass checks up to 1,024 names or stops after 32 matching notes.
Check the name range and skipped count even if nothing matched.
**Continue** replaces this group and resumes with the next name.
Open a result to edit at the chosen occurrence. To try a different
phrase, type it in the search field and confirm a new search from
the first name. Clear the field to return to the current group
without reading any files. **All names** returns to the original list.
Reopen the folder to include new names.

To search a smaller group, filter the list to 32 names or fewer by
typing part of a project name. Check the count and choose
**Search in 3 notes** for three matches. This opens a new search
of just those files, including any matches offscreen. Type a
phrase to find it in the saved text. Notes over 16 KiB remain
searchable by name. To search a different group, choose **All names**
in the results and type another filter. This restores the original list
with an empty search field, even if every file was skipped.

Use **Choose files** to search the text of up to 32 individual
notes in a larger folder. From the editor, press Ctrl+Shift+F or
choose **Search → Find in notes** to start with individual files.

To start a note from the folder results, press Ctrl+N or choose
**New note**. This also works in an empty folder. The command is
available below 32 Markdown files, including skipped files. Search
closes. Check the folder in the save dialog and choose an unused
name. Cancelling leaves the folder unchanged.

To start with a picker, run `.\Notes.exe --notes-folder` for a folder
or `.\Notes.exe --find-notes` for individual files. Text search
reads saved copies once. It skips unreadable files, invalid UTF-8
and files over 16 KiB. In folder results, files over 16 KiB
through 16 MiB remain searchable by name. Opening a name reads
the current file under the 16 MiB editor limit. Both limits include
any UTF-8 byte order mark. Repeat the search to refresh the list.

Type part of a name or a phrase on one line. Press Enter in
the search field to move to the results. Home and End move the
caret in the field and visit the first and last notes in the
results. Use Up and Down to choose a match. Press Enter again to
open the first match, or the start of the file for a name match.
Ctrl+F returns to the field. Escape in the field cancels the search.

In text search, choose **Preview** or press Ctrl+R
from the results. The first view shows the saved Markdown source.
Press Ctrl+R again for **Reading view**. This uses one Contract
`text` with `markup="markdown"` for the whole note. Lists and
checkboxes become text. Links show their labels and stay inactive.
The [styled build](#format-read-only-markdown) also shows headings,
emphasis and code. Choose **Source** to see the
punctuation again. Left and Right visit matches in the source,
including text hidden in Reading view. Page Up and Page Down scroll
without changing the chosen match.

To compare results, use **Previous note** and **Next note**, or
Ctrl+Up and Ctrl+Down. These commands visit only the notes with a
preview. Each opens at the first matching word in the source, or
at the top for a name match with no matching text.
Press Escape to return to the results with that match selected.
Editing the search starts over at the first result.

From a text result or preview, **Open note** starts the editor
at the chosen match in the Markdown source. For example, search for
`ferry` in a note containing `Ferry out, ferry back`. Open Preview,
press Right once and choose **Open note**. The caret appears before
the second `ferry`. If another editor holds the lock or the file
changed, the search closes without opening a replacement.
Close the other editor and search again.

The optional `note-search` feature packages the
[search view](../../apps/notes/document/search.contract) with Notes.
For a picker in another packaged app, enable `picker-result` and call
`run_picker(plan, calls, "accepted")` inside `run_desktop`. Start
`accepted` as an empty string. Only the accept action should assign
the chosen key and call `close()`. Treat a missing result as cancellation.
Validate the returned key against the original choices before using it.
The [Notes worker](form/src/collection.rs) keeps paths out of Contract.

Pointer release, Enter and Space can return any offered key. With
`button-access` and `Sources::COMMAND_BUTTONS`, UI Automation can
also invoke a visible button to accept a choice. Moving focus alone
cannot return a choice. In Notes the Open button names the note and
the matching line. When a note has several matches the name includes
the match number. A new search retires the old button.

To add one Ctrl shortcut, set `Sources::PICKER_SHORTCUT` to a lowercase ASCII
letter and the only key the shortcut may return. In Notes the binding
is `Some(&('n', "new"))`. The [New note button](../../apps/notes/document/search.contract)
declares `aria-keyshortcuts="Control+N"` and returns `"new"`.
A focused input and its text service get the key first.

### Edit and save

Use UTF-8 with or without a byte order mark. Notes keeps an existing
mark on save and Save As. Heading navigation and text selection start
at the first character after the mark. The 16 MiB limit includes it.

From a note, choose **File → New** or press Ctrl+N. Choose an unused
name in a local folder. Notes creates an empty Markdown file before
you type. Closing it without typing leaves the empty file in place.
You can also run `.\Notes.exe --new` to start at this picker.

Use **File → Open** or Ctrl+O for an existing note. Both pickers run
in a separate process. Cancel to keep working in the current window.
**File → Close** or Ctrl+W closes just that window.

Use test copies. The editor saves automatically, including on close.
A dot before the file name means a save is pending. Switching to
another app asks the worker to save pending changes early. A switch
doesn't wait for the write to finish. Choose **File → Save**
or press Ctrl+S to save immediately. Close the first window before
reopening the same file. The empty `.exact-lock` file can stay beside
the note.

Folder search skips the temporary files from a save. A `.md.pending`
file may be incomplete. If Notes reports another edit in a
`.md.previous` file, close the editor and copy that file to an
unused `.md` name to compare the versions.

To start another version, choose **File → Save As** or press
Ctrl+Shift+S. Give the note an unused `.md` name. Check the title
before you keep editing. Earlier changes may already be saved in the
original. Undo still works in the new file. If you cancel or pick a
name that is taken, automatic saving continues in the original unless
that file also failed to save.

Select text and choose **Bold**, **Italic**, **Code** or **Strike**
above the note. **Link** adds or removes a link. Select one or
more lines and choose **Tasks** to turn them into a checklist.
Place the caret in a task and choose **Check** to mark it done.
Choose **Check** again to reopen it.

Tab moves from the note to the first button. Press Enter to apply
the command or Escape to return to the note. If space runs out,
use the Format menu. Build with `documents` alone to omit the buttons.

Open **Format** with Alt+O. Choose Bold, Italic,
Inline code or Strikethrough. Ctrl+B and Ctrl+I toggle bold and
italic directly. Markdown markers stay visible. Ctrl+Z undoes the
formatting in one step.

To add a link, select the label and press Ctrl+K. Type the destination
between the parentheses. With no selection, the caret starts inside
the empty brackets for the label. To remove a link, put the caret
in its label and press Ctrl+K. The label stays. **Add or remove link**
is also on the Format and right-click menus. Notes edits the Markdown
source and leaves the destination unopened.

Select several lines and press Ctrl+Shift+T to turn them into a task
list. Blank lines between tasks stay blank. Press the shortcut again
to remove the boxes. Press Ctrl+Shift+Enter on a task to check or
uncheck it. Both task commands appear on the Format and right-click menus.

To nest tasks, select the lines and choose **Format → Increase indent**
or press Alt+O, then C. Each line moves in two spaces. **Decrease indent**
(Alt+O, then D) removes up to two spaces or one tab. In a block quote,
the indentation follows the quote marker. Ctrl+Z restores all the lines
in one step.

For a heading, put the caret anywhere on the line. Press Alt+O,
then 1, 2 or 3 to choose a level. Repeat the same command to remove
the heading. To format several lines, select them and choose
**Bulleted list**, **Numbered list** or **Block quote** from Format.
Headings and lists replace existing list markers, including checked
boxes. Ctrl+Z restores them in one step.

Press Ctrl+G or choose **Search → Go to heading** for the document
outline. It opens at the current section. Compare duplicate titles
by their parent and line number. Use Home, End, Page Up, Page Down
and the arrows. Press Enter or double-click a row to jump. Press
Escape to keep the selection. Long titles have a 160-character preview.

Jump to the next heading with Ctrl+Page Down or the previous one with
Ctrl+Page Up. Both commands are on the Search menu. They skip the
current line and wrap around. The caret lands after the heading marker.
Headings inside quotes, code and table rows are skipped.

Press Enter in a bullet, task or numbered item to split it at the
caret. At the end, Enter adds another item. A new task starts
unchecked. Later numbers stay as written. Ctrl+Z undoes the split.
Press Enter on an empty item to finish the list. Use Shift+Enter for
a plain line break. Lines over 4,096 UTF-8 bytes, selections, table
rows and fenced code keep the usual line break.

Press Ctrl+F to find text in the active note. Select a short phrase
first to put it in the Find box. F3 repeats the search and Shift+F3
searches backward. Both wrap at the end of the note.

Choose **Search → Replace** or press Ctrl+H. If the selection matches,
**Replace** changes it and selects the next original match. Otherwise
the first press finds a match. Leave the replacement empty to delete
the match.

**Replace All** counts matches across the whole note. Check the file
name and count before confirming. Press Ctrl+Z once to undo the whole
change while the note is open. The note must fit in 131,072 UTF-16
units before and after Replace All. Use **Replace** for larger notes.

If a save fails, automatic saving pauses. Choose **Yes** to save
under a new name. Pick an unused Markdown path. After saving, the
window shows the new name and automatic saving continues there.
Choose **No** to keep editing the draft. Press Ctrl+S to retry
after resolving a file lock. If another program changed the file,
the editor refuses to overwrite it. Closing retries the save and
asks before discarding unsaved text.
An interruption can lose changes since the last save. The document
preview works offline and independently of the Notes account.

## Open a form and a routed app with one executable

Build the private preview with `apps` to open both kinds of plan.
Use a fresh build of each plan from this checkout.

```powershell
cargo run -p contract --bin contract -- build host/windows/form/letter.contract --target windows -o target/Letter.plan
cargo run -p contract --bin contract -- build host/windows/tests/reading-list.contract --target windows -o target/Reading.plan
cargo run -p contract --bin contract -- build host/windows/form/journal.contract --target windows -o target/Journal.plan
cargo run -p contract --bin contract -- build host/windows/form/packing.contract --target windows -o target/Packing.plan
cargo build --release -p exact-windows-form --features apps,exact-windows/directwrite
.\target\release\exact-windows-form.exe .\target\Letter.plan
.\target\release\exact-windows-form.exe .\target\Reading.plan /read/navigation
.\target\release\exact-windows-form.exe .\target\Journal.plan /stop/Bay
.\target\release\exact-windows-form.exe .\target\Packing.plan
```

Edit Subject and check the draft heading. Close that window and open
the reading list at **Navigate by keyboard**. Choose **Bookmark** and
return to the list. The app keeps each session in memory. With no
arguments the same executable opens Profile.

[Trip Journal](form/journal.contract) opens at **Bay**. Type a few words
in **Notes for the whole trip**. In **Next stop**, enter **Lake** and
press Enter. Try another stop with **Visit**. Press Alt+Left or Browser
Back to retrace the trip. Only the heading changes. The two fields keep
their text, selection and undo history.

In [Packing List](form/packing.contract), type a destination and press
Enter. Tab to **Reminder**, replace **Bring water** with **Bring tea**
and press Enter again. Focus moves to **Show reminder**. Press Enter to
reopen it. The reminder keeps your text and starts a new undo history.
The destination and packing list keep their existing undo histories.

Add `exact-windows/quads` to the feature list to try hardware D3D11
for the reading list. Forms keep their native fields and DirectWrite
layouts. A form without routes accepts only the root URL. A plan with any
field, including an inactive one, must meet the [form requirements](#open-a-compiled-form).
The preview shows an error if it cannot open a plan.

In a signed-in Windows session, [check the launcher](form/tests/desktop/runner.rs)
alone on a private desktop. The test edits fields through UI Automation
from another process and checks the heading after Back. With `markdown`
it also finds italic, bold and struck-through text at each end of a
long draft. It sends no system input. The second test starts the form with a
truncated plan and with an address that the plan does not have, and reads the
title of the error box. A person in the signed-in session can hear its sound.

```powershell
cargo test -p exact-windows-form --features apps,markdown,exact-windows/directwrite --test mixed runner::seeded_launch -- --ignored
cargo test -p exact-windows-form --features apps,markdown,exact-windows/directwrite --test mixed runner::seeded_a_refused_launch -- --ignored
```

## Run the tally

From the repository root on Windows with the pinned Rust toolchain and MSVC,
run these commands in PowerShell.

```powershell
cargo run -p contract --bin contract -- build host/windows/tests/tally.contract --target windows -o target/tally.plan
cargo run -p exact-windows -- target/tally.plan
```

Click **Admit** once. The total should change to 1. Press **Tab** and **Enter**
to reset it. Resize the window or move it between displays. The controls should
still respond where they appear. To run Hello, replace the source path with
`apps/hello/app.contract` and use `target/hello.plan` in both commands.

## Format read-only Markdown

Use a single Contract label so fences and lists span the whole note.

```contract
text current.body markup="markdown" white-space="pre-wrap" width="100%" font-size=17
```

Select the Markdown runs for the Windows display. In a fresh
PowerShell session at the repository root, build and check Notes.

```powershell
$env:RUSTFLAGS = "--cfg exact_markdown_labels"
cargo build -p exact-windows-form --features note-search,format-bar --bin exact-windows-form
cargo test -p exact-windows --features directwrite --test labels
Remove-Item Env:RUSTFLAGS
```

Headings use their own size. Bold, italic, code and strikethrough
follow the displayed text, including after emoji. Code uses Consolas.
The label uses one ink color. Normal white space becomes pre-wrap.
Use pre-wrap or pre to keep styles. Modes that collapse spaces and
builds without the reader use the paragraph font. The editor still
shows the Markdown source.

## Try native labels and button titles

Painted buttons center their labels by default. For a clickable
row, put `text-align="start"` on the button so the name and
excerpt share a reading edge. See [Notes search](../../apps/notes/document/search.contract).
A child can still set its own alignment, as the row numbers do
in [Files](../../apps/files/app.contract).

Build the multilingual sample on Windows. The `directwrite` feature selects
the reference renderer for the command-line runner.

```powershell
cargo run -p contract --bin contract -- build host/windows/tests/labels.contract --target windows -o target/labels.plan
cargo run -p exact-windows --features directwrite -- target/labels.plan
cargo test -p exact-windows --features directwrite --test labels
```

Look for a color globe and a heading in French, Greek and Hebrew. Narrow the
window until the heading wraps. Click the Arabic button below the paragraph.
Its title should change to **Bonjour** and the greeting below it to Arabic.

This preview uses Segoe UI and Windows font fallback for plain paragraphs
and single-line button titles. To draw them on a D3D11 adapter, run

```powershell
cargo run -p exact-windows --features directwrite,quads -- target/labels.plan
cargo test -p exact-windows --features directwrite,quads --test shaders -- --include-ignored
```

The second command needs a signed-in desktop. It reads the result on both
hardware and WARP and resizes an offscreen composition buffer. The app
uses the same layout in both paths. Press Tab to move focus to the button.
The focus outline switches the frame to the software painter.

Move the window to a display with a different scale.
Text and buttons should redraw at the new resolution. A change of scale
alone should preserve the line breaks at the same logical window size.
The display-only build defaults to the bitmap font. To use
`overflow-wrap="break-word"` or `overflow-wrap="anywhere"` with that font,
build `exact-windows` with `--features bitmap-wrap`. The DirectWrite preview
supports both values with `--features directwrite` alone. Use the
[combined preview](#open-a-form-and-a-routed-app-with-one-executable) to edit text.

## Compare Windows presentation on the tally

Build `target/tally.plan` as above. Run each command on the same Windows
desktop, closing the previous window first.

```powershell
cargo run --release -p exact-windows -- target/tally.plan
cargo run --release -p exact-windows --features warp -- target/tally.plan
cargo run --release -p exact-windows --features quads -- target/tally.plan
```

The first run uses GDI. The second sends the same pixels to DirectComposition
on the WARP software adapter. The third requests hardware D3D11. It draws the
tally’s opaque backgrounds, button faces and bitmap labels in one draw.
Press **Tab** to show keyboard focus. The inverted control needs a CPU
frame. Click **Admit** to return to hardware drawing. Translucent text
and text under a rounded clip also use a CPU frame.

Check the commands and compare the shader output with the CPU image.
The last command needs a hardware D3D11 adapter. The readback checks
use offscreen textures and leave the desktop alone.

```powershell
cargo test -p exact-windows --test quads
cargo test -p exact-windows --features quads --test shaders
cargo test -p exact-windows --features quads --test shaders -- --ignored --exact seeded_labels_match_hardware_readback --nocapture
```

Repeat the pointer and keyboard steps at each scale. Resize, minimize
and restore the window. Watch for uncovered edges, stale frames or shifted
controls. These options apply to the general runner. The Profile form keeps
its native child windows and its own drawing path.

## Try the reading list

```powershell
cargo run -p contract --bin contract -- build host/windows/tests/reading-list.contract --target windows -o target/reading-list.plan
cargo run -p exact-windows -- target/reading-list.plan /read/navigation
```

Select **Bookmark**, then **Back to reading list**. The saved article is
marked in the list. You can save one article at a time. Closing the window
clears the bookmark. The articles are compiled into the plan.

## Try the Profile form

Run the [Profile preview](form/app.contract) on Windows with MSVC.

```powershell
cargo run --release -p exact-windows-form
```

Use synthetic data. Enter a display name and press **Tab**. Type a made-up
code and press **Tab** again to write a note. The code field draws one
bullet per grapheme. The panel below shows your name and whether the code
and note have content. Closing the window discards all three values.

The name allows 48 UTF-16 units and the code allows 64. For example, 🦊
uses two units and draws one bullet in the code field. If a paste would
exceed the limit, the entire selection stays intact. Notes has no authored
length limit.

If an edit joins two emoji into one character, the caret follows the
joined character. **Backspace** removes it in one step. In the code
field the joined character occupies one bullet.

The fields accept [whole Unicode characters](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-unichar)
from Windows input tools. Hold a key near the length limit. If Windows
sends several repeats in one message, the field inserts as many complete
characters as fit in a single edit. An emoji that needs two UTF-16 units
leaves a one-unit selection intact when the field is full.

In an ordinary field, queued characters can share a redraw, including
repeats from a held key. The window sends each edit separately and
checks for a ready frame after each message. It collects up to 32 UTF-16
units or 4 ms of input for the same field. A repeat that would cross
the limit starts the next redraw. A larger repeat gets a redraw of its
own. The window never waits for more typing. Private input stays separate.

When you type at the end of Notes, Windows text services can receive
one change for the characters in that redraw. Each character message
still reaches the app separately. Replacing a selection, typing in the
middle of a note and composing with an IME keep individual notifications.

In Notes, press **Enter** to start a paragraph. The text wraps as you
resize the window. Use **Home** and **End** to move within a visual line.
Hold **Ctrl** to reach the start or end of the note. Use **Ctrl+Up** and
**Ctrl+Down** to move between paragraph starts. **Page Up** and **Page
Down** move by a screen with one row of overlap. Hold **Shift** with
any movement key to select. The mouse wheel scrolls without moving the
caret. To select more than a screen of text, drag above or below Notes
and hold the mouse button. Bring the pointer back into the field to stop
scrolling, or release to finish the selection. **Shift+Tab** returns to
the code.

Single-line inputs scroll horizontally when the caret reaches the edge.
Moving the caret within the visible text keeps that text in place.
Resize the window while editing a long line. The field keeps the text
in place until it needs to reveal the caret or fill a gap on the right.
To extend a selection, hold the mouse button and drag past the left
or right edge. Move back inside or release the button to stop scrolling.

Try a long paragraph of color emoji in Notes. Scroll, select across
a wrap and type at the end. Windows still lays out the entire paragraph.
The editor can skip [drawing offscreen runs](editor/src/tsf/line/visible.rs)
in a paragraph taller than the field or a single line scrolled
by more than the field width. Try alternating letters and emoji in
Note, then select back across the left edge. Marks that reach the
field should stay visible.

In a wrapped paragraph with color emoji, the editor can keep pixels
above and beside an edit. Type after Hebrew and English text on the
same line until the text wraps and the field scrolls up. The editor
can move unchanged rows in either direction. Delete the last word.
Scroll up two rows and back down. Check the top and bottom edges for
missing or duplicated text, especially the skin tones of emoji.
Make the field tall enough for ten rows. When a deletion brings
back a row at the top, the editor can keep the rows between that
edge and the last word. Try resizing and changing scale. On Windows
builds without the color drawing API, the editor uses the full layout.

In Notes, repeat `👍👍🏾👍🏻❤️🎶🤝` until the text wraps. Place the caret after
the first thumb, type Z and resize the field. Check that the other
thumbs keep their skin tones and the heart stays beside the musical
notes. The [redraw tests](form/tests/desktop/device.rs) compare the
caret, selection bounds and every pixel at four scales.

In Notes, try a long Japanese or Khmer paragraph. Type in the
middle, resize the window and undo. Check that the original characters
and caret return. While measuring a paragraph, the editor can
[reuse a font choice](editor/src/tsf/fallback.rs) when Windows asks
the same question again. It drops the answers after measurement.

Paste a list of stations with zero-width spaces between numbers and
names. Type in the middle of a name, select across a line break and
undo. Repeat with halfwidth katakana, or with a mix of English and
Ethiopic labels. A zero-width space can affect wrapping. Check that
the caret stays beside the letters you enter.

Try 55 copies of `불🔥떡🍡호랑이🐯콩🌱` in Notes. Press **Ctrl+End** and
type W, then X. Check that both letters appear after the last sprout.
From 512 UTF-16 units, the editor can shorten [font searches](editor/src/tsf/fallback.rs)
in paragraphs with many emoji while keeping layout on the window thread.

Ordinary fields lay out a paragraph in the background from 4,096
UTF-16 units. This can start at 1,024 units when Han characters
or emoji fill most of the paragraph or ASCII letters or digits often
alternate with Han or Hangul. Even shorter paragraphs use the worker
when 256 UTF-16 units come from [scripts that can take longer to
measure](editor/src/tsf/fallback.rs), including Sinhala, Tibetan,
Mongolian, Nko, Mandaic, Adlam, Gurung Khema and Miao. One Adlam
letter counts for two units. Try 128 copies of `ߞߊ߲ `, 80 copies of
`བོད་ཡིག་ ` or a few hundred copies of `City ࡌࡀࡍࡃࡀ `,
`A 東京駅 B 新宿駅 C 品川駅 `, `第1区 第2区 第3区 第4区 ` or
`1호선 2호선 3호선 4호선 `. Type two letters at the end, select
across languages and check the selection after delete and undo.
When you type again, the editor can drop the earlier draft as it
prepares the text for Windows. For paragraphs that reuse font choices
or shorten searches, it can also stop at the next font lookup.
It measures the entire updated paragraph before showing it.

Paste a few hundred copies of
👍👍🏾👍🏻❤️🎶🤝 into Notes and immediately type two letters.
Check that both letters appear in order and the skin tones stay intact.
Repeat with 🇺🇦❤️🇬🇧❤️ and ✈️❤️☝🏻☘️. Check flags and colors after undo and redo.
The previous text stays on screen and the caret hides until layout is ready.
A long paragraph just outside Notes can wait. Typing in the short
lines beside it keeps the caret visible. Try a long paragraph ending
in W followed by enough short lines to fill Notes. At the start of
the first short line, press Left and immediately type X. The field
can insert X after W before Windows measures the long paragraph.
Press Ctrl+Z to remove X.

Try two long paragraphs in Notes. Type at the start of the second
while the first is still wrapping. The editor can [reuse the first
layout](editor/src/tsf/prepare.rs) across several keystrokes. Narrow
the window and check that both paragraphs wrap to the new width.

Paste several paragraphs into Notes. End the last one with a long
run of English and Hebrew words ending in `parcel`. While the text
wraps, press Ctrl+Left and Enter. The last word should start a new
paragraph. Press Ctrl+Z to rejoin it. Check the earlier paragraphs
for changes.

When a key needs the positions of wrapped lines, the field queues
the key and following text while Windows measures the paragraph.
The caret hides until the field paints. A drag can pause for layout.

Paste a long paragraph of English words into Notes. Immediately
press Home, then Ctrl+Shift+Left, and type X. Home goes to the start
of the last wrapped line. The shortcut selects the preceding word.
If the keys arrive while the paragraph is wrapping, the field should
show the replacement without flashing the selection first. Press
Ctrl+Z to restore the word and its selection.

In a single-line input an arrow can move between simple letters in
the same direction while layout runs. It can also cross numbers,
spaces and punctuation within left-to-right text. Try pasting a long
line ending in “Hello!”, then press Left and type immediately. The new
text goes before the exclamation point.

In Notes, paste a long paragraph ending in “draft”. Press Ctrl+Left
and then Right. Hold Shift and press Left to select the d. Type X and
check for “Xraft”. With “שלום” at the end, use Ctrl+Left,
Left and Shift+Right to select the first letter. Undo after typing
should restore the word in either case.

Try the same steps with “école”. Here the e and its accent are
separate characters. Right moves over both. Shift+Left selects both.
Typing X should give “Xcole”. Undo should restore the letter with
its accent. Try the first letter of “סֵפֶר” or “كُتب” with Left
and Shift+Right. Check that replacing or restoring the letter also
replaces or restores its vowel mark.

Paste a paragraph ending in “किताब” or “বিকেল”. Press Ctrl+Left,
then Right. The vowel sign appears to the left of the consonant.
Right moves over both. Press Shift+Left, type X and check for
“Xताब” or “Xকেল”. Ctrl+Z should restore the word with “कि” or
“বি” selected. With “বাংলা” at the end, press Shift+Left alone
to select “লা”. Type X to get “বাংX”.

Try a paragraph ending in “2048”. Press Ctrl+Left, Right and
Shift+Left, then type X. Check for “X048”. Undo should restore
“2048” with the 2 selected. Repeat with “٢٠٤٨” using the same
arrows, even after Arabic text.

Repeat with a separate first paragraph containing a direction
override. The edit can still go through while the word wraps.
If the override is in the same paragraph as the word, the arrows
wait for Windows to place the letters.

An isolate keeps a passage from changing the direction of the text
around it. For example, a pasted price can carry an isolate in a
paragraph that mixes Hebrew and English. You can still step into
the first letter of a word and select it as above while Windows
wraps the paragraph. Moving past punctuation or collapsing a
selection can require the new layout.

In Notes, paste a long paragraph starting with a word in English.
Press Ctrl+A, then Right and type X. The field can append X while
the paragraph is still wrapping. Undo and try Left instead. X should
appear at the start. If both ends read right to left, the arrow
waits for Windows to order the selection on screen.

In Notes, paste a long paragraph ending in `Done.`, press Left and
immediately type X. The note should end in `DoneX.`. Press Ctrl+Z to
restore the sentence. Repeat with `v2.0`, `(end)` and `東京。`. Look for
`v2.X0`, `(endX)` and `東京X。`.

Try the same edit after a long paste ending in `Hello 🦊`, `Call 👩‍🚒`
or `Flag 🇬🇧`. Left steps over the whole emoji. Typing X should give
`Hello X🦊`, `Call X👩‍🚒` or `Flag X🇬🇧`. Shift+Left selects the whole
emoji for replacement, even if it spans two visual rows.

At a paragraph boundary, Left from the end or Right from the start
can move one character into left-to-right text while the lines wrap.
This includes simple Latin, Greek, Cyrillic, Han and kana letters,
nonspacing accents on those letters, spaces, common emoji, digits
and punctuation. A bracket beside right-to-left text or a possible
soft wrap can make the next character wait for the new position.
A click, shortcut or focus change can pause briefly to finish that
input. If a text service moves the selection first, the field beeps
and cancels the waiting keys.

In Notes, paste a long English paragraph. Immediately press Up, Home
and Delete. The first character on the previous visual line disappears.
Try Backspace, Ctrl+Delete, Ctrl+Backspace or Enter in place of Delete.
These keys keep their order while Windows wraps the paragraph. Tab
finishes the edits before moving focus.

In a note with several screens of emoji, press **Ctrl+End**. Type W,
press Backspace and repeat with X. Both times the last line and caret
should return to their original positions. The editor can restore a
saved drawing of the paragraph when the text matches.

Place the caret at the end of a long note. Make the window taller,
type until a word wraps and press Backspace to remove what you typed.
Shorten the window again. The caret and the last word should stay
visible. Scroll up until the caret leaves the field, then shorten the
window again. The top line should stay in place even if part of it
is out of view.

Moving the window keeps a scrolled note in place. Try scrolling far
enough to hide the caret, then resize the window or change the text
size in Windows. The passage at the top should stay in view. Type a
letter to return to the insertion point. Press **Ctrl+Z** to undo.

Scroll quickly while resizing a long note. Try a long run in one
direction, then several quick reversals. The window should respond
while the text wraps. Each turn counts, even across several screens.
At the top, scroll up and then down. The first downward turn should
move the text. Click a word while the text wraps, type a letter and
undo. Check that the caret returns to the word you clicked.

In Notes, separate two long paragraphs by several screens of short
lines. Jump between them with **Ctrl+Home** and **Ctrl+End**. Try
this with two copies of the same paragraph. The editor can reuse
the layout and place the caret in the right copy. Type a letter at
the end, jump to the start and undo. The caret should return to the end.

Each ordinary field can keep two extra views within a shared limit
of 64 paragraphs and 131,072 UTF-16 units. Undo and redo take priority,
followed by restoring the window size. A new width, scale or font
can require a new layout.

All three fields use the system caret width and blink settings.
The field draws the new text before moving the system caret. If the
copy fails, the field clears the caret. Try typing while switching focus
or resizing the window. Check that the caret stays with the focused text.

Click to place the caret. Hold **Shift** and click elsewhere to select
from that point. Shift-click on the other side of the starting point
to reverse the selection. You can also select with **Shift** and the
arrow keys or select everything with **Ctrl+A**.
**Left** and **Right** follow the visible text through Hebrew and Arabic
runs. Use **Ctrl+Left** or **Ctrl+Right** to move by word.
Hold **Shift** as well to select. Double-click a word and keep the second
click held to drag by whole words. Drag back across the starting word to
select in the other direction. **Ctrl+Backspace** and **Ctrl+Delete** remove
text up to the previous or next word boundary. These commands treat the
code as a single unit.

In Notes, type `red green blue`. Click between the **r** and the first
**e** in **green**. Hold **Shift** and double-click **blue**. You should
see `een blue` selected. Try again and hold the second click as you drag
back to **red**. The selection should include **red**, **green** and the
space after **green**.

In Notes, type enough words to wrap onto a second line. Double-click
the empty space after the first line. The last word on that line
should be selected. Drag down to include the next word, then back
to the empty space. Type X and undo. Press **Home** to return to
the start of the first line.

In Notes, paste two words separated by a tab. Put the caret just after
the tab and press **Ctrl+Backspace**. Both words should remain. Undo,
then press **Ctrl+Shift+Left** to select just the tab. Try two tabs in
a row. Each takes one step. A run of thin spaces takes a single step.

Hold **Backspace** or **Delete** across a line break or a sequence
of joined emoji. When Windows sends several presses at once, the
first removes any selection. The rest remove whole characters, or
words with **Ctrl**. In Notes, undo once to restore the deleted text.

Selected text uses the Windows highlight colors. Color emoji keep their
original colors inside the selection.

To try larger text, select a few words in **Notes** and change **Text
size** in Windows accessibility settings. Check that the lines wrap
earlier and the same words stay selected. Return to the original size
and undo your edit. The preview scales field text, hints and password
bullets. Give a single-line field a minimum height in `rem` so it can
grow with the text. A fixed box limits growth to keep one line visible.

All six form examples enlarge their labels with the editors. In
**Profile**, **Private demo code** moves below **Display name** when
the fields no longer fit side by side. Tab into the code field to
bring it into view. In **Letter**, a long subject stays on one line
in the preview. The editor keeps the full draft.

Use `white-space="pre-wrap"` with `flex-shrink=0` and a minimum
height for paragraphs that need more lines. Use `rem` for the font
size and allow the page to scroll. Labels with a fixed font size
keep their original size. Native buttons use the system font and
limit enlargement to the available space.

The form preview follows [Windows contrast themes](https://learn.microsoft.com/en-us/windows/apps/design/accessibility/high-contrast-themes).
The page, field backgrounds, text, hints and borders use the window
and window text colors. A double border identifies the focused field.
To check a live switch, select part of a note, change contrast themes
and return to the field. Check that the draft and selection survive.
This support covers forms. The general display still needs separate
contrast work.

In the name and notes fields, use **Ctrl+Z** to undo and **Ctrl+Y** or
**Ctrl+Shift+Z** to redo. Consecutive typing and repeated deletions in one
direction form groups. A committed IME conversion is one change.

Right-click in a field or press **Shift+F10** or the **Menu** key. A
right-click on selected text keeps the selection. A click elsewhere
places the caret there. Select **Delete** to remove the selection.
The private code menu offers only Paste, Delete and Select All. Changing
focus or the selection while the menu is open cancels the command.

In **Letter**, type `speling` in **Message** with a US English keyboard
and dictionary. Select the word, press **Shift+F10** and choose
**spelling**. **Ctrl+Z** restores the original word. The preview asks
Windows for suggestions when you open the menu on one selected word.
Set `spellcheck=true` to enable this in an editable text field.
Read-only fields and passwords always skip the lookup.

If the active input method supports reconversion of the exact
selection, the menu also offers **Reconvert**. To try it with the
Microsoft Japanese IME in hiragana mode, select just `カ` in `Z🦊カ🦉`.
Press **Shift+F10**, choose **Reconvert**, press **F6** and then
**Enter**. Look for `Z🦊か🦉`. **Ctrl+Z** restores the selected `カ`.

Use **Ctrl+C**, **Ctrl+X** and **Ctrl+V** for plain text. Windows line
endings become line breaks in Notes. The other fields strip line breaks
on paste. The private code allows paste and suppresses copy, cut and
history. Text you copy from the ordinary fields goes to the system
clipboard and can outlive the app. Copy and Cut allow up to 16 MiB
of Windows text, including both units of each line break and the final
zero. If the selection is too large, Cut leaves the draft and previous
clipboard contents intact.

The private trial uses Windows text services for the name and notes and
DirectWrite for all three fields and the form labels. Enter an emoji
in Display name and compare it with the summary. The summary stays
on one line and shows an ellipsis when the name is too long.

Through UI Automation, a client can
read or replace Display name and the draft's Subject, then follow changes
through the Value property. A read preserves focus. Replacing text moves
focus to that field. The private code denies both operations.

In any ordinary field, a client can read text, find a phrase, select it
and track the selection through edits and Undo. Ask for the visible
text or scroll a range into view without moving the caret. In the
reservation at 225% text size, focus **Review** and ask UI Automation
to show the email range. The page should reveal the email field
while focus stays on **Review**. Check that `IsOffscreen` changes
to false when the field appears. It should stay false while any part
of the field is visible, including just the border.

Replace **Message** with `A🚆 Platform_24 19.45`. On the document range,
`GetText(2)` should return `A` because the train needs two UTF-16 units.
`GetText(3)` should include the train. Check that `GetText(-1)` keeps
the underscore and the decimal point.

In a long draft, put **🦊Oak** near the start and **🦊OAK** near the
end. Ask UI Automation for **🦊oak** with case ignored. Check that
forward search returns the first spelling and backward search returns
the second. Replace the first match and search again. Both directions
should now find the second match. Undo should restore both spellings.

In a Markdown draft, type `*Sunday* at ~~noon~~ **three**`. Ask UI
Automation for italic text, single strikethrough and font weight 700
in Message. The matches should be “Sunday”, “noon” and “three” without
the punctuation. The whole line should report a mixed value for each
attribute. Remove the star after “Sunday”. The same word should now
report upright text. Undo to restore italics.

On a wrapped line, compare the text from the caret to the start of the line with
the selection after **Shift+Home**. Outside the paragraphs DirectWrite
has laid out, line navigation follows paragraph breaks. The private
code offers no text ranges. Narrator qualification remains open.

## Open a compiled form

Build the [draft](form/letter.contract) and open the plan with the same
executable. Use plans you build from this revision.

```powershell
cargo run -p contract --bin contract -- build host/windows/form/letter.contract --target windows -o target/Letter.plan
cargo run --release -p exact-windows-form -- target/Letter.plan
```

Clear **Subject** to see “Add a subject” in the field. The heading
stays empty until you type. Press **Tab** and clear **Message**.
The field shows “Write a message” and the status reads “Empty message”.
**Ctrl+Z** restores the draft. Closing the window discards the edits.
Launching without an argument opens Profile.

Give an input or textarea a constant `placeholder` and a separate
`aria-label`. The [draft](form/letter.contract) uses `::placeholder`
to set the color of the subject hint. UI Automation exposes the hint
as `HelpText`. A cleared field still has an empty document.

Build [Pickup](form/pickup.contract) the same way. Tab to **Pickup code**,
press **Ctrl+A** and **Ctrl+C**, then tab through **Directions** to
**Your note** and press **Ctrl+V**. The note should read `FERN-204`.
You can select and copy the code and directions. Typing, cutting
and pasting leave both fields unchanged.

To try the [reservation](form/contact.contract), build it with the
same command using `host/windows/form/contact.contract` as the source
and `target/Contact.plan` as the output. Open the plan and tab through
the four fields. On a touch device, compare the keyboards Windows
offers for an email address, phone number, guest count and budget.
Type **4** into **Guests** and press **Enter**. The heading changes to
“Reviewing party of 4”. Type **5** without submitting. The live party
size below now reads 45 and the heading still shows 4. Press **Ctrl+Z**
to return to 4. Type **2** and click **Review**. The heading now shows
42. To review from the keyboard, tab from **Guests** through **Budget
per guest** to **Review** and press **Space** or **Enter**.

Try the smallest window with **Text size** at 225%. **Guests** and
**Budget per guest** stack. Tab through **Review** and back with
**Shift+Tab**. The page scrolls to keep the focused control in view.
Use the wheel, the vertical scrollbar or **Page Up** and **Page Down**
to move the page without moving focus. Scroll **Email address** out
of sight while it has focus. Type a letter to bring it back. Repeat
with **Left Arrow** and **Ctrl+Z**. A multiline field handles its own
scrolling. Restore your original text size when done.

The `submit` handler on a single-line input and the `press` handler
on a button can use the same action. Give the button a short,
constant caption and room for the system font. Windows draws it
and uses the caption as its accessible name.

```contract
button "Review" press=review width="6rem" height="1.875rem"
```

Use actions without arguments. They can read all the fields and
update other local state. Only a field’s own `input` action can write
its value. Enter during composition belongs to the input method. Enter
in a textarea starts a new line.

Set a constant `inputmode` on a plain input or textarea to suggest a
keyboard. Use `text`, `numeric`, `decimal`, `email`, `tel`, `url` or `search`.
The hint leaves typing and paste unrestricted. The preview rejects
`none` because it cannot suppress the touch keyboard.

For your own form, use views, text labels, plain
text fields and buttons. Give each editable input or textarea its own
string state and one input action that assigns the incoming value to
that state. For a read-only field, give `value` a string literal or its
own string state, set `readonly=true` and omit the input and submit
actions. Use a textarea for a value with line breaks. The host checks
initial values even in hidden branches. Labels can show expressions.
Keep styles and field settings constant. Leave
room for every control at the smallest window size, 420 × 446 logical
pixels. A layout that clips or overlaps controls will close with an error.
With `apps`, a submit or press action can navigate. Use `if` and `else`
to show fields and buttons as the route or a draft changes. Use a
distinct string state for each field, even in mutually exclusive branches.
The form preview rejects repeated rows, styled or disabled buttons,
other controls, services and password fields in supplied plans.

## Edit Markdown source

In a copy of [Letter](form/letter.contract), add `markup="markdown"` to
the editable `textarea`. Leave the value and input action in place.
Save the copy as `target/Markdown.contract`.

```powershell
cargo run -p contract --bin contract -- build target/Markdown.contract --target windows -o target/Markdown.plan
cargo run -p exact-windows-form --features apps,markdown,exact-windows/directwrite -- target/Markdown.plan
```

In **Message**, type `*future*` on the third line. Enter three backticks
on the first line. The word changes from italics to code. Press Ctrl+Z
to restore italics. All the punctuation stays visible and editable.
Links are text and never open a browser. To try hardware drawing, add
`gpu-fields` to the feature list in the second command. Strike out a word
by typing `~~old~~`. Select the word and switch on a Windows contrast
theme. The line through the word should match the text before and
after you clear the selection.

Paste a long paragraph ending in `**Monday**`. Type two letters
immediately. Windows can accept the letters while DirectWrite wraps
the paragraph. The caret returns when the new rows are ready. Undo
removes the letters together. In a very long paragraph with mixed
writing directions, expect a visible delay.

Inside a code block, edit a word or split a line. Only the changed
lines need a style check. Three consecutive backticks or tildes can
close the block and change the meaning of everything below it. In
ordinary text, keep blank lines between paragraphs to limit how far
the editor looks for a missing link bracket or emphasis marker.

Try `*Report* for order_id: count * price ~20` on many consecutive
lines. Only “Report” should be italic. Change `order_id` to `_id` on
one line and to `order_` several lines below. The words between the
underscores become italic. Undo the second edit to remove that span.

Try `*Report* at C:\reports\order_id if 0 < count && price > 2`.
The path and comparisons should stay plain as you edit them. Change
`Report` to `Update` and undo. Both words should appear in italics.
A `>` at the start of a line can still introduce a quote.

In a long checklist, try two consecutive tasks. Type `- [ ] *Visit`
on one line and `the museum*` on the next. The words on both lines
are italic. Start the second line with `- [ ] ` to make a separate
task. The stars no longer pair. Undo to restore the continuation.

Try a table between two long sections. Paste these lines together
without a blank line. Delete the middle line and its line break.
The tildes now open a code block and the heading loses its bold
weight. Undo to restore the table and heading.

```text
City | Visits
--- | ---
~~~ | *two*
## Next stop
```

## Compare hardware and software field painting

To try hardware Direct2D for ordinary editable fields, run
`cargo run -p exact-windows-form --features gpu-fields` on Windows.
The form still copies the pixels to each child window through GDI.
For a focused plain field, both painters can save up to 1 MiB each
of ordinary and highlighted pixels. Moving a selection within the
painted area only copies pixels. Password fields use software.
If a draw fails, the field repaints in software. A previously working
target gets one retry on the next paint. Display changes and session
reconnects let the form try hardware again. Omit the feature for the
default software build.

Run each comparison alone in a signed-in session. Each uses a separate
desktop. The first two compare each edit with a fresh paint on the
same renderer. The tests edit beside emoji in a single line and a short
paragraph, at the end of a note and above a line that crosses the
edited columns. The tests also check each row of the highlight as
the selection grows over color emoji and right-to-left text, shrinks,
crosses the anchor and switches ends of the paragraph.

To check a replacement, select the digit in `Plan 0` above several
lines of emoji. Type `1`. The digit should change without leaving a
highlight on the text below. Press Ctrl+Z to restore the digit and
its selection. The repaint tests also change the selection just
before typing, while the old highlight is still on screen.

Compare software and hardware pixels, selection and accessibility
geometry in plain and Markdown fields. Time local editing through the
window copy in a single line, a five-line note and an italic phrase.
The last two tests send display and session messages to the form and
check that selection and Undo survive a switch to software and back.
All except the first require hardware rendering.

```powershell
cargo test --profile host-dev -p exact-windows-form --test mixed device::seeded_tail_repaint_matches_a_fresh_field -- --ignored --nocapture
cargo test --profile host-dev -p exact-windows-form --features gpu-fields --test mixed device::seeded_hardware_repaint_matches_a_fresh_field -- --ignored --nocapture
cargo test -p exact-windows-form --features gpu-fields --test mixed device::seeded_device_field -- --ignored --nocapture
cargo test --profile host-dev -p exact-windows-form --features markdown,gpu-fields --test mixed device::seeded_markdown_field_keeps_ink_on_the_device -- --ignored --nocapture
cargo test --profile host-dev -p exact-windows-form --features markdown,gpu-fields --test mixed device::paired_field_copy_cost -- --ignored --nocapture
cargo test --profile host-dev -p exact-windows-form --features gpu-fields --bin exact-windows-form seeded_display_change_recovers -- --ignored
cargo test --profile host-dev -p exact-windows-form --features markdown,gpu-fields --bin exact-windows-form seeded_markdown_restores_the_field_device -- --ignored
```

For [wrapped color text](form/tests/desktop/device.rs), scroll down two
rows and back. Repeat after one edit, then two. Undo should recover
the earlier text, caret, visible ranges and pixels. The software test
below and the hardware repaint test above check both a Korean paragraph
with emoji and a longer one with Latin, Hebrew and Arabic. Both fresh
paint tests also extend a selection from one emoji into a long line of
mixed text at 100%, 125%, 150% and 200% scale.

```powershell
cargo test --profile host-dev -p exact-windows-form --test mixed device::seeded_reverse_scroll_reuses_wrapped_color_text -- --ignored
```

## Check the editor

In Letter, type W after “Week” in the subject. Have a UI Automation
client call `SetValue` with the current text. Type X at the new caret.
Undo should remove X, then W. A text range over “plan” should still
read “plan” after each step. Check [Undo and Redo](editor/tests/tsf.rs)
and [vertical movement](tests/multiline/reflow/composition.rs)
in a signed-in Windows session.

```powershell
cargo test -p exact-windows-editor --test tsf seeded_same_value_separates_backspaces
cargo test -p exact-windows --test multiline seeded_unchanged_service_text_moves_the_caret -- --ignored
```

Run the [submission test](form/tests/desktop/actions.rs) alone in a
signed-in Windows session. It checks the submitted value, Undo, tab
order and button activation. A second process checks the button’s
UI Automation name and Invoke pattern. The hidden window needs
Windows text services even though the test sends no system input. For a [remote run](../../llp/1197.001-reusing-ssh-for-windows-tests.research.md),
launch the test in the interactive session.

```powershell
cargo test -p exact-windows-form --bin exact-windows-form seeded_hidden_submit -- --ignored
```

Run the [editing key test](form/tests/desktop/reflow.rs) alone in the
same signed-in session. It creates its own desktop, sets modifiers on
the [test thread](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setkeyboardstate)
and sends messages to the draft. It compares edits during wrapping with
the same edits on painted lines, then checks Undo, Tab and a length limit.

```powershell
cargo test -p exact-windows-form --bin exact-windows-form seeded_edit_keys_wait -- --ignored --nocapture
```

The contrast test runs on the same kind of isolated desktop. It uses
two test palettes and restores the live palette through a system color
notification. It leaves the Windows settings alone.

```powershell
cargo test -p exact-windows-form --bin exact-windows-form seeded_contrast_change -- --ignored
```

Run the following test alone in a signed-in Windows session. It starts itself
again as a process on a private desktop, and the forms that it opens stay
there. It posts keys and pointer messages to them. For a chord such as Ctrl+Z
it shares its input state with the form until the form has taken the key.

A separate process opens the draft from a Unicode path, edits both
fields and checks undo. It tracks text and selection events, compares
the visible lines with the field bounds and checks a held text range
after the window closes. In a second draft,
it jumps to the end of a long paragraph, types a letter and undoes the
edit. At each selection event it checks the system caret before reading
the visible text. It then opens Profile and replaces
Display name through UI Automation. It checks the result, the 48-unit limit,
change notifications and keyboard undo. It tries to change the private
code and read it during and after editing. During two window resizes it
checks that Notes follows the window while the code keeps focus.

The second test opens the shortcut menu of a field in the loop that Windows
runs for it. It chooses Select All, Delete, Undo and Redo by key and closes the
window while the menu is open. The window of this test says that there is no
text to paste. It does not ask the clipboard, which belongs to the person who
is signed in.

```powershell
cargo test -p exact-windows-form --test mixed seeded_ordinary -- --ignored
cargo test -p exact-windows-form --bin exact-windows-form seeded_the_menu_of_a_field -- --ignored
```

UI Automation reports keyboard focus and an active caret only for the
foreground window, which no test opens. After a change to them, look at
Letter with an inspection tool while you press Tab.

Run the next test alone in a signed-in Windows session. It posts characters
to Profile and reads them back while the background presenter holds a frame.
It checks that the presenter skips a frame when the window size or scale has
changed before the copy. The scale change is simulated.

The test also writes 東京 directly through Windows text services. It checks
the pixels and the Contract response, then verifies that a selection
change redraws the field without sending another edit. It also supplies
synthetic clipboard text to the form. A late paste must be discarded
after a selection or focus change. Replacing one selected code grapheme
with another must leave the mask unchanged. The same test holds a frame
while typing and switching fields. It checks that 512 resize messages
leave room for the edits and that the final window size takes effect.
With the engine paused, the test also types 384 characters, changes
focus and resizes the window. It checks every UTF-16 edit and verifies
that two close requests deliver one close after the final edit.
The preview can hold 16,383 more events behind a full channel. It
exits with an error if that backlog fills or its strings would exceed
16 MiB.
It also drags in both directions in single-line and multiline fields,
changes focus and transfers mouse capture. A delayed timer message must
leave a later selection intact.

```powershell
cargo test --release -p exact-windows-form --bin exact-windows-form seeded_service -- --ignored --nocapture
```

The clipboard test needs a runner that can create a new noninteractive
[window station](https://learn.microsoft.com/en-us/windows/win32/winstation/window-stations).
It fails before touching a clipboard if it cannot isolate the test.
Run it separately from the interactive checks. It covers the 16 MiB
limit, padded allocations, invalid UTF-16 and the memory used to
convert a selection. The history tests need only the native Windows build.

```powershell
cargo test -p exact-windows-form --test clipboard -- --ignored --test-threads=1
cargo test -p exact-windows-editor --test history
```

## Open an app route

An optional URL selects the initial route. It defaults to `/`.

```powershell
cargo run -p contract --bin contract -- build apps/web-fixture/routes/links/app.contract --target windows -o target/links.plan
cargo run -p exact-windows -- target/links.plan /items/a
```

The heading should read **Item**. Click **About**, then press **Alt+Left**
to return to **Item**. The engine handles the app path and navigation history.
The preview does not launch an external browser or open additional windows.

## Verify the host

`cargo test -p exact-windows` exercises the display on any build host.
On Windows it also opens a hidden window to check that the same class
name works after a failed creation and after a message pump error.
In a signed-in Windows session, also run the following check.

```powershell
cargo test -p exact-windows --test window desktop::presented::presented_hello_and_tally -- --ignored --exact
```

The check compares the pixels of Hello, the tally, a solid button and a
routed app with the CPU reference. It posts messages to the windows, cancels
a simulated shutdown and verifies that each process closes cleanly. The
windows open on a private desktop, and the check reads their own surface, so
it takes nothing from the screen and needs no pointer or keyboard. The `warp`
and `quads` builds draw with DirectComposition, which leaves no surface to
read, so they do not have this check.

A person may be using the computer that runs these tests. A test may read the
surface of a window that it opened itself on a private desktop that it made
itself. It never reads the screen's DC, nor the DC or surface of a window on
the signed-in desktop, and it sends no real pointer or key input. It asks
nothing about the clipboard of that person, not even whether it holds text.

## Check the native editor

The [note field](tests/edit.contract) is the first Windows editing trial.
It uses the editor as a test dependency. The application runner keeps its
existing admission checks.

Run the document tests on any build host. On Windows this command also
checks TSF read locks, deferred write locks and callback order.

```powershell
cargo test -p exact-windows-editor
```

The editor library accepts disjoint `Decoration` runs with the `decorations`
feature. Give `Store::decorate` the string the offsets refer to. For example,
the comment in `"let x = 1;\n// note"` occupies UTF-16 units `11..18`.
The [example and pixel test](editor/tests/decorations.rs) applies italic
green text, types at three positions and undoes each edit. Set `source`
to `Some(SourceStyle::default())` and leave `rgba` at zero to inherit the
field colour. Undo restores even a fully deleted run. Run the test alone
in a signed-in Windows session. It creates a private desktop.

```powershell
cargo test -p exact-windows-editor --features decorations --test decorations -- --ignored
```

The packaged Windows app still refuses `decorations` in Contract.

On Windows, compare word movement with a native Rich Edit control. The
test and the apps use the same Windows compatibility and DPI manifest.
Insert each sample into an empty control and check the full text. On
Windows 11 ARM64, passing `3 500 kg` as the window title during creation
can drop the leading digit.

Run with and without Chinese and Japanese language support. With both
dictionaries present, expect 766 matching movements. When Windows
reports language-neutral rules for either language, Rich Edit can move
by character. The test checks those steps and the editor's ICU word
boundaries independently and reports how many moves differ. It also
checks Japanese movement after an editor closes and a new thread opens
another editor.

The first command also checks a Japanese phrase between long runs of
tab-separated text. The phrase has the same word boundaries as it does
on its own. In the surrounding text, check that Ctrl+Right in
`ab_3.14` stops before and after the underscore.

The second command measures the first Ctrl+Left on a long line and 100
repeats. The first move prepares the whole line for Windows. The field
remembers up to 65,536 word positions for one unchanged line. Editing it
invalidates those positions. The timings exclude keyboard delivery,
layout and paint.

```powershell
cargo test -p exact-windows-editor --test words -- --nocapture
cargo test --release -p exact-windows-editor --test words repeated_word_movement_cost -- --ignored --nocapture
```

Compare one request to move across a Japanese note with pressing
Ctrl+Right or Ctrl+Left one word at a time. Check both directions.
Windows can supply different word counts depending on the installed
dictionary. Each grouped move must reach the same word as the
individual steps on that machine.

```powershell
cargo test --release -p exact-windows-editor --test words japanese_word_movement_cost -- --ignored --nocapture
```

In a signed-in Windows session, check composition, readback and the
position of the first character through the system text services.

```powershell
cargo test -p exact-windows-editor --test tsf windows_text_services -- --ignored
```

Run the next check alone. It posts characters to a field while the engine is
held. After each character it compares a 24 × 24 pixel patch of the window's
own surface with the expected glyph, then checks the sequence of Contract
values after release. The timing ends when GDI has drawn the character. It
includes neither key travel nor composition and scanout.

The same command replaces a selection through a text service, as the Windows
emoji picker does. It checks undo and redo at the length limit and rollback
one unit over. It does not open the picker, which belongs to the signed-in
desktop. After a change to text services, choose an emoji with Windows + period
over a selection by hand.

```powershell
cargo test --release -p exact-windows --test field -- --ignored --nocapture
```

Run the Japanese input check only on an account set aside for tests, with the
Microsoft Japanese IME already loaded. The IME learns from what the test
commits, and offers it again to the person who uses the account. No scheduled
unit runs it.
The test switches the input language on its window thread, types `か`,
converts it to `カ` with F7 and commits with Enter. It starts a second
composition and checks that Escape restores the committed pixels. The
test then commits past the one-unit limit and checks that the editor
restores the previous value and accepts a new composition.

The reconversion cases use the [Microsoft IME key template](https://support.microsoft.com/en-us/windows/hardware/input-devices/microsoft-japanese-ime).
They select an existing カ, press Convert and F6, and commit か. The tests
check its position in a scrolled note and a single-line input. In the
input, nearby text should stay still and Undo should restore the original
selection and pixels. The tests restore the input mode and keyboard layout.

The placement test uses the Windows 11 conversion window at 100% scale.
It presses Space twice, changes the candidate with Down, returns to the
original with Up and checks that the window disappears after commit.
The two field positions must move the popup by exactly the same distance.

In a long single-line input, use Down and Up to return to the first
candidate. Check that its glyph has the same bounds. Press F7 and
Enter to commit カ. Up, Enter, Undo and Redo must each draw the field
without measuring it again.

The focus test switches to a private input window during conversion.
On return, one Undo removes the accepted character. With a zero-length
limit the original field must stay empty, with nothing to undo or redo.

```powershell
cargo test -p exact-windows --test japanese -- --ignored --test-threads=1
```

To try clause conversion in Profile, switch Display name to Japanese
hiragana input. Type `kyouhaiitenkidesu` and press Space. The current
clause should have a thicker underline. Right and Left move the thick
line between clauses. Enter removes both underlines.

The next test follows the same conversion from another process. It uses
UI Automation to read the whole composition and the active clause. It
checks the change events on conversion, commit, Escape and a commit past
the field limit. The private field must withhold the TextEdit pattern.
Run this test alone, only on an account set aside for tests, with the same
Japanese keyboard setup. It commits text, from which the IME learns.

```powershell
cargo test -p exact-windows-form --test mixed seeded_japanese -- --ignored
```

Check password masking and selection on any host. On Windows the same
command also checks that the provider denies access to the value.

```powershell
cargo test -p exact-windows-password
```

Run the [password field](tests/password.contract) check separately in a
signed-in Windows session. It posts characters to its own window, compares
the masked pixels for two different values and checks that the field answers
the copy, cut and undo commands itself. A second process queries the
test window and a native password control through UI Automation.
The test switches back to ordinary input before closing the window.

```powershell
cargo test -p exact-windows --test secure -- --ignored --nocapture
```

Measure isolated replacements and caret movement on the store. The second
test finds the previous and next grapheme near the end of a single
paragraph of up to 1,048,576 UTF-16 units. The timings exclude DirectWrite,
painting, the engine and delivery to the screen. The last command checks
every permitted restart against every reachable grapheme state.

```powershell
cargo test --release -p exact-windows-editor --test document single_character_replacement_cost -- --ignored --nocapture
cargo test --release -p exact-windows-editor --test document long_paragraph_navigation_cost -- --ignored --nocapture
cargo test --release -p exact-text --test all unicode_conformance::all_grapheme_restarts -- --ignored --nocapture
```

On Windows, measure single-character replacement through local paint.
Run this test alone in a signed-in session. Each sample replaces the
selected character. The test reports first use and 50 warm samples per
character. Timing starts at the first UTF-16 unit and ends at `GdiFlush`.
It excludes key delivery and desktop composition.

```powershell
cargo test --release -p exact-windows --test line -- --ignored --nocapture
```

To check [typing during layout](tests/multiline/reflow/dense.rs)
alone, run this command in a signed-in Windows session. The test
uses a separate desktop for its own window. It sends a second
letter both before and after the first goes to the layout worker.
It compares pixels, caret position, selection and text service hits
with fresh layout at four scales. It includes repeated Syriac and
Thaana words next to Arabic. The [font checks](editor/tests/shaping/reference.rs)
compare both caret positions at every UTF-16 offset, including after
a middle insertion. See [remote testing](../../llp/1197.001-reusing-ssh-for-windows-tests.research.md)
when running over SSH.

```powershell
cargo test --release -p exact-windows --test multiline seeded_dense_paragraph -- --ignored --nocapture
```

To compare [the edited field](tests/multiline/reflow/dense.rs)
with a fresh layout, run this test in a signed-in session. It types
one letter at a time, selects the paragraph and scrolls up twenty
rows and back at four scales. It checks the pixels, caret, text
service hits, selection bounds and the ranges used by UI Automation.
It runs on its own desktop.

```powershell
cargo test --profile host-dev -p exact-windows --features directwrite,quads --test multiline seeded_edit_and_scroll_across_a_wrapped_word -- --ignored
```

On an idle desktop, check wrapped lines, CRLF, range geometry after
scrolling, changes of scale and selection across short lines. Compare
arrow movement during layout against the painted DirectWrite field.
Check the caret across Hebrew and Arabic runs. The long paragraph test measures
one replacement and 100 arrow moves separately. Every move must put the
system caret at the correct position without reshaping. Compare the
result with a fresh paint.

[Select a long note](tests/multiline/reflow/jumps.rs) and compare it with
a short selection covering the visible rows. Check the pixels, text ranges
and bounds at the top, middle and end. The test also times three queries
together on a warm layout. It reads the visible text ranges, document
rectangles and selection bounds.

The [line range test](tests/multiline.rs) checks UI Automation
movement against text service rectangles. It inserts an emoji above
a wrapped line, changes CRLF to LF and widens the field. It also
compares moving 4,096 rows one at a time with moving the full distance
in one request. Run it on an isolated desktop in an optimized build.

```powershell
cargo test --profile host-dev -p exact-windows --features directwrite --test multiline seeded_line_ranges -- --ignored --nocapture
```

In a long document, a UI Automation client can move a range by many
paragraphs in one call. A line move counts the wraps in the current
view even when both endpoints are several screens away. Check a jump
to the middle of a wrapped paragraph from both ends of a note.

```powershell
cargo test --profile host-dev -p exact-windows --features directwrite --test multiline seeded_paragraph_ranges -- --ignored --nocapture
```

The [resize tests](tests/multiline/reflow.rs) restore a wrapped note
after several widths and two scales. Check the caret, text service hit
and sampled ink on each return. Reverse the drag by one step, then go
back to the starting width. The field can remember both sizes when
they fit and Undo and Redo leave both slots free. Then type, resize,
restore and undo.

For [color text](tests/multiline/reflow/jumps.rs), check the whole
field after resize, Undo and Redo. A return can reuse pixels until
a selection needs the same memory. A palette change, a new scroll
position or a replacement hardware target requires fresh pixels.

```powershell
cargo test --profile host-dev -p exact-windows --features directwrite --test multiline seeded_color_views -- --ignored
```

The decorated text measurement uses a 704 × 440 pixel area at 96 DPI with two decorated
spans per paragraph. With history enabled, it times 200 local edits
after 20 warmups in each of two documents. Each sample includes
selection, replacement, local DirectWrite layout, software painting
and `GdiFlush`. It excludes keyboard delivery, engine work and desktop
composition.

```powershell
cargo test --release -p exact-windows --test multiline -- --ignored --test-threads=1 --nocapture
```

On Windows, compare bounded DirectWrite analyzer calls with native
layout on long runs. The [shaping tests](editor/tests/shaping.rs)
check unbroken Latin, Arabic joining, combining marks and surrogate
pairs. They also refuse a join if adjacent calls disagree. Compare
an isolated line end with the same letters inside a longer run. A
different context can change a glyph or just its advance.

The [repeated-word check](editor/tests/shaping/retained.rs) inserts and
removes words in a wrapped paragraph. A word that moves keeps its font
handle. Check each line against fresh layout and compare line starts,
glyphs and advances with DirectWrite.

The [caret trial](editor/tests/shaping/keyboard.rs) starts with a
point on a wrapped line. Compare the UTF-16 offset, caret side, line
and horizontal position with DirectWrite. Insert through the Windows
store and undo. Check the edited caret and the restored lines. Include
spaces that wrap between Hebrew words. The right edge of a space can
give the correct screen position but the wrong insertion offset.

The [fallback checks](editor/tests/shaping/spans.rs) keep a letter and
its marks together when a font or script changes inside the grapheme.
For paragraphs with many short font runs, compare smaller requests
with [system fallback](editor/tests/shaping/reference.rs) over the
entire remaining text. Check each UTF-16 range, face and scale.
Repeating the same first character can still require a different font.
Compare identical short sources within one analysis and across edits.
For formatted paragraphs, [check glyphs and both sides of each caret](editor/tests/shaping/worker.rs)
against full system lookup. The [Markdown field test](form/tests/desktop/device.rs)
compares a fresh paint after changing a code fence, typing at the end
and scrolling a strikethrough as text wraps.
The [edit test](editor/tests/shaping/spans.rs) inserts and removes a
letter in the middle of a paragraph. It checks every range after the
shift and forces fresh requests when the language or font generation
changes. Keep this trial out of private fields.

[Check the bytes](editor/tests/shaping/context.rs) before reusing a
run. Removing a control can leave an empty request, and two buffers
can have the same length but different glyphs.

With Yu Gothic UI Regular installed, include the [recorded line ends](editor/tests/shaping/yu-gothic-ui.txt)
from [LLP 1197 D3](../../llp/1197-the-windows-host-in-exact3.rfc.md).
The shared breaker appends four Japanese characters, compares all six
positions with Chrome and removes the suffix. This check needs the
recorded font metrics. The form still uses native DirectWrite layout.

```powershell
cargo test --release -p exact-windows-editor --test shaping -- --include-ignored --nocapture
```

## Preview limits

Use trusted local plans. The preview checks the plan before creating a
window, including controls behind conditions and unopened routes.
The loose display accepts one text input with `fields`. The default `exact-windows-form`
build opens fixed forms. Enable `apps` for native menus on fixed forms,
routes, conditional fields and the general display. A focused editor handles
its editing shortcuts before the menu. Loose plans cannot supply native providers
or call `copyText`. A user can still copy selected text from a form.

The form links the carrier's `fields` feature. Its
[field control](src/field/control.rs) owns the live text and handles
text services, keyboard input, clipboard transfer and UI Automation.
The [window](form/src/desktop.rs) implements `FieldHost` to deliver
edits in order, move focus and reveal the caret. Keep the control
while its mount survives. Recreating it on a new frame discards
the user's selection, composition and undo history.

DirectWrite, text services, UI Automation, GPU composition and signed
app delivery still need qualification under
[LLP 1197](../../llp/1197-the-windows-host-in-exact3.rfc.md).
