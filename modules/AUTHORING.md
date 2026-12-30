<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->
<!-- Published on exact.expo.dev. The toolchain ships this file without docs/site, so link to site pages as https://exact.expo.dev/docs/. -->

# Build an app-owned module

Check the [standard packages](PACKAGES.md) and the [built-in
features](BUILTINS.md) first. Build an app-owned module for a platform
feature that they do not cover.

Start in an app directory with an `app.json` and an `app.contract`. Run
`exact module new meter`. This adds `local/meter` to `packages` and writes
a small provider for each of web, iOS, Android and macOS. Run the command
once. Edit the files it created directly.

```text
modules/meter/
  module.contract
  web/index.mjs
  ios/Meter.swift
  android/Meter.kt
  macos/Meter.swift
```

The generated declaration exports `async read() -> string`. The starter
returns `"ready"`. To see it on screen, use this component in a test app.

```text
use read from "local/meter"

component App:
  state status = "Waiting"
  mutation answer as shape string then display
  action start:
    send answer = read()
  action display:
    match answer:
      some(value):
        status = value
      none:
        status = "Read failed"
  view:
    column:
      button "Read" press=start
      text (failed(answer) ? "Read failed" : status)
```

From the app directory, run `exact check app.contract`, then
`exact module inspect ios`. Use `android`, `macos` or `web` to inspect
the corresponding target. Press Read to see the result. A missing implementation on a selected host
is a build error. Check `failed(answer)` to display a refused request.
The mutation's `then` action runs on a successful reply.

On a Mac with Xcode, run `exact dev ios` to try the example in Simulator.
Change “Read” to “Read again” and save. Exact reuses the executable,
reinstalls the bundle and relaunches the app. Press Read again to see
“ready”. Edit the return value in `modules/meter/ios/Meter.swift` and
save. Exact names the file and links a new executable.

Reuse lasts for one run of `exact dev`. It covers plain Swift providers,
including shared Apple sources, and one Swift library in
`apple/SDK/<Product>/` or `ios/SDK/<Product>/`. Use SwiftPM’s default source layout. A target can hold
Swift files, or C, C++ or Objective-C files with their headers in `include/`.
For example, import `MeterKit` in `Meter.swift` and return
`reading()` from `read`. Changing the string in
`ios/SDK/MeterKit/Sources/MeterKit/Reading.swift` triggers a new link even
when the provider and `modules/Package.resolved` stay the same.

The library can depend on packages from Git, such as SQLiteData.
[Pin them](#pin-swift-dependencies) in `modules/Package.resolved`. A changed
pin triggers a new link.

It can also depend on a package in the app directory. For example, with
`.package(path: "../../Packages/Lexicon")` it uses the package in
`ios/Packages/Lexicon/`. An edit to that package triggers a new link.

Exact copies the bundles in `ios/Resources/` on each save. An edit to a file
of a bundle keeps the executable. A new or removed bundle triggers a new link.

Exact links on every save, and names the file or setting that is the reason:

- if the library or a package in the app depends on a package outside the app
  directory, uses a build plugin, or has custom target paths, exclusions,
  resources or `unsafeFlags`
- if a target has a file of another kind, such as a module map or assembly
- if a C, C++ or Objective-C file includes a file outside these packages
- if a source uses its own location, as with `#filePath` or `__FILE__`. Exact
  then builds the library in place, so that it sees the original paths.
- for toolchain and Rust providers, frameworks and Metal shaders

Check the [simulator build plan](#build-for-a-phone) if a feature
prevents linking.

The installed CLI uses the simulator SDK pinned by the toolchain.
If you built the CLI from source, keep Git and the Exact checkout available.
The first run prepares the SDK from that checkout, also with `--once`. Later
runs [reuse it](https://exact.expo.dev/docs/platforms/ios#run-the-app-in-the-simulator)
until Exact's source files, its revision, Xcode, Rust, the CLI or a build
environment variable changes.

Use lowercase words separated by hyphens for the slug.
Keep the directory under the app root, or [link to a shared
one](#use-one-module-in-several-apps). Provider files must be regular files.
Swift files in other folders, such as `tools/`, are not part of the app.

Then read the part you need:

- [Use one module in several apps](#use-one-module-in-several-apps): link a shared folder from each app.
- [Install a device module](#install-a-device-module): the ready-made camera, scanner, storage and other modules.
- [Put readings above a sentence](#put-readings-above-a-sentence): furigana over selectable text on iOS, macOS and the web.
- [Port a label scanner](#port-a-label-scanner): read text in a photo on the device.
- [Keep drafts and preferences](#keep-drafts-and-preferences) in string keys.
- [Keep files between launches](#keep-files-between-launches): durable, cached and account files.
- [Edit documents in place on Android](#edit-documents-in-place-on-android): the system's file and folder pickers.
- [Send a batch to Supabase](#send-a-batch-to-supabase).
- [Tell a refresh from a relaunch](#tell-a-refresh-from-a-relaunch): read a process identifier.
- [Choose the public interface](#choose-the-public-interface): members, records and 64-bit integers.
- [Read a page from a local module](#read-a-page-from-a-local-module).
- [Cancel a thumbnail read when its key changes](#cancel-a-thumbnail-read-when-its-key-changes): stop work that a row no longer needs.
- [Implement the same member on each host](#implement-the-same-member-on-each-host): the entry file, libraries and resources for each host.
- [Pin Swift dependencies](#pin-swift-dependencies): one lock for every module's Swift packages.
- [Reuse a Swift package result](#reuse-a-swift-package-result): convert a package's type to the module's.
- [Test a Swift provider](#test-a-swift-provider) through its generated adapter on a Mac.
- [Build for a phone](#build-for-a-phone): preview builds and development signing.
- [Build a widget](#build-a-widget): a native view with props and events.
- [Ask for access](#ask-for-access): grants, permission prompts and location.
- [Open a link in the app](#open-a-link-in-the-app): declare a route for a custom link.
- [Rebuild after a native edit](#rebuild-after-a-native-edit): what a build can reuse.
- [Check an update](#check-an-update): which packages an update can select.

## Use one module in several apps

The apps of one npm workspace can share a module. Keep its folder in the
workspace and link to it from each app:

```sh
ln -s ../../../shared/meter apps/notes/modules/meter
```

List each app in `workspaces` of the root `package.json`, and `local/meter`
in `packages` of each `app.json`. `exact dev` also reloads when a file of the
shared folder changes. A link that leads out of the workspace is an error.
Install the npm packages that the web provider imports in the module's own
folder. A module with a provider in `rust/` cannot be a link.

On iOS and macOS, the module can also link just a Swift library. For
example, put `{"workspaces":["Apps/*"]}` in the root `package.json`.
Give `Packages/TypingCore/Package.swift` a library product named
`TypingCore`. From the workspace root, run

```sh
mkdir -p Apps/Editor/modules/kana/apple/SDK
ln -s ../../../../../../Packages/TypingCore Apps/Editor/modules/kana/apple/SDK/TypingCore
```

Use `import TypingCore` in the provider. For iOS alone, use `ios/SDK`
in place of `apple/SDK`. For macOS alone, use `macos/SDK`. The Simulator
builder relinks the app on each build when a library is linked this way.
In `Extensions/Keyboard/Package.swift`, use
`.package(path: "../../Packages/TypingCore")` to build against the same
files. The keyboard still builds separately.

Keep the link, package folder and library product names identical.
Exact tracks the files under the linked package, including resources.
Changing either a source or a resource requires a new binary. A path
dependency in a wrapper's manifest alone does not add files outside
the wrapper to the receipt. Link the library directly.

## Install a device module

Run `exact module install camera` from the app directory. Replace `camera`
with another name from the table for each feature you need. The command
writes the provider under `modules/` and adds its `local/` import to
`packages`. Commit the files with your app. Installation leaves permission
decisions to you. Put each grant in `grants` and give each Apple purpose
key a sentence in `apple.permissions` explaining how the app uses the data.

| Name | Hosts | Grants | Apple purpose keys |
| --- | --- | --- | --- |
| [`audio`](#schedule-short-sounds) | Standalone iOS, macOS, Android, web | None | None |
| `camera` | iOS, macOS, Android, web | `media.camera` | `NSCameraUsageDescription` |
| `face-tracking` | Standalone iOS | `media.camera` | `NSCameraUsageDescription` |
| `contacts` | iOS, macOS | `contacts.read` | `NSContactsUsageDescription` |
| `desktop-accessibility` | macOS | `device.desktop-accessibility`, `device.global-shortcuts` | None |
| [`desktop-window`](#move-the-window-and-hold-its-shape) | macOS, Windows | None | None |
| [`documents`](#edit-documents-in-place-on-android) | Android, iOS, macOS | `storage.documents` | None |
| [`fit-actions`](https://exact.expo.dev/docs/learn/styles#swiftuis-spacing) | Standalone iOS and macOS | None | None |
| `gallery` | iOS, Android | `device.photos-add` | `NSPhotoLibraryAddUsageDescription` |
| [`gamepad`](https://exact.expo.dev/docs/learn/interactions#press-a-button-with-a-game-controller) | Standalone iOS, macOS, web | None | None |
| [`global-pointer`](#record-clicks-in-other-apps) | Standalone macOS, Windows | `device.global-pointer` | None |
| [`global-shortcuts`](https://exact.expo.dev/docs/platforms/windows#hear-a-shortcut-in-any-program) | Windows | `device.global-shortcuts` | None |
| [`live-text`](#select-text-in-a-photo) | iOS 16+, macOS 13+ | None for app files | None |
| [`maps`](#draw-routes-and-areas-on-the-web) | web | None | None |
| [`microphone`](#hear-the-microphone) | Standalone iOS, macOS, Android, web | `media.microphone` | `NSMicrophoneUsageDescription` |
| [`midi`](#read-notes-from-a-midi-keyboard) | Standalone iOS, macOS, Android, web | `device.midi` | None |
| [`process`](#run-a-command-line-tool) | macOS, Linux | `process.run` and the programs, as in `process.run git node` | None |
| [`reading-editor`](#put-readings-above-a-sentence) | Standalone iOS and macOS | None | None |
| [`reading-text`](#put-readings-above-a-sentence) | Standalone iOS and macOS, web | None | None |
| `reminders` | iOS 17+, macOS 14+ | `reminders.write` | `NSRemindersFullAccessUsageDescription` |
| `scanner` | iOS, macOS | None for image bytes | None |
| [`screen-capture`](https://exact.expo.dev/docs/platforms/windows#take-a-picture-of-every-display) | Windows | `device.screen-capture` | None |
| [`screenshots`](https://exact.expo.dev/docs/platforms/windows#save-an-existing-screenshot) | Windows | `fs.read` for the source and `fs.write screenshots:/` | None |
| `shortcut-holds` | macOS | `device.global-shortcuts` | None |
| `speech` | iOS, macOS, Android | `speech.recognize`, `media.microphone` | `NSSpeechRecognitionUsageDescription`, `NSMicrophoneUsageDescription`, Android `RECORD_AUDIO` |
| [`speech-synthesis`](#highlight-the-spoken-text) | iOS, macOS, Android, web | None | None |
| [`group-storage`](#share-files-between-ios-apps) | iOS, macOS | `group:<id>/` | App Group |
| [`kv-storage`](#keep-drafts-and-preferences) | iOS, macOS, Android, web | `storage.files` | None |
| [`storage`](#keep-files-between-launches) | iOS, macOS, Android | `storage.files` | None |
| `system-audio` | macOS 14.2+ | `device.system-audio-recording` | `NSAudioCaptureUsageDescription` |
| [`watch-pulse`](#show-apple-watch-heart-rate-on-iphone) | Standalone iOS | None | None |
| [`watch-workout`](#show-apple-watch-heart-rate-on-iphone) | watchOS 26+ | `device.health-read`, `device.workout-processing` | `NSHealthShareUsageDescription` |
| [`window-capture`](#capture-one-window) | macOS 15.2+, Windows | `device.window-capture` | None |
| [`window-resize`](https://exact.expo.dev/docs/learn/windows#window-size-and-relaunch) | Standalone iOS 26+, macOS | None | None |

Import the members you use, for example
`use { requestCamera, camera-preview } from "local/camera"`.
Start permission requests from a button press. Show a fallback when the
call fails or the user declines.

- Run `exact module install face-tracking` to animate one avatar on iOS.
  Add `media.camera` to `grants`. Set `apple.permissions.NSCameraUsageDescription`
  to a sentence such as “Use your expressions to animate your avatar on this device.”
  Explain how you use face data in your privacy policy. The installed provider
  keeps only the latest sample in memory. The generated `PrivacyInfo.xcprivacy`
  declares no collection or tracking for this use. Review those disclosures
  before adding recording or transmission.
- Import `use { startFaceTracking, stopFaceTracking } from "local/face-tracking"`.
  Release any camera preview first. From a button action, use
  `send started = startFaceTracking()` with `mutation started as shape bool`.
  Starts that overlap a permission request wait for the same result.
  Starting again during capture returns true. Offer manual controls on
  unsupported devices or after denial.
  Call `stopFaceTracking()` when leaving the avatar.
  After an interruption or failure, start again from a press.
- Edit the installed file `modules/face-tracking/ios/Provider.swift`. Give
  `FaceTrackingModule` a reference to your renderer and replace the body of
  `receive(_:at:)` with these lines, adapting the method names to your renderer.

  ```swift
  latest = values.map { (time, $0) }
  guard let values else { return renderer.reset() }
  renderer.update(values, at: time)
  ```

  Keep this callback short. It runs on the main queue at up to 60 frames per
  second. Reset the avatar when the face leaves view or capture ends. Ignore
  the timestamp on reset. For a binary input queue, copy the bytes of the
  unwrapped `values` with `withUnsafeBytes(of:)`
  before returning. Use `time` for the frame timestamp in seconds.
  The 256 bytes are 64 little-endian floats. Slots 0–51 are weights in
  `FaceReader.locations` order, each from zero to one. Slots 52–55 give the
  head rotation in ARKit world space. Slots 56–59 and 60–63 give the left
  and right eye rotations relative to the head. Each quaternion is x, y, z, w.
  No sample passes through Contract.
- For an Android app that already supplies camera frames, use the
  [Kotlin avatar example](https://github.com/expo/exact/blob/main/modules/examples/face-tracking/README.md) on your camera
  worker. It fills the same buffer from unmirrored images. The head turns
  relative to the camera. The eyes stay at identity and tongue weight stays
  zero. The installed `face-tracking` provider still requires iOS.
- Mount `camera-preview(width="100%", height=160, unavailable=onError)`
  after `requestCamera()` returns true. The error action takes a string.
  On Android, approve `android.permission.CAMERA` in `android.permissions`.
  On the web use HTTPS or localhost. Removing the view stops the live feed.
- To review a still in the view, give it an `id` and listen for `phase`.
  With `id="finder"`, call `camera-preview.shutter(target="finder")` from a
  button when the phase is `"live"`. The view releases the camera and reports
  `"review"`. Keep overlays in Contract so the user can still move them.
  Call `camera-preview.retake(target="finder")` to discard the picture and
  reopen the lens. Use `front=true` to request the front camera. While
  reviewing, a change of lens takes effect on retake.
- The still stays in the view until retake or removal. Apple devices use
  photo capture. Android and the web hold a frame of the preview. No path
  or bytes leave the view, and there is no microphone or photo library request.
- To save an edited copy, run `exact module install gallery`. Import
  `use saveImage from "local/gallery"` and declare `mutation result as shape string`.
  In the Save button’s action, write
  `send result = saveImage(path="app:/data/edit.png")`. Pass a finished JPEG
  or PNG up to 32 MiB under `app:/data/`. Keep the file unchanged until the
  call returns. Each save creates a new photo. The system keeps the image
  data and may rewrite the file header. Both providers check that the
  image decodes at thumbnail size. This can miss damage elsewhere in the file.
  The result is `"saved"` after publication, `"refused"` if the system denies
  access or `"failed"` if the image cannot be read or written. The module
  never asks to read the library.
- `findContacts(query="Lin")` returns up to 50 matching `AddressEntry`
  values with an identifier, name, first phone number and first email.
  An absent phone number or address is an empty string.
- `addReminder(title="Read", timeZone="America/Los_Angeles", year=2028, month=2, day=29, hour=16, minute=30)`
  saves an alarm on the default list and returns its identifier. Use a
  named time zone. A local time skipped by a clock change fails.
- Run `exact module install system-audio` and add `local/system-audio` to
  `packages`. Grant `device.system-audio-recording` and explain the
  recording in `apple.permissions.NSAudioCaptureUsageDescription`.
  On macOS 14.2 or later, pass the PID of another process that has opened
  audio. Capture includes all its windows. Other hosts cannot use this module.
  From a button, call `openProcessAudio(pid=meetingPID)` to monitor the level.
  Call `readProcessAudio()` for the largest absolute sample on either channel
  since the previous read (`peak`, with 1 at full scale) and `state`. If a
  buffer arrives during a read, its peak carries over to the next buffer
  or the final reading when the process exits. A live track can read zero
  during silence or before the first buffer arrives. Call `closeProcessAudio()`
  to stop monitoring. Reads then report `closed` with a peak of zero.

  A Record button calls `startProcessRecording(pid=meetingPID)`. Monitoring
  and recording can start in either order and must use the same PID.
  Call `stopProcessRecording()` to save a stereo CAF file. The last consumer
  to stop releases the tap. If the process quits, the tap closes and the
  open meter reports `process-exited` instead of `live`. Stop to save the take
  and close the meter before selecting another PID.

  Canceling the sheet returns false. After cancellation or a failed write,
  call Stop again to retry or `discardProcessRecording()` to delete the take.
  A cleanup error after a successful save says the file was saved and gives
  the Core Audio error code. Closing the session discards any unsaved take.
  For a separate microphone recording, use `@exact/media` with its own grant.
  Speech recognition still uses the microphone.
- Run `exact module install speech` to hear one short command. Add
  `speech.recognize` and `media.microphone` to `grants`. On Android approve
  `android.permission.RECORD_AUDIO` in `android.permissions`. On Apple
  hosts explain both permissions from the table in `apple.permissions`.

  In the [commands example](https://github.com/expo/exact/blob/main/modules/schema/src/local/install/speech/commands.contract),
  press **Listen**, say “play again” and press **Stop**. Call
  `startListening(locale="en-US")` from a press. A refusal of microphone
  access returns `false`. Apple requires on-device recognition for the
  locale. Android uses the on-device recognizer when available on Android
  12 or later. Otherwise the [system recognizer](https://developer.android.com/reference/android/speech/SpeechRecognizer)
  may send audio to its provider. With no recognizer Android returns `false`.

  After a successful start, `stopListening()` waits up to five seconds for
  the final words. On Android it returns the latest result even if the
  recognizer stopped early, or an empty string if it heard nothing.
  Leaving the foreground or closing the Android session ends the take.
  Stop before navigating away from a practice screen.

  Use one microphone at a time. Finish `closeMicrophone()` before listening
  for a command and finish `stopListening()` before reopening the microphone
  for scoring. On Android a second start returns `false` while either module
  is listening. Opening the microphone during a command returns `"unavailable"`.
  To get this check with an older copy of `microphone`, save your edits,
  move `modules/microphone` aside, remove `local/microphone` from `packages`
  and run `exact module install microphone` again.

Run `exact check ios` or the corresponding host check, then rebuild the
app. Exercise the prompt and denial paths on a device with the hardware
you plan to use.

For push-to-talk on a Mac, run `exact module install shortcut-holds` and
add `device.global-shortcuts` to `grants` in `app.json`. Put the bindings in
one resource so the app receives the edges in order, even when another
app has focus.

```contract
use ShortcutHold, shortcutHolds from "local/shortcut-holds"

component App:
  state listening = false
  resource hold = shortcutHolds(keys=["Fn", "Control+Fn"], cancelOnEscape=true) when listening as shape ShortcutHold else empty()
  action toggle:
    listening = !listening
  view:
    column:
      button (listening ? "Stop" : "Enable shortcut") press=toggle
      if listening:
        text hold.reason
        text hold.keys
        text hold.phase
```

Use either binding or both. The stream accepts `Globe` and `Fn+Control`
as aliases. After `ready`, each `pressed`, `released` or `cancelled`
reports `Fn` or `Control+Fn` in `keys`, even when you use an alias.
Adding Control releases Fn before pressing Control+Fn. With Control
already down, Fn starts Control+Fn directly. Lifting either key sends
one `released`. Shift, Option or Command ends an active hold and
prevents either binding from starting. Press Fn again without those
modifiers to start another hold, even if you listen only for Control+Fn.

Omit `cancelOnEscape` to listen only for modifier changes. With it set
to true, the first Escape with just the held keys cancels the take.
Even if the stream is full, the front app does not receive that Escape.
Discard the take on `cancelled` or stream failure. Releasing the keys
after cancellation sends no further event. Escape works normally outside
the hold.

An `unavailable` event or a cancellation with a `reason` ends the stream.
You can retry as soon as you correct the problem.
For `input-monitoring` or `accessibility`, allow the app under
System Settings → Privacy & Security → Input Monitoring or Accessibility,
respectively. Exclusive cancellation needs Accessibility. For `secure-input`,
leave the secure field or unlock the Mac. For `busy`, close the other
subscription in this session. `unsupported` means the binding is unknown
or macOS could not install or keep the required event tap.

For dictation on a Mac, run `exact module install desktop-accessibility` and
add `device.global-shortcuts` and `device.desktop-accessibility` to
`grants` in `app.json`. The built-in device grant table omits
`device.desktop-accessibility` because this grant belongs to the
installed module. Allow the built app in System Settings under
Privacy & Security → Accessibility. Enable the shortcut, focus a text field
in another app and press Control-Shift-F8. Choose a different function key
from 1 through 12 if another app uses that shortcut.

```contract
use FocusedTextContext, focusedTextContext from "local/desktop-accessibility"

component App:
  state listening = false
  resource caret = focusedTextContext(functionKey=8) when listening as shape FocusedTextContext else empty()
  action toggle:
    listening = !listening
  view:
    column:
      button (listening ? "Stop" : "Enable Control-Shift-F8") press=toggle
      if listening:
        text caret.reason
        if caret.editable:
          text caret.app
          text (caret.selectionLength > 0 ? "Replace selection" : "Insert at caret")
          text (caret.prefix.endsWith(" ") ? "Space already present" : "Check spacing")
```

Opening the stream registers the shortcut. Each press reads the focused
field once, wherever the pointer is. Stopping the stream releases the key.
The latest result counts `presses`. A nonempty `reason` tells the user
what to do next and carries no text from the field.

On success, `app` is the bundle ID and `role` is the accessibility role.
Compare `control` only across consecutive reads in this subscription.
It grants no access. `editable` reports whether the field allows replacing
the selection. Both `selectionLength` and the limit of 32 on `prefix` count
UTF-16 code units. The prefix ends where the selection starts and drops
a split surrogate at either edge. Secure or unverifiable fields give no
context. Avoid logging or saving the prefix.

### Choose a menu command or dictate into another app

On macOS, install and grant `desktop-accessibility` as above. Choose a
different Control-Shift-function key for each stream. Keep the destination
app in front. Opening a stream registers its key. Only a fresh press
starts a read or authorizes a recording.

This example proposes File → Export as PDF on Control-Shift-F9.
Control-Shift-F10 replaces the selection with a sample transcript.
Choose **Use shortcut** before returning to the editor to try
Command+Shift+N instead.

```contract
use MenuReading, menuCommands, invokeMenuCommand from "local/desktop-accessibility"
use DictationTarget, dictateHere, insertDictatedText, dispatchShortcut from "local/desktop-accessibility"

component App:
  resource menu = menuCommands(functionKey=9) as shape MenuReading else empty()
  resource target = dictateHere(functionKey=10) as shape DictationTarget else empty()
  state shortcut = false
  mutation result as shape string
  task offer when current(menu) && menu.commands.length > 0 key=(menu.commands.at(0)?.choice ?? ""):
    change(exportPDF)
  action exportPDF:
    let matches = menu.commands.slice(0, 512).filter(item => item.path == "File → Export as PDF" && item.enabled)
    if matches.length == 1:
      send result = invokeMenuCommand(choice=(matches.at(0)?.choice ?? ""))
  task complete when current(target) && target.recording != "" key=target.recording:
    change(deliver)
  action deliver:
    if shortcut:
      send result = dispatchShortcut(recording=target.recording, keys="Command+Shift+N")
    else:
      send result = insertDictatedText(recording=target.recording, text="Tea 🍵")
  action toggle:
    shortcut = !shortcut
  view:
    scroll width="100%" height="100%":
      button (shortcut ? "Use text" : "Use shortcut") press=toggle
      text target.reason
      text menu.reason
      text (result ?? "")
      for command in menu.commands key=command.choice:
        if command.enabled:
          text command.path
```

**Menus.** Read `menu.commands` for the closed menu. Each row carries
`path`, `enabled`, `shortcut` and a single-use `choice`. A shortcut can
be empty or use a numeric glyph or virtual key when macOS supplies no
character. Disabled ancestors disable their descendants. A partial read,
more than eight path components or more than 512 accessibility nodes
(including containers and separators) gives an empty list and a reason.

The provider skips separators, empty menus and items with an empty title
or a title containing the path separator ` → `. Read `menu.omitted` for
the number skipped. A skipped submenu counts once, including its contents.

Pass the matching choice to `invokeMenuCommand` while the same app is
frontmost. Clicking a button in your own window can change the frontmost
app. Use a voice selection or a task as above. The confirmation names
the bundle and path. After **Allow Once**, the provider scans again and
presses only a unique enabled match with the same shortcut. Every attempt
consumes that reading, including cancellation. Escape, closing the panel
or pressing the same hotkey again cancels either confirmation. If macOS
cannot reserve Escape for the panel, the provider refuses the action.

**Dictation.** Start recording when `dictateHere` supplies a nonempty
`recording`. Keep that ID with the audio and pass it to
`insertDictatedText` with the final transcript, even if recording took
more than five seconds. The provider does not record audio. It sets the
selected text directly and leaves the clipboard alone. The field must
support selection replacement and focus notifications. Secure fields,
leaving the editor even briefly, a new press on that key or stopping
the stream invalidate the target. Start a new recording after a refusal.

For a voice command, spend the same ID on `dispatchShortcut` instead.
It requires its own confirmation of the bundle and keys. Use `Command+`
or `Command+Shift+` followed by one uppercase A–Z letter. The current
keyboard layout must map it to exactly one key. Success means the key
events were posted to the editor. The editor decides how to handle them.

All three actions return an empty string on success or a reason to show
the user. A failed accessibility action can have an uncertain outcome.
Check the destination before trying again.

### Record clicks in other apps

On macOS or Windows, run `exact module install global-pointer` and add
`"device.global-pointer"` to `grants` in `app.json`. No system permission
prompt is needed. This recorder counts one step per press, even when its
window is hidden. Clicks in the recorder itself, including Stop, stay out.

```contract
use GlobalPointerEvent, presses, startListening, stopListening from "local/global-pointer"

component App:
  state recording = false
  state steps = 0
  mutation started as shape bool then listen
  mutation stopped as shape bool
  resource edge = presses() when recording as shape GlobalPointerEvent else empty()
  derive reason = match failure(edge) { case some(e) => e.code, case none => "" }
  action start:
    send started = startListening()
  action listen:
    recording = started ?? false
  task step when current(edge) && edge.kind == "down" key=`${edge.time}-${edge.button}`:
    change(count)
  action count:
    steps = steps + 1
  action stop:
    recording = false
    send stopped = stopListening()
  view:
    column:
      button "Record" press=start testId="record" disabled=(recording || pending(started) || pending(stopped))
      button "Stop" press=stop testId="stop" disabled=!recording
      text `Steps: ${steps}` testId="steps"
      if reason == "OverflowError":
        text "Recording missed clicks. Stop and try again." testId="overflow"
      elif failed(edge):
        text "Recording interrupted. Stop and try again."
```

The task key includes the button because two buttons can go down at
the same time.

Call `startListening()` from a button, menu item or shortcut. A timer
cannot start recording. The monitor runs only while the session has a
reader. Closing the last read ends the recording. Reopening it takes a
fresh start. You can call `stopListening()` even without a press.

Each `edge` has a `kind` of `"down"` or `"up"`. Read `screenX` and `screenY`
in points from the top left of the primary display, as in
`local/desktop-window`. The `button` is 0 for left, 1 for middle and 2
for right. The flags are `shiftKey`, `ctrlKey`, `altKey` (Option) and
`metaKey` (Command). The event's `time` is Unix milliseconds, on the
same clock as `exactTime()`'s `epochAtZero` plus `performanceNow()`.

The monitor cannot change or consume a click. It receives no movement,
scrolls or keystrokes. Each reader can queue 64 events. If another
arrives while the queue is full, the monitor stops serving that reader
immediately. The reader gets its queued events in order and then fails.
Check `failed(edge)` before saving a recording. The code in `failure(edge)`
is `OverflowError` when the reader fell behind. Stop and start a fresh recording
to avoid saving a guide with missing steps.

### Schedule short sounds

Run `exact module install audio` for standalone iOS, macOS, Android or web.
Start from a button press. Put your short samples in `samples.json`,
an array of base64 strings. Encode each sample as signed little-endian
16-bit mono PCM at 48 kHz, without a file header. Use standard padded
base64 without line breaks. To try the clock silently, use `["AAA="]`.

The [practice example](schema/src/local/install/audio/practice.contract)
reads the bank with `data samples: string[] from "./samples.json"`. It
plays the first sample at 250 and 750 milliseconds every two seconds.

```text
send take = loopSounds(durationMs=2000, samples=samples, cues=[
  SoundCue(sample=0, atMs=250, gain=1),
  SoundCue(sample=0, atMs=750, gain=0.5)
])
```

Use `scheduleSounds` with the same arguments for a count-in that plays
once. For a backing groove, `loopSounds` repeats the mixed buffer without
a gap until you call `stopTransport()` or start another take. The clock
counts across passes. Once `startClockMs` is available, it stays fixed
for the loop. For a MIDI note played during this example, its place in
the bar in milliseconds is `(note.clockMs - startClockMs) % 2000`.

Use 1 to 16 samples totaling at most 128,000 encoded characters and
1 to 128 cues. Each cue names a zero-based sample index, a nonnegative
offset in milliseconds and a gain from 0 to 1. Overlapping cues mix.
Set `durationMs` to 1 through 60,000 whole milliseconds for one pass.
At 48,000 mono floats per second, a minute takes 11.52 MB per buffer.
This limit leaves room for the player’s copy and a replacement mix.
The player rounds each start to the nearest frame at 48 kHz. Each sample
must finish within the pass.
An invalid batch leaves a pending or playing take alone.

A successful call replaces the take and returns its number. Take numbers
increase within a session and may skip values. Read `transportTime()` for
the take number and its playback position in milliseconds. A one-shot take
holds at the end. `stopTransport()` clears both values to zero. The
position measures progress through the audio buffer. Output latency
varies by device and route. `startClockMs` tells when the first frame
of the take reached the output, on the device's steady clock and as the
platform reports it. It is `none` until the platform has a reading, a
few frames into the take, and stays after the end. A very short take,
or one during which the app was too busy to look, can end without one.
For a one-shot take, this estimate adjusts if playback stalls.

On Android, the module plays a premixed take through a static `AudioTrack`.
For a note that should sound as soon as the learner presses a key, declare
a WAV file instead. Put a 16-bit PCM clip in `assets/pulse.wav` and try
this pad without installing a module.

```contract
sound "assets/pulse.wav"
component Pad:
  action hit:
    playSound("assets/pulse.wav", gain=0.8)
  view:
    button "Hit" press=hit
```

Declared sounds request exclusive low-latency AAudio output and fall back
to shared output. Android decides whether the route supports exclusive
use. The mixer asks for two bursts and adds a burst when it detects
underruns. At 48 kHz with 192 frames per burst, two bursts hold 8 ms
of sound. The delay to the speaker also depends on the route. A device
change can interrupt a note while the mixer reopens the stream.
The app's `audio_session` still controls audio focus.

On iOS, playback uses the app's current audio session. The default
[`soloAmbient` category](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/soloambient)
respects Silent mode. If the engine stops before playback finishes,
the clock resets to zero.

**Play a declared WAV on a beat.** On iOS and Android, `performanceNow()`
counts milliseconds since the session started, including sleep. The audio,
MIDI and microphone modules use a device clock that stops during sleep.
Apple uses host time and Android uses `System.nanoTime()`. A MIDI note's
`clockMs` and the first microphone sample's `clockMs` already agree with
`startClockMs`. Subtract the start to score either one.

For `playSound(at=)`, read `performanceNow()` just before sending
`transportTime()` and again when its answer arrives. Call those readings
`sent` and `received`. The answer's `clockMs` samples the device clock
during that interval. Once `startClockMs` has a value, schedule a future
cue like this, with `start` set to that value and `beatMs` measured from
the start of the take.

```text
let shift = (sent + received) / 2 - p.clockMs
playSound("assets/tick.wav", at=start + beatMs + shift, group="piano")
```

The [keyboard drill](schema/src/local/install/audio/drill.contract) uses
the same conversion on iOS, macOS, Android and web. Put a declared note
in `assets/tick.wav` and use the same `samples.json` as above. Press
**Start**, then **Add note** to play a note one second into the next bar.
If your installed copy lacks `clockMs`, save any edits, move `modules/audio`
aside, remove `local/audio` from `packages` and reinstall it.

The drill accepts a round trip of at most 8 ms. While the device stays
awake, that limits the uncertainty from waiting for the answer to 4 ms
either way. Retry a slow read. You can reuse the shift for later cues
while the app stays active. Measure again on resume. Output latency,
clock resolution and playback stalls can still affect what you hear.
The mobile hosts refuse a computed `animation-delay`, so this conversion
alone cannot start keyframes on a beat.

### Read notes from a MIDI keyboard

Run `exact module install midi` for standalone iOS, macOS, Android or web and
add `device.midi` to `grants` in `app.json`. The app decides which
keyboards to hear and reads at its own pace. Each message carries
the time that the MIDI driver gave it, so the pace does not change the
score.

The [play-along example](schema/src/local/install/midi/play-along.contract)
starts a take of the [audio module](#schedule-short-sounds) and shows how
far into the take each note and sustain pedal change occurred.

```text
task listen when open:
  every(50, read)
action read:
  if !pending(heard):
    send clock = transportTime()
    send heard = readMidi()
```

Keep the `pending(heard)` test. A read takes the waiting messages with it, and
a second `send` drops the answer to the first.

- `openMidi()` answers `granted`, `denied` or `unavailable`. Call it from
  a button press, since a browser asks the user. A browser without
  [Web MIDI](https://developer.mozilla.org/en-US/docs/Web/API/Web_MIDI_API),
  such as Safari, and a device without MIDI answer `unavailable`. On the
  web use HTTPS or localhost.
- `connectInput(id=…)` starts listening to an input and answers whether it
  could. It stays connected until `disconnectInput(id=…)`. Connect as many
  as you like. Declare the mutation `queue`, or a second `send` cancels a
  connection that is still opening.
- `readMidi()` returns the current `inputs` and the `notes` and `controls` since
  the last read. A note has its `input`, a `channel` from 1 to 16, a `note`
  from 0 to 127, where 60 is middle C, a `velocity`, `down` and `clockMs`.
- `closeMidi()` stops all of it.

`clockMs` and the `startClockMs` of `transportTime()` read the same clock.
Subtract them to place a note in the take. For example, a note at 1012 with
a start of 500 was played 512 milliseconds into the take. A note from
before the take is negative, and one after its end is later than the
duration. Compare against `startClockMs` and not `timeMs`, which moves on
while you read. An audio module installed before this field was added
needs the new files. Take `local/audio` out of `packages`, move
`modules/audio` away and install it again.

For sustain, filter the control changes as in the example.

```contract
state pedals: MidiControl[4] = []
action hear:
  match heard:
    some(read):
      pedals = pedals.concat(read.controls.slice(0, 512).filter(c => c.controller == 64)).slice(-4)
    none:
      status = "Cannot read"
```

Each change carries `input`, `channel`, `clockMs`, `controller` and `value`.
Controller and value range from 0 to 127. For controller 64, a value of
64 or more means pedal down. Defer releases on that input and channel
until the pedal comes up. To replay a read in arrival order, process each
control after `notesBefore` notes from that read. Keep controls with the
same count in list order, even when their timestamps match.

Up to 512 notes and control changes combined wait for a read. Later ones
are counted in `missed`. Release all notes and pedals if `missed` is nonzero.
Clear pedal state for any input that disappears or disconnects.
When a keyboard is unplugged or disconnected during a held note, the read
returns one release for each key still down, with a velocity of zero.

Pair a Bluetooth keyboard through the system or your own module. Keep
reading while pairing. Once the platform exposes a MIDI input, it appears
in `read.inputs` just like a USB keyboard. Call `connectInput(id=input.id)`
for the new entry. A Bluetooth bond alone may expose no MIDI port. On
Android, keep the device from `MidiManager.openBluetoothDevice` open
while using it. On the web, only inputs exposed by Web MIDI are visible.

To update an earlier installation, save your edits, move `modules/midi`
aside, remove `local/midi` from `packages` and install again. Include
`"controls": []` in test answers that have no control changes.

### Hear the microphone

Run `exact module install microphone` for standalone iOS, macOS, Android or web.
Add `media.microphone` to `grants` in `app.json`. On iOS and macOS, explain
what the app listens for in `apple.permissions.NSMicrophoneUsageDescription`.
Open the microphone before starting the take. On iOS, opening it switches
the audio session to `playAndRecord`, which can stop an existing take.
Closing restores the previous category. On macOS, switching to another
app pauses the microphone.

On Android, approve the permission in `app.json` as well.

```json
"android": { "permissions": ["android.permission.RECORD_AUDIO"] }
```

The samples go to a function in `app.ts`, which returns the few values that
Contract needs. The clap-along example
([Contract](schema/src/local/install/microphone/clap-along.contract),
[TypeScript](schema/src/local/install/microphone/clap-along.ts)) plays a take of
the [audio module](#schedule-short-sounds) and shows how far into it each clap
was. This function returns the peak of the new samples:

```ts
import { readMicrophone } from "local/microphone"

export async function peak(): Promise<number> {
  const { samples } = await readMicrophone({ overlapMs: 0 })
  const sound = new DataView(samples.buffer, samples.byteOffset, samples.byteLength)
  let peak = 0
  for (let at = 0; at < sound.byteLength; at += 4) peak = Math.max(peak, Math.abs(sound.getFloat32(at, true)))
  return peak
}
```

- `openMicrophone(echoCancellation=…)` answers `granted`, `denied` or
  `unavailable`. On the web it can also answer `paused`: the microphone is
  open, but the browser holds the sound back, for example because no press
  started the call. Read as after `granted`, and ask for another press if
  the state stays `paused`. A call that a later one replaces, or that
  `closeMicrophone()` ends, fails. Call it from a button press. On the web use
  HTTPS or localhost. Choose `false` to score a performance. Gain control and noise
  suppression are then off too, and the microphone also hears what the
  speaker plays. `true` removes the app's own sound but changes and delays
  the rest. On iOS, scoring uses the built-in microphone or a connected
  wired or USB input. With echo cancellation on, iOS can also select a
  Bluetooth headset microphone over the hands-free profile (HFP).
- `readMicrophone({ overlapMs })` returns what was heard since the last read.
  `samples` holds little-endian 32-bit floats from -1 to 1, in mono. There
  are `sampleRate` of them in a second. Read the rate each time, since it
  depends on the device.
- `closeMicrophone()` lets the microphone go.

`clockMs` is the time of the first sample on the clock of `startClockMs`
from `transportTime()`. Sample `i` was heard at
`clockMs + i * 1000 / sampleRate`. Subtract `startClockMs` to place it in the
take. `clockMs` is `null` when there are no samples. On iOS and macOS,
sample times are accurate to about 2 ms on the device clock. This estimate
excludes the delay between the speaker and the microphone.

A function in `app.ts` keeps nothing between calls. To follow a sound from one
block into the next, ask for up to 1000 ms that you have already read with
`overlapMs`. The first `repeated` samples of the block are those. Report only
what begins after them.

Two seconds of samples wait for a read. After that the oldest are left out and
counted in `missed`. The samples of one block always follow each other without
a gap, so a read can return fewer than are waiting. Read every 50 ms from a
task and keep the `pending` test, as in the example.

`state` is one of these:

- `listening`: the microphone runs.
- `paused`: the app is in the background, a call or another app has the
  microphone, or its owner has switched it off. Keep reading. Sound comes
  again when that ends. The next read still returns the samples from before
  the pause, and no block joins them to later ones. On the web, samples that
  nobody read before the sound came back are left out and counted in `missed`.
- `closed`: the app has not opened the microphone, or it is gone. On the web,
  unplugging it or taking back the permission closes it.

The platform's own estimate of the delay is taken off, but not all of a
speaker, a Bluetooth headset or a microphone is in it. That leaves a fixed
offset. To measure it, play a few clicks through the speaker without echo
cancellation, take the median of `heard - planned`, and subtract it from later
scores. Measure again when the player changes the headset.

### Draw routes and areas on the web

Run `exact module install maps` and `npm install --prefix modules/maps`
from the app directory. Commit the generated lockfile. The web build
bundles MapLibre GL JS and its styles with the view. Supply your own
[map style](https://maplibre.org/maplibre-style-spec/) and tile sources.
The browser needs WebGL 2 and permission to run blob workers.

```contract
use { map-view, MapCoordinate, MapPolyline, MapMarker } from "local/maps"

component App:
  derive a = MapCoordinate(latitude=10, longitude=20)
  derive b = MapCoordinate(latitude=10.01, longitude=20.02)
  derive line = MapPolyline(id="metro", coordinates=[a, b], color="#d42e12", width=4, zIndex=1)
  derive price = MapMarker(id="flat", coordinate=a, label="$249")
  view:
    map-view styleUrl="/style.json" center=a zoomLevel=12 polylines=[line] markers=[price] width="100%" height=400
```

Serve the style at `/style.json` or change `styleUrl`. Bind `markerpress`
to an action taking the marker ID as a string. Bind `unavailable` to
receive one message per failed style load or rejected edit. If an edit
leaves a route with only one point, for example, the map keeps the
previous route and camera until you supply a valid update.

In the [metro example](schema/src/local/install/maps/metro.contract),
select a price to open an 88 px card. The view binds
`cameraPaddingBottom=(card ? 88 : 0)` to lift the attribution and bottom
controls and keep the center pin above the card. Supply a nonnegative
height in CSS pixels. While the map’s bottom edge is in the screen’s
bottom safe area, the view adds the distance from that edge to the safe
boundary. Zero or an omitted value clears all web map padding.

Toggle the route to see the search area alone. Pass `polygons=[area]` with a `MapPolygon`
that adds `fillColor` to the line fields. Supply at least two distinct
points for a line or three for a polygon. The map closes the polygon.
Use positive widths in CSS pixels and `#rrggbb` or `#rrggbbaa` colors.
Higher `zIndex` paints later. Ties follow list order, polygons first.
Each list needs unique, nonempty IDs. Keep the ID to edit an item and
remove it from the list to hide it. Markers stay above both layers.

### Capture one window

Run `exact module install window-capture` and add `device.window-capture` to
`grants` in `app.json`. Opening the stream shows the system picker on a
Mac or a list of windows on Windows. The person chooses one window. If
that window closes, capture ends. Turning off the resource or leaving
the page also stops capture.

```contract
use WindowCaptureState, windowCapture from "local/window-capture"

component App:
  state sharing = false
  resource capture = windowCapture() when sharing as shape WindowCaptureState else empty()
  action toggle:
    sharing = !sharing
  view:
    column:
      button (sharing ? "Stop" : "Choose a window") press=toggle
      text capture.state
      text capture.reason
      text `Skipped ${capture.skipped}`
```

The stream reports `choosing`, `running`, `paused` or `ended`. A waiting frame
adds one to `skipped` if a newer frame replaces it, the window goes blank
or capture is suspended. A still picture leaves the count alone.
When capture ends, `reason` is `cancelled`, `window-closed`,
`stopped`, `invalid-selection`, `failed` or `unsupported`. Another start while
the picker or capture is open ends with `busy`.
If you [include app audio on Windows](#include-app-audio-on-windows),
the stream can also end with `audio-unavailable`.

Replace `FrameProbe` with your own `WindowFrameConsumer` in the installed
module. One worker calls `consume` serially off the UI thread. It lends
you a read-only BGRA texture. Read only the valid rectangle in pixels.
The texture follows the window after its size stays the same for 100 ms.

- On macOS, replace `FrameProbe()` in `macos/Provider.swift`. The Metal
  texture has a `validRect` and a `CMTime` capture time. During a drag
  the image can scale to fit the previous texture. `frame.keep()` retains
  the pixel buffer without a copy and returns `nil` when both slots are full.
- On Windows, replace `FrameProbe::default()` in `rust/session.rs`. See
  `rust/frame.rs` for the trait. The Direct3D 11 texture has a `valid_rect`
  and a `capture_time` in 100 ns ticks from the system performance counter.
  During a drag the image can be clipped. After a second without a frame
  the stream reports `paused`, even if the picture is simply still. The
  next frame resumes delivery. Losing the graphics device ends capture
  with `failed`. To keep a frame, take `mut frame: WindowFrame<'_>` and
  call `frame.keep()`.
  The result is `Ok(Some(kept))` after a GPU copy of the valid area,
  `Ok(None)` when both slots are full or an error if the copy fails.

  For hardware HEVC on Windows, set `default = ["hevc"]` under `[features]`
  in the installed `rust/Cargo.toml`. In `rust/session.rs`, define
  `fn receive(sample: encoder::Sample)` and replace the probe in `capture` with

  ```rust
  let mut consumer = encoder::WindowEncoder::start(&native, receive)?;
  ```

  Startup fails if the capture adapter has no hardware HEVC encoder.
  The GPU fits the valid rectangle into 1920 × 1080 with black bars and
  converts it to NV12 before `consume` returns. Both `keep()` slots stay free.
  The output worker calls `receive` with compressed `data`, codec configuration
  in `config` and the original capture `time`. To start a segment, call
  `consumer.request_key_frame()` before lending a frame and wait for
  `is_key_frame`. Return promptly from `receive`. With eight frames in flight
  the encoder drops the next frame. Each sample reports encoder drops in
  `dropped`, separate from capture's `skipped`. The worker calls `finish`
  to drain accepted frames even if capture failed. A custom Rust consumer
  returns `Result<()>` from both `consume` and `finish`. An error from either
  ends the stream with `failed`, even if the window closes at the same time.
  The encoder reports an error if the drain takes longer than five seconds.

Finish reading before `consume` returns or hold a `KeptWindowFrame` until
the GPU or encoder finishes, even across a resize or stop. Each session
can keep two frames. Releasing a kept frame frees its slot.

### Include app audio on Windows

In the installed `rust/Cargo.toml`, set `default = ["audio"]` under
`[features]`, or `default = ["audio", "hevc"]` to also use the encoder.
In `module.contract`, put
`enum WindowAudioScope = "application" | "process-tree"` above `module:`
and `read windowAudioScope() -> WindowAudioScope` under it. If the module
also targets macOS, implement `windowAudioScope()` in `macos/Provider.swift`
too. The declaration applies to both providers.

Read `windowAudioScope()` before opening the picker so you can explain
what the person will share. Windows returns `"process-tree"`. Sound can
come from any window of the selected process and from its children.
The other scope, `"application"`, covers all windows of the selected app.

The installed probe reports the first audio packet. In `rust/session.rs`,
replace `audio::probe()` with `receive_audio` and define
`fn receive_audio(sample: audio::Sample<'_>)`. A separate worker calls it
serially. Return promptly. Copy any samples you need after the call.

- `audio::Frames::Pcm(frames)` borrows stereo pairs of signed 16-bit
  samples at 48 kHz. `audio::Frames::Silence(n)` represents `n` silent pairs.
- Compare `sample.capture_time` with `frame.capture_time.Duration`. Both
  count 100 ns ticks from the system performance counter. The audio time
  is for the first pair. Resizing keeps the clock and sound continues
  when the picture is `paused`.
- `sample.discontinuity` marks a gap. The worker skips packets with
  unreliable timestamps and marks the next one. The app handles gaps,
  mixing, encoding and files.

Closing the `windowCapture` stream stops both workers. Closing the
selected window ends the stream with `window-closed`, even while audio
starts. Any error starting or capturing [process tree audio](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
ends the stream with `audio-unavailable`. A quiet source is valid. The
worker never opens a system-wide loopback stream or a microphone.

### Encode the window on macOS

Rename `macos/Encoder.swift.in` to `macos/Encoder.swift` in the installed
module. Leaving the file as installed keeps the encoder out of the app.
The encoder expects Rec. 709 pixels. In `macos/Provider.swift`, set
`options.colorSpaceName = CGColorSpace.itur_709` in `WindowSize.configuration`
so ScreenCaptureKit converts the display colors even on a Display P3 screen.

Supply two functions for the recording. `receive(_ sample: WindowEncoder.Sample)`
runs off the main actor. `finish(_ error: Error?)` closes the segment after
the last sample or handles a failure. In `windowCapture`, replace the lines
from `let frames =` up to, but excluding, `capture.choose()` with this code.

```swift
let encoder: WindowEncoder
do {
  encoder = try WindowEncoder(output: receive)
} catch {
  reader.yield(.init(state: "ended", reason: "failed", skipped: 0))
  reader.finish()
  return
}
let frames = WindowFrames(device: device, consumer: encoder, reader: reader)
let capture = WindowSession(picker: picker, frames: frames)
session = capture
reader.onTermination = { [weak capture, weak frames, worker = frames.output] _ in
  frames?.end("stopped")
  Task { @MainActor in capture?.stop() }
  Task {
    do {
      try await encoder.stop(after: worker)
      finish(nil)
    } catch {
      finish(error)
    }
  }
}
```

`WindowEncoder` throws at startup if hardware HEVC is unavailable.
It fits each frame's `validRect` into 1920 × 1080
with black bars and converts to NV12 before `consume` returns, leaving
both `keep()` slots available to the app.

Each sample carries the compressed `buffer`, capture `time` and codec
configuration in `format`. To start a segment, call
`encoder.requestKeyFrame()` and wait for a sample marked `isKeyFrame`.
The encoder calls `receive` on a serial queue. A frame stays in flight
until `receive` returns. With eight in flight, the encoder drops the next
frame. A sample's `dropped` counts all encoder drops when VideoToolbox
emits that sample. This can include a later frame. Capture reports
`skipped` separately.

`stop(after:)` runs behind the capture worker's last submission. It waits
for pending samples to reach `receive` and releases the encoder's buffers.
Let `receive` return before waiting for `finish`.

### Include app audio on macOS

The installed module captures video only. To include sound, rename
`macos/Audio.swift.in` to `macos/Audio.swift`. You can use it with or
without the HEVC encoder.

In `module.contract`, put
`enum WindowAudioScope = "application" | "process-tree"` above `module:`
and `read windowAudioScope() -> WindowAudioScope` under it. Read
`windowAudioScope()` before opening the picker so you can tell the person
recording what they will share. Native code can read `WindowAudio.scope`.

The Mac example returns [`"application"`](https://developer.apple.com/videos/play/wwdc2022/10155/).
The other choice describes [process loopback on Windows](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/).
Here is a page that shows the scope without starting capture.

```contract
use WindowAudioScope, windowAudioScope from "local/window-capture"

component App:
  resource scope = windowAudioScope() as shape WindowAudioScope
  view:
    text (match scope {
      case Ok(value) => match value {
        case "application" => "Audio from all windows of the selected app",
        case "process-tree" => "Audio from the selected process and its children"
      },
      case Pending => "Checking audio",
      case Failed(error) => "Audio unavailable"
    })
```

In `macos/Provider.swift`, define
`func receiveAudio(_ sample: WindowAudio.Sample)` at file scope.
Read the original `sample.buffer` on the audio queue and return promptly.
Compare `sample.captureTime` with `WindowFrame.captureTime` using `CMTime`.
Both timestamps come from the same stream but can have different timescales.
Resizing keeps the same clock. Audio continues while video reports `paused`.

Make these edits in the same file.

- Set `options.capturesAudio = true` in `WindowSize.configuration` so
  every resize keeps audio on.
- In `WindowSession`, add this property.

```swift
private(set) lazy var audio = WindowAudio(active: { [frames] in !frames.ended }, receive: receiveAudio)
```

- Before `try await stream.startCapture()`, attach the audio output.

```swift
guard audio.attach(to: stream, filter: filter) else { return stop("audio-unavailable") }
```

- In `reason(for:)`, after reading `code`, handle a failure to start audio.

```swift
if code == .failedToStartAudioCapture { return "audio-unavailable" }
```

If you write HEVC and audio to the same file, add
`audio = capture.audio.delivery` to the capture list of
`reader.onTermination`. Replace `finish(nil)` with
`audio.async { finish(nil) }` and `finish(error)` with
`audio.async { finish(error) }`. The encoder waits for `receive` to return.
Queuing `finish` behind `receiveAudio` lets the last audio callback return
before you close the file, even if the encoder fails. Return from both
callbacks before waiting for `finish`.

Watch the existing `windowCapture` stream for both outputs. They start
and stop together. If the selected window has no app or the stream cannot
attach or start its audio output, capture ends with `audio-unavailable`.
It never switches to system-wide sound or the microphone. A quiet app can
produce silence. Your app handles gaps, mixing, encoding and files.

### Move the window and hold its shape

A video app docks its window in a corner, expands it to read a page and
puts it back. Run `exact module install desktop-window` for macOS and
Windows. This page expands the window and keeps the frame it had before. If
the app quits while expanded, the next launch puts the window back:

```contract
use { WindowBounds, getWindowBounds, setAspectRatio, setBounds } from "local/desktop-window"

component App:
  state small = none persist
  mutation bounds as shape WindowBounds then place
  mutation moved as shape bool
  mutation held as shape bool
  action expand:
    send bounds = getWindowBounds()
  action place:
    match bounds:
      some(b):
        if small.isNone():
          small = some(b)
        send moved = setBounds(x=b.availLeft, y=b.availTop, width=b.availWidth, height=b.availHeight, animate=true)
      none:
  action restore:
    match small:
      some(s):
        send moved = setBounds(x=s.screenX, y=s.screenY, width=s.outerWidth, height=s.outerHeight, animate=false)
      none:
    small = none
  action hold:
    send held = setAspectRatio(ratio=16 / 9)
  task launch mount:
    after(1ms, restore)
  view:
    row(gap=8):
      button "Expand" press=expand
      button "Restore" press=restore
      button "Hold 16:9" press=hold
```

- `getWindowBounds()` answers the frame of the window as `screenX`,
  `screenY`, `outerWidth` and `outerHeight`. `availLeft`, `availTop`,
  `availWidth` and `availHeight` are the part of its display that the menu
  bar and the Dock, or the taskbar, leave free. All are CSS pixels from the
  top left of the primary display. On a display to the left of it or above it
  they are negative.
- `setBounds(…)` moves and resizes in one step. macOS puts a window on
  whole pixels. With `animate=true` the page lays out at each step. The move
  is immediate if the person has
  [Reduce Motion](https://support.apple.com/guide/mac-help/mchlc03f57a1/mac)
  on, or the
  [animation effects](https://support.microsoft.com/en-us/accessibility/windows/make-it-easier-to-focus-on-tasks)
  of Windows off. The answer is `false` in full screen, while the person drags
  an edge, and if a newer call or the person's hand ended the move early.
- `setAspectRatio(ratio=16 / 9)` resizes the page at once and keeps its
  width at 16 to 9 of its height while the person drags an edge. `ratio=0`
  lets go. The answer is `false` in full screen, while the person drags an
  edge, and if the display has no room for the shape. A later `setBounds` can
  give the window another shape until the person drags again.

The calls need no press, so an action that runs after a reply can use them.
A window stays where a person can reach it: if a frame would take its title
bar off every display, it moves to the nearest place where the title bar
shows. On a Mac the calls never bring the window to the front, and a window
without a title bar keeps 40 pixels in reach.

By default, Exact opens the main window in the middle of a Mac's display, so
keep the frame in the app if it should return, as this page does.

On Windows:

- The build needs the tools that
  [an app's own module](https://exact.expo.dev/docs/platforms/windows#call-win32)
  needs.
- The answers are also `false` for a minimized window and for an overlay.
- `setBounds` and `setAspectRatio` take a maximized window back to normal and
  answer `true`. If the display has no room for the shape, the window stays
  maximized and `setAspectRatio` answers `false`.
- Displays can have different scales. The CSS pixels of each display start at
  its own top left corner, so there can be numbers between two displays that
  belong to neither. Count from `availLeft` and `availTop`, as this page does.
- `setAspectRatio` answers `false` for a ratio below 0.1 or above 10.

On Linux `exact check linux` refuses the module, since Wayland does not let
an app place its window.

## Read a heart rate strap

Let the person choose a strap advertising the Heart Rate service (`180D`).
Keep its Heart Rate Measurement characteristic (`2A37`) open while recording.
The phone must be in the foreground. Use a standalone iOS or Android app
without collections.

Put the following in `app.json`. Use this package only if your app never derives
location from scans. On Android 12 and later the scan permission declares
[`neverForLocation`](https://developer.android.com/develop/connectivity/bluetooth/bt-permissions#assert-never-for-location),
which can filter out some beacons. If `host.android.minSdkVersion` is 31 or
higher, omit the `ACCESS_FINE_LOCATION` entry below. Android 10 and 11 need
both location permission and the system Location switch for discovery.
If `scan` fails with `LocationDisabled`, turn on Location in Settings and
scan again.

```json
{
  "app": {"id":"dev.exact.strap","name":"Strap"},
  "packages": ["@exact/bluetooth"],
  "grants": ["device.bluetooth"],
  "apple": {"launchLink":false,"permissions":{"NSBluetoothAlwaysUsageDescription":"Connect to the heart rate strap you choose."}},
  "permissions": {
    "android.permission.BLUETOOTH_SCAN": "Find nearby heart rate straps.",
    "android.permission.BLUETOOTH_CONNECT": "Read your chosen strap.",
    "android.permission.ACCESS_FINE_LOCATION": "Android 10 and 11 require location access to find nearby straps."
  }
}
```

In `app.contract`, ask for permission from a press. The radio reports `on`,
`off`, `unauthorized` or `unsupported`. The scan shows up to 128 matching
devices with a session ID, name (possibly empty) and signal strength in dBm.
The ID of a device you have connected to stays valid for the session.
Selecting a strap stops the scan. Stop releases the reader.

```contract
use state as bluetoothState, requestBluetooth, scan, notifications, BluetoothState, ScanResult, Packet from "@exact/bluetooth"

component App:
  resource radio = bluetoothState() as shape BluetoothState
  mutation access as shape bool
  state chosen = ""
  state looking = false
  state last = ""
  derive granted = match access { case some(ok) => ok, case none => false }
  resource nearby = scan(services=["180D"]) when looking && granted && radio.status == "on" as shape ScanResult else empty()
  resource packet = notifications(device=chosen, service="180D", characteristic="2A37") when chosen != "" as shape Packet else empty()
  task collect when current(packet) key=packet.sequence:
    change(record)
  action record:
    last = packet.value
  action search:
    send access = requestBluetooth()
    looking = true
  action pick(id: string):
    looking = false
    chosen = id
    last = ""
  action leave:
    looking = false
    chosen = ""
  view:
    scroll width="100%" height="100%":
      text radio.status
      button "Find a strap" press=search testId="find"
      for strap in nearby.devices key=strap.id:
        button `${strap.name} ${strap.rssi}` press=pick(strap.id) testId=strap.id
      text last testId="last"
      text (failed(packet) ? "Disconnected" : current(packet) ? "Receiving" : "Waiting") testId="status"
      button "Stop" press=leave testId="stop"
```

Each subscription starts at sequence 1. Two successive `0048` packets are
two readings. Key the task by sequence and save each packet in `record` with
the video time. The example displays just the last packet. Values are
hexadecimal in wire order. For a strap reporting an 8-bit heart rate with no
extra fields, `0048` means 72 beats per minute.

Read the cause with
`match failure(packet) { case some(e) => e.code, case none => "" }`.
On `Disconnected`, reconnect by choosing the strap again. On
`PermissionDenied`, check the app's Bluetooth access. On `OverflowError`,
discard an incomplete batch and request it again. Each reader can hold 32
pending notifications. Readers of the same characteristic share a radio
subscription.

For stored readings, use the service and control UUIDs and command bytes
from the device manual. Both short UUIDs and full UUIDs with hyphens work.
Import `write` too. Declare `mutation acknowledged as shape bool` and send
the command from an action, for example:

```contract
  action history(serviceId: string, control: string, command: string):
    send acknowledged = write(device=chosen, service=serviceId, characteristic=control, value=command)
```

Write one to 512 bytes as pairs of hex digits. The device can impose a
smaller limit. Writes on a connection run one at a time. A successful answer
means the peripheral acknowledged the write. The readings arrive separately
on its notification characteristic. A disconnect fails pending writes.
A command still pending after ten seconds fails with `Timeout` and closes
that connection.

## Show Apple Watch heart rate on iPhone

Start and stop a workout on Apple Watch. While both apps are active, an open
iPhone page can show the same reading, for example beside a camera preview.
The watch runs the workout on its own if the phone leaves.

From your app directory, install both providers.

```sh
exact module install watch-workout
exact module install watch-pulse
```

Keep the two `local/` packages the commands add to `app.json`. Merge these
settings into the same file.

```json
{
  "watch": { "source": "watch.contract", "component": "Workout" },
  "grants": ["device.health-read", "device.workout-processing"],
  "apple": {
    "permissions": {
      "NSHealthShareUsageDescription": "Show your heart rate on the watch and paired iPhone during a workout."
    }
  }
}
```

Only the watch needs HealthKit and the workout background mode. Leave out
`watch.sync`. The two features each need the single WatchConnectivity
delegate. The live providers use [immediate messages](https://developer.apple.com/documentation/watchconnectivity/wcsession)
and keep only the latest reading in memory. They never queue readings for
offline delivery.

Put the controls in `watch.contract`. Start requests permission to read heart
rate and begins a [HealthKit workout](https://developer.apple.com/documentation/healthkit/running-workout-sessions)
of type `other`. Stop cancels a pending start or ends the session without
saving a workout. If the permission sheet is still open, another Start uses
the same sheet. To change the activity type, edit
`modules/watch-workout/watchos/Workout.swift`.

```contract
use startWorkout, stopWorkout, workoutPulse, PulseReading from "local/watch-workout"

component Workout:
  resource pulse = workoutPulse() as shape PulseReading
  action start:
    startWorkout()
  action stop:
    stopWorkout()
  view:
    column padding=6 gap=16:
      if pulse.state == "live":
        text `${pulse.bpm} bpm`
      elif pulse.state == "stale":
        text `Last ${pulse.bpm}, ${pulse.ageSeconds} s ago`
      else:
        text pulse.state
      if pulse.state == "idle" || pulse.state == "stopped" || pulse.state == "failed":
        button "Start" press=start
      else:
        button "Stop" press=stop
```

In `app.contract`, open the stream while the page is visible. For an app with
several routes, include the condition that shows the camera in the same
`when`. Hiding the page releases the subscription. The phone never starts a
workout or asks for HealthKit access.

```contract
use watchPulse, PulseReading from "local/watch-pulse"

type Page = { visibilityState: string }

component App:
  resource page = exactPage() as shape Page
  resource pulse = watchPulse() when page.visibilityState == "visible" as shape PulseReading else empty()
  action reconnect:
    refresh pulse
  view:
    column padding=24 gap=12:
      if current(pulse):
        if pulse.state == "live":
          text `${pulse.bpm} bpm`
        elif pulse.state == "stale":
          text `Last ${pulse.bpm} bpm, ${pulse.ageSeconds} s ago`
        else:
          text pulse.state
        if pulse.state == "disconnected" || pulse.state == "stopped" || pulse.state == "failed":
          button "Reconnect" press=reconnect
```

Run `exact check ios --strict` and
[build and install both apps](https://exact.expo.dev/docs/reference/app-json/system-integration#an-apple-watch-app).
Use a standalone iPhone app and its paired companion on an arm64 watch running
watchOS 26 or later. Simulators can run the views. Check authorization and
sensor readings on a physical pair with HealthKit in the watch profile.

1. Open both apps and tap Start on the watch. Allow heart rate access. The
   watch shows `waiting` until HealthKit supplies a sample. If it stays there,
   check heart rate access in Health. The app cannot tell a denied read from
   an empty result.
2. Check that both show the latest beats per minute. A sample replaces the
   last one only if its measurement time is later. Age in whole seconds
   starts at measurement on the watch. At 10 seconds the state becomes
   `stale` even if no new sample arrives. Show the age beside that last value.
3. Lower your wrist or move out of reach. The phone clears the number and
   ends the stream with `disconnected` when it loses contact or goes 12
   seconds without a reply. The 12 seconds start when the page opens the
   stream and restart with each reply. Bring both apps back to the foreground
   and tap Reconnect to read the current workout.
4. Tap Stop on the watch. The connected phone clears the number and ends
   with `stopped`. A workout error ends it with `failed`. To try again, start
   on the watch and tap Reconnect on the phone.

## Run a command-line tool

Run `exact module install process` for a Mac or Linux app. In the `grants` of
`app.json`, name the programs that the app may start, as in
`"process.run git node"`. A name there matches the same name in a call, and an
absolute path matches that path. Spaces separate the names, so a path with a
space in it cannot be named. This page lists the changed files of a folder
and shows the output of a build while it runs:

```contract
use run, start, ProcessResult, ProcessLine from "local/process"

component App:
  state folder = "/srv/site"
  state building = false
  state lines: ProcessLine[] = []
  mutation listed as shape ProcessResult
  resource line = start(command="node", args=["build.mjs"], cwd=folder, env="login") when building as shape ProcessLine else empty()
  derive ended = current(line) && line.stream == "exit"
  task follow when building && current(line) key=line.number:
    change(show)
  action show:
    lines = lines.slice(-199).concat([line])
  action list:
    send listed = run(command="git", args=["status", "--short"], cwd=folder)
  action build:
    lines = []
    if building:
      refresh line
    building = true
  action stop:
    building = false
  view:
    column:
      button "Changed files" press=list
      match listed:
        case some(result):
          text (result.code == 0 ? result.stdout : result.stderr)
        case none:
          text (failed(listed) ? "git did not run" : "")
      if building && !ended:
        button "Stop" press=stop
      else:
        button "Build" press=build
      for entry in lines key=entry.number:
        text (entry.stream == "exit" ? `Ended with ${entry.text}` : entry.text)
```

`run` answers once, when the program has ended. `start` streams the lines while
the program goes on. Both can run alongside other commands on macOS and Linux.

| Argument | Value |
| --- | --- |
| `command` | The name or absolute path of a program. No shell reads it, so `git status` is not a name. |
| `args` | A list of texts. The program gets each one as it is. |
| `cwd` | The absolute path of the folder to run in. Without it, the program runs in the home folder. |
| `env` | `"minimal"` or `"login"`. Without it, `"minimal"`. |
| `input` | For `start` alone: a name of your choice for the program's standard input, so that the page can write to it. Without it, the input is empty. |

`"minimal"` passes on `HOME`, `USER`, `LANG` and `TMPDIR`, with the system's own
folders in `PATH`. A tool that the person installed under the home folder is
often not on that `PATH`. `"login"` asks the person's `$SHELL` for its
environment, once in each session. The module's other calls wait for that answer.
If the shell does not give one within five seconds, the program gets the minimal
environment.

| Result | Value |
| --- | --- |
| `run`: `code`, `stdout`, `stderr` | The exit code and both outputs, which can each hold 1 MiB. The call fails with `TooLarge` if there is more. |
| `run`: `env` | The environment that the program got, `"minimal"` or `"login"`. |
| `start`: `stream` | `"stdout"` or `"stderr"` for a line of output. The last value has `"exit"`, with the exit code in `text`. The first has `"env"`, with `"minimal"` in `text`, if you asked for `"login"` and the shell did not answer. |
| `start`: `text` | The line without its end. A line of more than 64 KiB arrives in parts. |
| `start`: `number` | 1 for the first value, then 2 and so on. Two equal lines differ in it, so use it as a `key`. |

A program that a signal ended has the exit code 128 plus the number of the
signal. When the page takes lines more slowly than the program writes them, the
program waits.

The program and everything that it started get `SIGTERM` when its resource
closes, its call is cancelled or the app ends, even in a crash. After two
seconds, those that still run get `SIGKILL`. A program that moved to a process
group of its own goes on.

For `local/process`, `exact check macos` and `exact check linux` refuse a
`command` in quotes that the grant does not name. A computed name outside
the grant fails when the call runs. Granting a program that runs others, such
as `sh`, `env` or `node`, grants those too.

To write to a program that runs, give `start` an `input` and send texts to that
name. This page keeps the calculator `bc` open, with `"process.run bc"` in
`grants`:

```contract
use start, writeInput, closeInput, ProcessLine from "local/process"

component App:
  state sum = "6 * 7"
  mutation written as shape bool parallel
  resource line = start(command="bc", args=[], input="sums") as shape ProcessLine
  action type(text: string):
    sum = text
  action ask:
    send written = writeInput(command="bc", input="sums", text=sum + "\n")
  action finish:
    closeInput(command="bc", input="sums")
  view:
    column:
      input value=sum input=type aria-label="Sum"
      button "Work out" press=ask
      button "Finish" press=finish
      if current(line):
        text (line.stream == "exit" ? `Ended with ${line.text}` : line.text)
      if failed(written):
        text "bc did not take the sum"
```

`writeInput` passes the text on as it is, so end a line with `\n`. It answers
`true` once the program's pipe has taken the whole text, and waits while the
program does not read. `closeInput` ends the input, as Ctrl+D does in a terminal.
Both take the `command` of the `start` that they belong to, because the grant is
compared with every call. They take effect in the order in which the page sends
them. A full pipe delays writes and closes for that input alone. You can
still start another command and write to it.

`writeInput` fails if no `start` gave the program an input of that name, if the
input has ended, or if the program has. When a write finds that the program
closed its input, waiting writes fail and new writes and closes fail at once.
Closing the resource or cancelling a write frees a blocked writer. The program
may already have read part of the text. Two programs that run at the same time
need two names. A mutation with `parallel`, as above, lets each write finish
when the page sends the next one.

The program has no terminal, and some programs then hold their output back until
they end. On macOS, use direct distribution. With `--profile app-store`,
both `exact check macos` and `exact build macos` refuse `process.run`
because the sandbox restricts child programs. Other hosts refuse
the module by name.

## Highlight the spoken text

Run `exact module install speech-synthesis`. Start speech from a button
and pass the language of the text as a BCP 47 tag. By default a call replaces
all speech, even while the voice loads. The `speech` module
is for microphone input.

```contract
use speak, cancelSpeech, speechSynthesisState, SpeechUtteranceInfo, SpeechSynthesisState from "local/speech-synthesis"

component Reader:
  resource word = speechSynthesisState() as shape SpeechSynthesisState
  mutation reading as shape SpeechUtteranceInfo
  action tea:
    send reading = speak(text="🍵を飲む", lang="ja-JP")
  action stop:
    cancelSpeech()
  view:
    column:
      button "Read" press=tea
      button "Stop" press=stop
      if word.charLength > 0:
        text `Start ${word.charIndex}, length ${word.charLength}`
```

On iOS, pass `audioSession="ambient"` for autoplay that respects silent
mode. Use `audioSession="voicePrompt"` for a Listen button that plays
even in silent mode. To keep the app's usual settings, omit `audioSession`
in Contract or pass `audioSession: null` in TypeScript. Do this on every
call outside iOS. On those hosts, `exact check` refuses either policy in
Contract and literal policies in TypeScript. If TypeScript computes the
policy at runtime, the provider rejects it with `invalidArgument`.

```contract
use speak, SpeechUtteranceInfo from "local/speech-synthesis"

component Card:
  state word = "tea"
  mutation reading as shape SpeechUtteranceInfo
  action show(next: string):
    word = next
    send reading = speak(text=next, lang="en-US", audioSession="ambient")
  action listen:
    send reading = speak(text=word, lang="en-US", audioSession="voicePrompt")
  view:
    column:
      text word
      button "New card" press=show("coffee")
      button "Listen" press=listen
      text (match failure(reading) {
        case some(error) => error.code == "busy" ? "" : "Speech unavailable",
        case none => ""
      })
```

Listen stops autoplay and releases its hold before starting the prompt.
When speech ends, the last hold restores the previous category, mode and
options. If an Exact recorder holds the session, `speak` fails with
`busy` and leaves the recorder running. The example skips that word.
Speech that was playing without a hold keeps playing.

To prepare the next sentence while the first plays, call
`enqueueSpeech(text="本を読む", lang="ja-JP")` or pass `queue=true` to `speak`. Each call returns a
fresh `id`. Match `word.utterance` to that ID to highlight the sentence
when the voice starts it, even if the voice gives no word ranges. The
previous mark stays until the next sentence starts or the queue empties.
A dictionary pronunciation can replace the queue by omitting `queue`.

For Stop All, call `cancelSpeech()`. For cleanup when leaving a card,
save the ID returned by `speak` and call `cancelSpeech(id=cardId)`.
The provider stops the whole queue only if that utterance is speaking
or paused. A late cleanup leaves the next card alone.

On iOS, macOS and the web, call `pauseSpeech(id=word.utterance)` and
`resumeSpeech(id=word.utterance)`. On Apple, true means the host accepted
the request. On the web, true means the browser reported an immediate
change in pause state. A browser may report the change later.
Switch the button when `word.paused` changes. The highlight
stays in place and queued sentences wait. Use `speak` to skip ahead.
Both calls return false for an old ID and on Android, where the engine
cannot resume at the playback position.

Use `word.charIndex` and `word.charLength` to paint a
highlight over the original string without moving the selection. Both
count UTF-16 code units. In `🍵を飲む`, start 2 and length 1 select `を`.

Clear the word highlight when the length is zero. An empty ID means
no sentence is highlighted. The voice chooses the boundaries. Some browsers and
Android engines speak without reporting a usable range. On the web,
canceling this module’s pending speech clears the window’s speech
queue. Calling `cancelSpeech()` while the module is idle leaves the
queue alone.

Save the `voiceURI` and check it against `speechSynthesisVoices()` before
each sentence. The list may be empty while voices load. On iOS 17 and
macOS 14 or later and on the web, it refreshes when voices change. On
Android, iOS 16 and macOS 13 it refreshes on return to the app.
Each entry includes the voice name, language, quality
(`default`, `enhanced` or `premium`), whether it runs locally
(`localService`) and whether it is the system default (`default`).
A host without a quality tier reports `default`.

Pass `voice=""` or omit it to use the language default. If a selected
voice disappears before the call, check `Failure.code` for `invalidArgument`.
The reader below explicitly chooses the Japanese default while the saved
voice is missing. It keeps the saved ID for the next time the voice is
available.

```contract
use speak, enqueueSpeech, pauseSpeech, resumeSpeech, speechSynthesisState, speechSynthesisVoices, SpeechUtteranceInfo, SpeechSynthesisState, SpeechSynthesisVoice from "local/speech-synthesis"

component Reader:
  state saved = "" persist
  resource word = speechSynthesisState() as shape SpeechSynthesisState
  resource installed = speechSynthesisVoices() as shape SpeechSynthesisVoice[]
  derive japanese = installed.slice(0, 500).filter(v => v.lang == "ja-JP")
  derive missing = saved != "" && japanese.filter(v => v.voiceURI == saved).length == 0
  mutation first as shape SpeechUtteranceInfo
  mutation second as shape SpeechUtteranceInfo
  mutation held as shape bool
  mutation going as shape bool
  action read:
    send first = speak(text="お茶を飲む。", lang="ja-JP", voice=(missing ? "" : saved))
    send second = enqueueSpeech(text="本を読む。", lang="ja-JP", voice=(missing ? "" : saved))
  action hold:
    send held = pauseSpeech(id=word.utterance)
  action go:
    send going = resumeSpeech(id=word.utterance)
  action choose(id: string):
    saved = id
  view:
    column:
      button "Read" press=read
      if word.paused:
        button "Play" press=go
      else:
        button "Pause" press=hold
      if missing:
        text "Your saved voice is not installed. Reading with the default Japanese voice."
      for v in japanese key=v.voiceURI:
        button v.name press=choose(v.voiceURI)
```

### Read an article sentence by sentence

Pass the ID from `speak` to `speechSynthesisEnd`. It answers once that
utterance has ended, also when the voice gave no ranges or the utterance
was too short for the stream to show it. This article goes on only after
a finished sentence. Pressing a button again starts it over.

The end of a replaced sentence can still arrive after that press. So
`advance` compares its ID with the one in `reading`. While the new
`speak` is pending or after it fails, `reading is Ok` is false.

```contract
use speak, speechSynthesisEnd, SpeechUtteranceInfo, SpeechSynthesisEnd from "local/speech-synthesis"

component Article:
  state sentences = ["明日は雨です。", "傘を持って行きましょう。"]
  state line = 0
  state pace = 1
  mutation reading as shape SpeechUtteranceInfo then started
  mutation ended as shape SpeechSynthesisEnd parallel then advance
  action read(at: number, rate: number):
    match sentences.at(at):
      case some(sentence):
        line = at
        pace = rate
        send reading = speak(text=sentence, lang="ja-JP", rate=rate)
      case none:
        line = 0
  action started(info: SpeechUtteranceInfo):
    send ended = speechSynthesisEnd(utterance=info.id)
  action advance(end: SpeechSynthesisEnd):
    if reading is Ok && reading?.id == some(end.utterance) && end.error == none:
      read(line + 1, pace)
  view:
    column:
      button "Listen" press=read(0, 1)
      button "Listen slowly" press=read(0, 0.6)
      text `Sentence ${line + 1}`
```

`error` is `none` for a finished utterance. Otherwise it is an error code
of the [Web Speech API](https://webaudio.github.io/web-speech-api/#speechsynthesiserrorevent-attributes):

| `error` | How the utterance ended |
| --- | --- |
| `"canceled"` | Stopped or replaced before the voice began |
| `"interrupted"` | Stopped or replaced while it was spoken |
| `"audio-busy"`, `"audio-hardware"` | On iOS a queued change of session met a conflicting hold or failed to activate |
| `"synthesis-failed"`, `"network"` or another code | The voice failed. iOS and macOS do not report this. |

If a voice cannot start, `speak` itself fails and there is no ID. Ask for
an utterance while it is one of the last 32. An older or unknown ID fails.

`rate` changes the speed of one utterance, from 0.1 to 10. At 1, or
without `rate`, the voice speaks at its normal speed. At 0.6 it speaks
more slowly, and the ranges still count in the same text. The next call
starts from the normal speed again. A voice can have limits of its own:
on iOS and macOS the slowest is about half the normal speed and the
fastest about four times.

If your installed `speak` lacks `audioSession`, save any local edits,
remove `local/speech-synthesis` from `packages`, move the
`modules/speech-synthesis` directory aside and run
`exact module install speech-synthesis` again.

## Put readings above a sentence

Run `exact module install reading-text` for a sentence with furigana or
pinyin in a standalone iOS or macOS app or on the scripted web. Each
reading stays above its run as the sentence wraps. The view uses
[Core Text ruby annotations](https://developer.apple.com/documentation/coretext/ctrubyannotation)
on Apple platforms and [`ruby`](https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-ruby-element)
in a browser. Select and copy across runs to get just the base text.

```contract
use { reading-text, ReadingRun, ReadingSpan } from "local/reading-text"

component App:
  state shown: string[] = []
  state picked = "Tap 東 or 京"
  derive sentence = [
    ReadingRun(id="tomorrow", base="明日", reading=some("あした"), spans=[]),
    ReadingRun(id="topic", base="は", reading=none, spans=[]),
    ReadingRun(id="tokyo", base="東京", reading=some("とうきょう"), spans=[
      ReadingSpan(id="east", start=0, end=1),
      ReadingSpan(id="capital", start=1, end=2),
    ]),
    ReadingRun(id="rest", base="に行きます。", reading=none, spans=[]),
  ]
  action reveal:
    shown = ["tomorrow", "tokyo"]
  action openPart(id: string):
    picked = id
  view:
    column:
      reading-text runs=sentence revealed=shown highlighted=[picked] scale=0.45 activated=openPart width="100%" min-height=1
      button "Show readings" press=reveal
      text picked
```

- `revealed` lists the IDs of the runs whose reading is visible. A hidden
  reading keeps its space, so the lines, the selection and the scroll
  position stay in place when it appears. Assistive technology does not
  read it.
- `highlighted` lists the IDs of runs or spans to highlight, as in
  `highlighted=["capital"]`. The highlight covers the base and not its
  reading. A run and one of its spans can both be highlighted, and an ID
  that no run or span has does nothing. The lines, the selection and the
  scroll position stay in place. Assistive technology hears no change, so
  also say in text what a highlight means.
- For `highlightColor`, use a CSS hex color or two of them in
  `light-dark(#ffe08a, #6b5200)`. The web also takes other CSS colors.
  The default is the view's accent color at a quarter of its strength.
- Set `lang`, `font-family`, `font-size` and `color` directly on the view.
  List installed families in order, separated by commas. Empty entries
  are skipped. Use names such as `Hiragino Sans`. Generic families such as
  `serif` are refused. Apple uses the first installed face for the whole
  text, or the system font at the requested size if none is available.
  The web uses the browser’s font fallback list. Use a positive decimal
  size such as `21px` or `-exact-scaled(21px, -exact-headline)`. The latter
  follows the headline size curve on iOS and stays at 21 on macOS and
  the web. For `color`, use `-exact-label`, `-exact-secondary-label`, a hex
  color or two hex colors in `light-dark()`. With no overrides, Apple uses
  the body font and label color.
- `scale` is the size of a reading relative to its base, above 0 and up
  to 1. The default is 0.5.
- `spans` marks the parts of a base that a person can press. `start` and
  `end` count UTF-16 code units from the start of the base. A span covers
  whole characters and overlaps no other. A click or tap sends its ID to
  `activated`. On the web, Enter and Space do too. A drag selects text and
  sends nothing. On iOS and macOS, a double tap or double click selects
  a word. Selecting text or dismissing a selection sends no action.
  With VoiceOver, focus the sentence and choose a span from Actions.
  Each action gives the span’s text and its position among all spans.
  For 東京に東京 with a span on each 東 and 京, choose 京 4 to send the
  second 京’s ID to `activated`.

Keep each character in one run, including any combining marks.
Split a word where its reading ends. For 食べる, put 食 with the reading
た in one run and べる in the next. A valid change to `runs` replaces the
text and clears the selection. A rejected change leaves both intact.

For a vocabulary row, set `singleLine=true`. The label drops whole annotated
bases at the ellipsis and shows them again when the row widens. It has no
selection or span actions. Give the button the full expression as its
accessible name. Let the label shrink so the count keeps its space.

```contract
button press=visit aria-label="東京駅から新宿駅まで" appearance="none" width="100%" height="3.5rem":
  row width="100%" gap=8 pointer-events="none":
    reading-text lang="ja" font-family="Hiragino Sans" font-size="-exact-scaled(21px, -exact-headline)" color="-exact-secondary-label" runs=route revealed=["tokyo", "shinjuku"] singleLine=true flex=1 min-width=0 min-height=1
    text "12"
```

The [example](schema/src/local/install/reading-text/sentence.contract)
defines `route` and `visit`. On the other hosts `exact check` refuses
the view. Show the sentence in a `text` there.

To edit the sentence in a standalone iOS or macOS app, run
`exact module install reading-editor`. Give each reading the start
and exclusive end of its base in UTF-16 code units from the start of
the sentence. Keep the ranges in order, with no overlap.

```contract
use reading-editor from "local/reading-editor"
use ReadingDocument, Reading from "local/reading-editor"

component Editor:
  state doc = ReadingDocument(text="🌱生の声を生かす", readings=[
    Reading(start=2, end=3, reading="なま"),
    Reading(start=6, end=7, reading="い"),
  ], revision=0)
  action edit(value: ReadingDocument):
    doc = value
  view:
    reading-editor(id="sentence", document=doc, changed=edit, width="100%", height=180)
```

Insert 今 before the first 生. The readings move to `[3,4)` and `[7,8)`.
Replacing the second 生 with 活 removes only い. Replacing `[3,8)` with
生の声を活 removes both readings, even though the final text is the same.
Undo restores the text and both readings together. The editor sends
one document when conversion ends.

For a form, set `returnKey="next"` and leave out the height. The editor
grows and shrinks with the text, including the space above each line for
readings. The form scrolls as a whole. Replace the `view` above with
these declarations and the new `view`.

```contract
  state meaning = ""
  action advance(value: ReadingDocument):
    doc = value
    focus("meaning")
  view:
    scroll height="100%":
      column gap=12 padding=16:
        reading-editor(id="sentence", document=doc, changed=edit, width="100%", returnKey="next", submitted=advance)
        input id="meaning" bind=meaning placeholder="Meaning" aria-label="Meaning"
```

During conversion, Return commits the candidate and leaves focus in the
editor. With the caret in the editor, the next Return sends the
committed document to `submitted`. With text selected, Return deletes
the selection without submitting. Pasting drops line breaks.
With the default `returnKey="newline"`, Return inserts a line break
and the editor scrolls within its height.

To correct an existing reading, save its range and the document revision
when the prompt opens. Send those values with the new reading. For example,
after inserting 今, the second 生 spans UTF-16 offsets 7 through 8 (exclusive).

```contract
  action correct(savedRevision: number, value: string):
    reading-editor.correctReading(target="sentence", revision=savedRevision, start=7, end=8, reading=value)
```

The editor sends one `changed` document. Undo restores the old reading
before it undoes the insertion. The editor ignores corrections during
conversion, for an older revision, or without an exact range match.
An empty or unchanged reading also leaves history alone.

Store the document you receive, including its revision. To replace it
from the app, use a higher integer revision. The editor applies that
replacement after conversion and clears its undo history. If the user
chooses Undo during conversion, the editor discards the draft and any
queued replacement, then undoes the last committed edit.

## Select text in a photo

Run `exact module install live-text` in the app directory. Give the view a
photo in the app’s data, cache or temporary directory.

```contract
use live-text from "local/live-text"

component App:
  view:
    live-text(src="app:/data/page.jpg", width="100%", height=360)
```

The view fits the whole photo inside its bounds. Where Live Text is
available, select a word to use system actions such as Copy or Look Up.
The selection stays on the device. On unsupported hardware the photo
still appears. Use a different path for each page. A change of `src`
clears the selection and cancels pending analysis. An unreadable file or
one larger than 32 MiB leaves the view empty. The longest decoded edge
is at most 4096 pixels.

## Port a label scanner

Run `exact module install scanner`. If your old app passed a label photo
to a server, keep the existing image picker and pass its encoded JPEG
or PNG bytes to the new source instead. The scanner uses Apple Vision
on the device. It never asks for camera access. Capture needs its own
permission.

```ts
import { readBarcodes, recognizeText } from "local/scanner";

export async function label(image: Uint8Array): Promise<string> {
  const values = await readBarcodes({ image });
  if (values.length > 0) return values[0];
  return (await recognizeText({ image })).join(" ");
}
```

Each call processes the first image with its orientation applied and
limits the longer side to 4,096 pixels. No matches produce an empty
array. An unreadable image fails the call. Display the result for review
before saving it. To customize recognition, edit
`modules/scanner/apple/Provider.swift` and rebuild the app. For example,
turn on `usesLanguageCorrection` for prose. Keep it off for serial numbers.

**Choose a line in a photo.** On iOS and macOS, import `recognizeLines`
from `"local/scanner"` in `app.ts` and call
`await recognizeLines({ image, languages: ["ja-JP", "en-US"] })`.
Pass BCP 47 tags in priority order. The provider matches Vision’s tags
without regard to case. If there’s no exact match for a short tag like
`ja`, it uses the first supported tag starting with `ja-`, such as `ja-JP`.
Tags that match the same language count once, in the first one's place.
It skips unsupported tags. If none remain, the call fails with
`invalidArgument` before decoding the image. Pass `[]` for automatic
language detection.

The result is a `RecognizedPage`. Its `width` and `height` are the pixel
dimensions of the upright image Vision read, after the size limit.
Each line has `text` and a `boundingBox` in those pixels. Its `x` and
`y` start at the top left and increase rightward and downward. Divide
horizontal values by the page width and vertical values by its height
to normalize them. An empty page has `lines=[]`.

Here two lines stand in for the page returned by the call. Show the
same upright photo at its own aspect ratio. The transparent buttons
name each line for a screen reader. Use `p.lines[i].text` for translation.
The checker warns about using the position as a key. That is intentional
because the lines of one page stay in Vision's reading order, even when
two have the same text. Clear the selection when you change pages.

```contract
use TextBox, RecognizedLine, RecognizedPage from "local/scanner"

component App:
  derive first = RecognizedLine(text="Page", boundingBox=TextBox(x=100, y=50, width=300, height=50))
  derive last = RecognizedLine(text="Page", boundingBox=TextBox(x=100, y=350, width=300, height=50))
  derive p = RecognizedPage(width=800, height=500, lines=[first, last])
  state photo = "app:/data/page.jpg"
  state chosen = -1
  action choose(i: number):
    chosen = i
  view:
    box position="relative" width="100%" aspect-ratio=(p.width / p.height):
      image photo alt="" width="100%" height="100%"
      for line, i in p.lines.slice(0, 500) key=i:
        button aria-label=line.text press=choose(i) background-color="transparent" position="absolute" left=`${line.boundingBox.x / p.width * 100}%` top=`${line.boundingBox.y / p.height * 100}%` width=`${line.boundingBox.width / p.width * 100}%` height=`${line.boundingBox.height / p.height * 100}%`:
          text (chosen == i ? "•" : "")
```

**Pick a line from the live camera on iOS.** For a reader that needs
only the tapped text, use this app-owned module instead of installing
the photo scanner. VisionKit keeps the frames, recognition and highlights
on the device. In `app.json`, give the camera grant a purpose.

```json
{
  "app": {"name": "Reader", "id": "dev.exact.reader"},
  "packages": ["local/scanner"],
  "grants": ["media.camera"],
  "apple": {"permissions": {"NSCameraUsageDescription": "Pick a sentence to translate."}}
}
```

Declare the presentation in `modules/scanner/module.contract`.

```text
type ScannedLine = { outcome: string, text: string }

module:
  requires media.camera
  present scanLine(languages: string[]) -> ScannedLine
```

In `app.contract`, keep the last sentence if the reader swipes the
scanner away (`cancelled`). Only `picked` carries text. If the host refuses
the presentation, `failed(picked)` lets the reader know to try again.

```contract
use scanLine, ScannedLine from "local/scanner"

component App:
  state sentence = ""
  state notice = ""
  mutation picked as shape ScannedLine then landed
  action scan:
    notice = ""
    send picked = scanLine(languages=["ja-JP"])
  action landed:
    match picked:
      some(line):
        if line.outcome == "picked":
          sentence = line.text
        elif line.outcome == "denied":
          notice = "Allow camera access in Settings."
        elif line.outcome == "unavailable":
          notice = "This device cannot scan text."
      none:
        notice = ""
  view:
    column:
      button "Scan a sentence" press=scan disabled=pending(picked)
      text (failed(picked) ? "Could not open the scanner. Try again." : notice)
      text sentence
```

Put this provider in `modules/scanner/ios/Provider.swift`. Check
[device support](https://developer.apple.com/documentation/visionkit/datascannerviewcontroller)
before asking for camera access. The closure returned to `context.present`
keeps the delegate alive for one scan and dismisses it if the call ends
early. The first tap clears the delegate’s scanner before stopping
recognition, so a second tap cannot change the result. Send the text
when dismissal finishes. `waitForDismissal` holds a cancelled call until
the scanner has left the screen, so the reader can scan again at once.

```swift
import AVFoundation
import ExactAppModules
import ExactModules
import UIKit
import VisionKit

final class ScannerModule: ExactModule {
  func scanLine(context call: CallContext, args: LocalScanner_ScanLineArgs) async throws
    -> ScannedLine
  {
    let unavailable = ScannedLine(outcome: "unavailable", text: "")
    guard DataScannerViewController.isSupported else { return unavailable }
    let allowed: Bool
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .authorized: allowed = true
    case .notDetermined: allowed = try await context.request(.camera, for: call)
    default: allowed = false
    }
    guard allowed else { return ScannedLine(outcome: "denied", text: "") }
    guard DataScannerViewController.isAvailable else { return unavailable }

    var scan: LineScan?
    return try await context.present(call, waitForDismissal: { await scan?.dismissed() }) {
      presenter, reply in
      let scanner = DataScannerViewController(
        recognizedDataTypes: [.text(languages: args.languages)],
        recognizesMultipleItems: true, isHighlightingEnabled: true)
      let owner = LineScan(scanner, reply)
      scanner.modalPresentationStyle = .pageSheet
      scanner.delegate = owner
      presenter.present(scanner, animated: true) {
        guard owner.scanner === scanner else { return }
        do { try scanner.startScanning() } catch { owner.finish(scanner, unavailable) }
      }
      guard scanner.presentingViewController != nil else {
        throw ModuleCallError.busy(resource: "presentation")
      }
      scanner.presentationController?.delegate = owner
      scan = owner
      return { owner.finish(scanner, nil) }
    }
  }
}

@MainActor
final class LineScan: NSObject, DataScannerViewControllerDelegate,
  UIAdaptivePresentationControllerDelegate
{
  private(set) var scanner: DataScannerViewController?
  private let reply: ExactSDKReply<ScannedLine>
  private var ended = false
  private var waiter: CheckedContinuation<Void, Never>?

  init(_ scanner: DataScannerViewController, _ reply: ExactSDKReply<ScannedLine>) {
    self.scanner = scanner
    self.reply = reply
  }

  func dataScanner(_ sender: DataScannerViewController, didTapOn item: RecognizedItem) {
    guard case .text(let line) = item else { return }
    finish(sender, ScannedLine(outcome: "picked", text: line.transcript))
  }

  func dataScanner(
    _ sender: DataScannerViewController,
    becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable
  ) {
    finish(sender, ScannedLine(outcome: "unavailable", text: ""))
  }

  func presentationControllerDidDismiss(_ sheet: UIPresentationController) {
    guard let scanner, sheet.presentedViewController === scanner else { return }
    self.scanner = nil
    scanner.stopScanning()
    end(ScannedLine(outcome: "cancelled", text: ""))
  }

  func finish(_ sender: DataScannerViewController, _ result: ScannedLine?) {
    guard scanner === sender else { return }
    scanner = nil
    sender.stopScanning()
    guard sender.presentingViewController != nil else { return end(result) }
    sender.dismiss(animated: result != nil) { self.end(result) }
  }

  func dismissed() async {
    if !ended { await withCheckedContinuation { waiter = $0 } }
  }

  private func end(_ result: ScannedLine?) {
    ended = true
    if let result { reply.send(result) }
    waiter?.resume()
    waiter = nil
  }
}
```

## Keep drafts and preferences

Run `exact module install kv-storage` and add `"storage.files"` to `grants`
in `app.json`. On iOS, macOS, Android and the web, each call chooses where
to keep a string.

- Pass `persistent: false` for a draft. Only this session can read it. It
  disappears when the session ends.
- Pass `persistent: true` for a preference. All sessions of the app can
  read it, even after a relaunch or a change of account. The app uses
  Application Support on Apple hosts, private files on Android and
  `localStorage` under the origin and `app.id` on the web.

The same key can hold a draft and a preference. Use 1 to 191 ASCII letters,
digits, underscores, hyphens, dots or colons. The first character cannot
be a dot or a colon. Case matters.

```ts
import { getItem, listKeys, removeItem, setItem } from "local/kv-storage";

export async function saveDraft(key: string, value: string): Promise<boolean> {
  return setItem({ key, value, persistent: false });
}

export async function loadDraft(key: string): Promise<string> {
  return (await getItem({ key, persistent: false })) ?? "";
}

export async function savePreference(key: string, value: string): Promise<boolean> {
  return setItem({ key, value, persistent: true });
}

export async function loadPreference(key: string): Promise<string> {
  return (await getItem({ key, persistent: true })) ?? "";
}

export async function clearPreference(key: string): Promise<boolean> {
  return removeItem({ key, persistent: true });
}

export async function listPreferences(prefix: string): Promise<string[]> {
  return listKeys({ prefix, persistent: true });
}
```

`getItem` returns `null` for a missing key. The example displays an empty
string in that case. `removeItem` returns `false` if the key was absent.
`listKeys` returns matching keys in ASCII order. Pass an empty prefix to
list all the keys in the chosen store.

## Keep files between launches

For named TypeScript sources on iOS, macOS and Android, run
`exact module install storage` and add `"storage.files"` to the
`grants` array in `app.json`. Use the generated imports from `app.ts`.

```ts
import { listFiles, readFile, writeFile, removeFile } from "local/storage";

export async function enqueue(chunk: Uint8Array): Promise<number> {
  await writeFile({ name: "outbox", cache: false, data: chunk, append: true });
  const pending = await readFile({ name: "outbox", cache: false });
  return pending.length;
}
```

Use `cache: false` for a durable queue or a picture the user saved.
With `cache: true`, the system may reclaim space. A write replaces the
file atomically. Setting `append: true` preserves existing bytes under
the same lock. Supply your own record separators. For large queues,
write each item under a unique name and list them with
`await listFiles({ cache: false })`. A missing file fails a read.
`await removeFile({ name: "outbox", cache: false })` returns false
when the file was already absent.

A name has 1 to 191 ASCII letters, digits, hyphens, underscores or dots.
Start with a character other than a dot. Ordinary apps share one directory
across logins. Keep credentials in the account host.

### Share files between iOS apps

In both apps, name the same [App Group](https://exact.expo.dev/docs/reference/app-json/hosts-and-release#share-files-between-ios-apps)
and grant its root in `app.json`. For iOS, include the `group.` prefix.

```json
{
  "host": { "ios": { "appGroups": ["group.org.example.shared"] } },
  "grants": ["group:group.org.example.shared/"]
}
```

On macOS use `host.macos.appGroups`. A `group.` identifier needs a profile
authorizing the group for each App ID, including for Developer ID distribution.
If `host.macos.widgetBundle` shares a `group.` identifier, build with
`--unsigned` and sign the widget and app externally with separate profiles.
To share a group without a profile grant, use your Team ID in place of `group` in
both strings, such as `ABC1234567.org.example.shared` and
`group:ABC1234567.org.example.shared/`. Sign both apps with the same team.
See the [Mac signing steps](https://exact.expo.dev/docs/reference/app-json/hosts-and-release#share-files-between-ios-apps).

Run `exact module install group-storage` in each app. The installer binds
the module to one root. The app can sign for other groups too.

From `app.ts`, read the last complete value when the app opens.

```ts
import { readText } from "local/group-storage";

export async function readGoal(): Promise<string> {
  return await readText({ name: "goal" });
}
```

The other app can write the value from Contract.

```contract
use writeText from "local/group-storage"

component App:
  mutation saved as shape bool
  action save:
    send saved = writeText(name="goal", value="405")
  view:
    button "Save" press=save
```

The same file names as private storage work here. The files live in
`ExactFiles` inside the group container. `readText` and `writeText` use
UTF-8. Use `readFile(name)` and `writeFile(name, data)` for bytes,
`listFiles()` for names and `removeFile(name)` to delete. A missing file
fails a read. Each write replaces the whole file. A reader sees the old
or new contents, and the last replacement wins. No change wakes the other
app. Anyone using either app can access the shared data across logins.

### Files for a signed-in account on iOS

In a standalone app with `partition account keep-sealed`, install storage
and declare the same grant. Call the functions above from `app.ts` after
sign-in. The host selects a directory for the current account. Signing out
closes it and rejects pending operations from that login. Files stay on
the device and reopen when the same account signs in again. A signed-out
operation fails. Remove files before sign-out if the app must delete them.

The account worker implements the standard `local/storage` interface.
It uses separate `Files` and `FileCache` directories inside the partition.
It does not run changes to the installed Swift provider or import files
from the app-wide directory. Keep other local modules out of this product.

### Import Exact 2 files on Apple platforms

This example migrates two required files on an in-place upgrade with
the same bundle ID and container. Quit other writers, including
extensions. In the installed `modules/storage/apple/Provider.swift`,
insert the following just before `return try files.locked(use)`.
Set the list to your app's durable keys. Check the old app's configured
data directory if it used a shared app group or a custom root.

```swift
if !cache {
  let previous = base.appendingPathComponent("exact")
    .appendingPathComponent(id).appendingPathComponent("data")
  if FileManager.default.fileExists(atPath: previous.path) {
    _ = try files.importIfAbsent(from: previous, keys: ["queue", "photo.jpg"])
  }
}
```

The example reads the default Exact 2 `storage.fs.directories.data`
under Application Support. It copies flat files into a sibling staging
directory and compares each copy byte for byte. An exclusive rename
makes the whole set visible at once. If any required key is missing,
unreadable or a symbolic link, the operation fails before activation.
Surface that error and retry after repair. Creating the destination
first, even by listing files, would skip the migration.

The helper leaves the original directory intact. Once the new store
exists it never overwrites it. Test upgrading a copy, writing another
queue item and reopening the app. Verify that both items and the saved
photo survive before retiring the old files. A reinstall that removes
the old sandbox needs an export or backup.

## Edit documents in place on Android

Run `exact module install documents` and add `"storage.documents"` to
`grants` in `app.json`. The person picks files or a folder in Android's
own picker, in local storage or in the app of a cloud service, and your
app reads and writes them where they are. The app needs no storage
permission.

The [text editor](schema/src/local/install/documents/text.contract) also runs
on iOS and macOS. Use `openDocuments` to pick existing files. Cancellation
returns an empty list. Pass a chosen file’s `id` to `readText` or
`writeText(id=, text=)`. The ID belongs to this session. If access ends,
keep the edit and ask the person to choose the file again. Reads require
UTF-8 and accept up to 16 MiB. A save writes through the original file
and can leave a partial write if interrupted. The other calls below,
including folder operations and keeping access across launches, require Android.

While `modules/documents/apple/TextDocuments.swift` is present, the Apple
adapter exposes only those three calls. To supply the whole interface,
replace that file with your own implementation under a different name.

The [editor example](schema/src/local/install/documents/editor.contract)
opens a text file, saves it in place, works in a folder and shows the kept
documents at the next launch.

```contract
use ChosenDocument, openDocuments, readText from "local/documents"

component App:
  mutation picked as shape ChosenDocument[] then read
  mutation body as shape string
  action open:
    send picked = openDocuments(types=["text/*", ".md"], multiple=false)
  action read:
    match (picked ?? []).at(0):
      some(document):
        send body = readText(id=document.id)
      none:
  view:
    column:
      button "Open" press=open
      text (failed(body) ? "Cannot read" : body ?? "")
```

- **Choose.** Call `openDocuments`, `openFolder` and
  `createDocument(name=, mime=)` from a button press in Contract. Each
  answers a list, which is empty if the person cancels. `types` takes MIME
  types and file name endings, and an empty list allows every file. An
  ending that Android does not know also allows every file. Pass
  `startIn=folder.id` to open a picker in a folder that the person chose
  before, or `startIn=document.id` for the folder of a document. If the app
  can no longer reach it, the picker opens where the person last used it.
- **Read and write.** Use `readText` and `writeText` for UTF-8 text and
  `readBytes` and `writeBytes` for other files. A read fails above 16 MiB.
  `readText` fails for text in another encoding, since saving it again would
  damage the file. Calls for one document run in order.
- **Copy long files.** `importDocument(id=, path="app:/data/films/one.mp4")`
  copies a document of any length into the app's own files, and
  `exportDocument(id=, path=)` replaces a document with such a file. Neither
  holds the file in memory. The path starts with `app:/data/`, and
  `importDocument` makes its folders. If an import fails or the page closes,
  the app's earlier file stays. To upload the copy, pass its path to
  [`exactBodyFrom`](https://exact.expo.dev/docs/learn/typescript#send-an-app-file).
- **Work in a folder.** `listFolder` answers the `documents`, sorted by name.
  While `loading` is true, the provider still fetches more. `addDocument`,
  `addFolder`, `renameDocument` and `removeDocument` change the folder.
  Removing a folder can remove everything in it. The chosen folder itself
  cannot be renamed or removed.
- **Keep.** Access ends when the app closes or the phone restarts. Call
  `keepDocument` on a chosen file or folder to keep it after a relaunch and
  a restart. It answers `kept`, `refused` if the provider offers no lasting
  access, or `full`. Android keeps 512 grants for an app, and 128 on
  Android 10. Show `keptDocuments()`, newest first, and let the person
  choose what to forget with `forgetDocument`.
- **Follow.** `documentChanges` counts the changes that the provider reports
  while the app reads it. Local storage reports changes in a folder but not
  in a single file. Many providers report none, so also list the folder again when the
  app returns.

Before you show a stored `id`, call `describeDocument`. It answers `access`
as `readwrite`, `read` or `none`. With `none` the document is gone, the
person took the access back or it is an online document without a file. Ask
the person to choose it again.

A rename can give a document a new `id`. Use the one that
`renameDocument` answers. A kept file loses its lasting access if the
provider does not offer it for the new `id`: `keepDocument` then answers
`refused`. An `id` works only for a document that the person chose in this
session or that the app kept.

A write replaces the whole file and is not atomic. If the app or the
provider ends in the middle, part of the text can be lost. Keep the draft in
the app until `writeText` answers `true`, and the app's file until
`exportDocument` does. A cloud service may upload it later.

## Send a batch to Supabase

The [example for Android, iOS and macOS](../android/hybrid/tests/fixtures/supabase/README.md)
uses an app-owned `local/supabase` module. A function in `app.ts` calls
`pushNotes({ login, bodies })`. The module restores the anonymous session,
refreshes it if needed and saves the new credentials before the insert.
The screen checks the session on return to the foreground and every
30 seconds while visible. To link an Apple identity, pass the identity
token and original nonce to `linkApple`. The Supabase tokens stay in the
module. A `secret.keep` grant alone doesn't give a TypeScript function a store.

The same module lists, updates, upserts and deletes notes, uploads, lists and
removes photos, and calls two Edge Functions. A photo from the system picker
stays in the provider, and the app passes its name to `uploadPhoto`. The bytes
would otherwise have to fit in the memory of the TypeScript worker.

## Tell a refresh from a relaunch

If your app saves a marker to detect an interrupted run, save the process
identifier with it. A refresh can start a new runtime in the same process.
Checking the marker alone can make the refresh look like a crash.

The [example screen](../apps/process-identity/app.contract) reads an
identifier on startup and when you press **Read again**. Copy
[the module](../apps/process-identity/modules/diagnostics/) into your
app's `modules/` directory and add `local/diagnostics` to `packages`
in [app.json](../apps/process-identity/app.json). In
[app.ts](../apps/process-identity/app.ts), await the operation each time
you check the marker.

```ts
import { processIdentity } from "local/diagnostics";

export async function readHost(): Promise<string> {
  return await processIdentity();
}
```

Keep one immutable random string in the app's native code. Use a
`static let` in [Swift](../apps/process-identity/modules/diagnostics/apple/Diagnostics.swift)
on iOS and macOS or a top-level `val` in
[Kotlin](../apps/process-identity/modules/diagnostics/android/Diagnostics.kt)
on Android. Storing the value on the module instance gives each session
its own identifier. Creating it in `app.ts` can give you a new value
on the next call.

Compare the strings only for equality. A match means the process survived,
even if the app runtime restarted. Stop the app and launch it again to
see a new value. A different value alone cannot tell you why the previous
process ended. If the read fails, leave the result unknown.

On the [web](../apps/process-identity/modules/diagnostics/web/index.mjs),
the value lasts for one document load. Serve the example over HTTPS or
localhost. Reloading the page changes the value even when the browser
process survives.

## Choose the public interface

Edit `module.contract`. Each package has one public surface. Scope it to
the permissions and dependencies you want to include together. For example,
a decoder that reads bytes and a scanner that uses a camera can share
a record type while shipping independently.

```text
type Reading = {
  value: string,
}

module:
  async describe(label: string) -> Reading
  async import(label: string) -> string
  value ready: boolean
  stream samples: string lossless(8)
  view meter-view:
    prop label: string
    event changed(value: string)
    command focus() once
```

Declare types above `module:` and members below it. Write each member on
one line. Only a list of arguments in parentheses can continue on the lines
below.

Name a fixed set of choices with an `enum` beside the types, and use the name
in arguments, results and records:

```text
enum Mode = "read-only" | "write"

module:
  async open(path: string, mode: Mode) -> Mode
```

The compiler refuses a call or a `match` that names another choice. An app
imports the name with the operation, as in `use open, Mode from "local/meter"`.

A declaration describes all the members the provider must implement.
Keep helper functions private. Import a shared record or enum with
`use Reading from "local/meter"` in another declaration. Both packages
must be listed. An import used only for its type brings in no provider.

- Use `read` for a single result that a Contract resource can request
  again when its arguments change or the app calls `refresh`.
- Use `async` for an operation that a Contract action sends to a mutation.
  Keep writes here so a resource cannot repeat them.
- Use `present` in place of `async` for foreground UI. Handle busy, denied
  and cancelled results. Start the call from a person's press, key or
  choice, such as the `change` of a checkbox, a `select` or a date field.
  iOS and macOS refuse it from a timer, a `focus`, a `blur` or the `input`
  of a `range` during a drag. A development build logs the refused call and
  the name of its action.
  Exact also refuses the call with `busy` while its window is hidden, the app
  is not active, or a sheet or another call's screen is in the way. The app's
  log says which.
- Read a published value or a stream as a Contract resource, for example
  `resource last = samples() when shown as shape string else empty()`.
  Closing the gate retires the request. Stop the producer on cancellation.
  An adapter for a push API must bound its own buffering and honor the
  declared delivery policy. Choose `latest-value`, `lossless(n)` or
  `loss-tolerant(n)`. Use a lossless source when every sample matters.
  Except on the web, declare the resource of a stream in the root component.
  `provide` its value there for a screen in an `outlet` to `inject`, or pass
  it as a prop to a component inside a `for`.
  On every host but tvOS a stream can take arguments, as in
  `stream observeDeck(deck: string, search: string): DeckPage latest-value`.
- A view has typed props, events with zero or one payload, and commands. It can
  also declare one unnamed `slot`, which lets an app
  [place Contract children](#build-a-widget) in the view on iOS and macOS.
  Give each command target a literal `id`. Call
  `meter-view.focus(target="first")` from an action after mounting
  `meter-view id="first" label="Meter" height=60`. The view owns cleanup.
  Commands targeting a hidden or retired instance can fail.
- On iOS, macOS, Android, Linux and the web, a command can answer its caller.
  Declare the type before `once`, as in `command undo() -> UndoResult once`,
  and [send it to a mutation](#get-the-answer-of-a-view-command). On tvOS, send
  the value in an event instead.
- Declare the action in the component that places the view. Place the view there
  once, outside any `for`, and give no other element of the component its `id`.
  The command then goes to the view of the same component instance, so the
  component can be a [routed screen](#translate-inside-a-routed-screen), serve
  several routes or be repeated in a `for`. If the check says that the ID
  `must identify exactly one` view, move the view and its action into a
  component of their own.
- A view can send its events while another page covers it, for example to
  report a count after a prop changed there. The standard input events, such as
  `press` and `change`, are dropped on a covered page. All events are dropped
  when the view is `disabled` or the app sets `inert` on it or around it.

In an async function in `app.ts`, you can await an `async` operation. For
example, add `import { describe as describeMeter } from "local/meter"` and call
`await describeMeter({ label: "A" })`.

Call a `present` operation directly from an action in Contract, because the
press does not carry over to `app.ts`. If the module declares
`present choose() -> string`, write:

```contract
use choose from "local/meter"

component App:
  mutation choice as shape string
  action pick:
    send choice = choose()
  view:
    button "Choose a meter" press=pick
```

Importing `choose` in `app.ts` reports `contract-ts-press`.

TypeScript imports use the declared operation name. Since
`import` is a keyword, give it a local alias with
`import { import as importWord } from "local/meter"` and call
`await importWord({ label: "A" })`.

Use `Uint8Array` for bytes. Keep `read` and `present` operations,
subscriptions, published values and view bindings in Contract.

On iOS and macOS, a Swift operation can throw one of these errors. `exact module
new` writes the import that they need:

```swift
import enum ExactModules.ModuleCallError

throw ModuleCallError.busy(resource: "printer")
throw ModuleCallError.invalidArgument(field: "copies", detail: "Ask for 1 to 99.")
throw ModuleCallError.permissionDenied(detail: "No access to printers.")
```

In an app session, check the rejected error's `code` in TypeScript or `Failure.code`
in Contract for `busy`, `invalidArgument` or `PermissionDenied`. For example,
offer a retry for `busy`. The resource, field and detail stay private. Other Swift errors have no TypeScript code
and use `error` in Contract. An iOS background handler receives the same
TypeScript codes. When a provider throws, both callers receive the
message `native provider declined the request`.

On Android, a Kotlin operation can throw
`exact.android.ExactPermissionDenied(message)` for a refused permission. The
app gets the code `PermissionDenied`. Your own message stays private. For another
failure that the app can act on, throw
`exact.android.ExactCallFailure(code, reason)`, as in
`ExactCallFailure("Unavailable", "The meter is off. Turn it on and try again")`.
The code has 1 to 64 printable ASCII characters and no space. TypeScript reads
`code` and `message` from the error, and Contract reads them from
`failure(value)`. The app can show or log the reason, so put no token or address
in it. Any other exception gives the message `Android module operation failed`
and no code of its own.

On the web, an operation can throw an error with a `code` of 1 to 64 printable
ASCII characters and no space, as in
`throw Object.assign(new Error("The meter is off"), { code: "Unavailable" })`.
When Contract calls the operation, it reads the `code` and `message` from
`failure(value)`. If the error has no valid code, Contract reads the code
`refused` and the same message. When `app.ts` awaits the operation, it can
catch the original error. If it lets the rejection through without a valid
`code`, Contract reads `error`.

The app can show or log the message of any error that a web module throws, so
put no token or address in it.

In `exact test`, set up a reply before the step that makes `app.ts` call
a local module operation. For the starter's `read`, add
`answer call "read" with "A"`. This answers every call to `read` in the
test until you replace the reply. To fail one call, use
`fail call "read" as unavailable times 1`.

Use the declared operation name even if `app.ts` imports it under an
alias. If two modules export the same name, use the distinct name shown
in each `No double for` message. An unanswered call fails the test, even
when the `app.ts` function catches the rejection, wins a race without it
or does not await it.

### Share a client across calls in one session

The operations, streams and views of a module can share one object in each
session, for example to redraw a view when an operation has downloaded its
picture.

On iOS and macOS, store the client in an instance property of your Swift
module. Operations and streams are methods of that instance, and each view
factory receives it. See the
[iOS counter example](https://exact.expo.dev/docs/learn/typescript#keep-a-client-for-one-ios-session).

On Android, make your client class implement `AutoCloseable`. For a class
named `Reader`, call `context.service(Reader::class.java) { Reader() }` in
each operation, stream or view that needs it. In a view, use the `context`
that `exactModule(context)` receives. All of them get one instance per class
in that session. Operations can run on a worker thread and views run on the
main thread, so make the class safe to use from both. Leave the client open
when a call returns, a stream ends or a view goes away. Exact calls `close()`
once when the session ends. Do not wait for the main thread in the block
that makes the client: other calls to `service` wait for that block, so a view
that calls it then hangs the app.

On the web, export `implementation(context)` and keep the client in it. A view
receives the object it returned as `implementation`, beside `element`, `props`
and `events`.

On Linux, a module's operations and views share nothing. Exact creates the
`Provider` and each view's `Implementation` separately.

### Package the files that a module reads

A build finds the pictures, sounds and fonts that Contract names. It cannot
see a name inside a Swift, Kotlin or JavaScript provider. Put such a file
under `assets/` and list it, or its folder, in `assets` in `app.json`:

```json
{
  "app": {"name": "Words", "id": "org.example.words"},
  "packages": ["local/speaker"],
  "assets": ["assets/words"]
}
```

The web, iOS, macOS and Android builds package every file in the list, of any
type, except names that start with a dot. `exact check` refuses a path that
does not exist. The Linux and Windows desktop builds do not package the list.

To package a file for one platform only, list it in `assets` under that
platform's `host` key instead: `web`, `ios`, `macos` or `android`.

```json
{
  "app": {"name": "Words", "id": "org.example.words"},
  "packages": ["local/speaker"],
  "host": {"web": {"assets": ["assets/words"]}}
}
```

The iOS, macOS and Android apps then leave the file out unless they list it
too. `exact check` and `exact build` refuse such an app when its Contract source
names the file. Only the app that needs the file has to find it, so the others
build without it.

Read `assets/words/en.wav` on each platform like this:

| Host | Address |
|---|---|
| Web | `moduleURL("assets/words/en.wav")`, with `import { moduleURL } from "exact:modules"`. Pass it to `fetch` or `new Audio`. The site publishes the list if a provider imports `moduleURL`. |
| iOS and macOS | `Bundle.main.url(forResource: "en", withExtension: "wav", subdirectory: "assets/words")` |
| Android | `context.androidContext!!.assets.open("app_assets/words/en.wav")`. The folder is named `app_assets` in the APK. |

The web build refuses a `moduleURL` whose literal name is not in the list. For
a name that the provider computes, such as `` `assets/words/${language}.wav` ``,
list the folder.

### Keep different kinds of IDs distinct

Use `Id<T>` in `module.contract` when two strings identify different kinds of objects.

```text
type Moved = { card: Id<Card>, deck: Id<Deck> }
module:
  async move(card: Id<Card>, destination: Id<Deck>) -> Moved
```

Each language has a type for each kind of ID, and its compiler rejects a card ID
passed as the destination. Local modules require string IDs, and JSON has the
string `"01"`.

| Language | Make a card ID | Get its string |
|---|---|---|
| Contract | `parseId<Card>("01")` | `formatId(card)` |
| Swift | `ExactId_Card(rawValue: "01")` | `card.rawValue` |
| Kotlin | `ExactId_Card("01")` | `card.value` |
| Rust | `ExactId_Card("01".into())` | `card.0` |
| TypeScript in `app.ts` | `"01" as ExactId_Card` | `card` |

In `app.ts`, import the types with the calls:

```ts
import { move, type ExactId_Card, type ExactId_Deck } from "local/cards";

export async function file(card: string, deck: string): Promise<string> {
  const moved = await move({
    card: card as ExactId_Card,
    destination: deck as ExactId_Deck,
  });
  return moved.deck;
}
```

The build does not check the types of a provider in `web/`, which gets strings.
A view in Kotlin gets the IDs in its props and commands as strings, and sends
strings in its events.

For a view prop, you can declare a default in `module.contract` with
`prop card: Id<Card> = "01"`. Omit the prop to use that ID or pass a typed
value such as `card=parseId<Card>("02")` to override it. The provider always
gets a value on every host: after `prop paused: boolean = false`, `props.paused`
is a `Bool` in Swift, not an Optional. For a prop that can be absent, declare
`prop note: option<string> = null`, which Swift reads as `String?`.

### Read a picked file in place

On iOS and macOS, pass the selected `Picked.path` to a Swift provider. This input
filters for ZIP archives without registering the app to open ZIP files.
In `app.contract`, send the path to a mutation and read progress from a stream.

```contract
use importDictionary, importProgress, ImportResult from "local/dictionary"

component App:
  mutation result as shape ImportResult
  resource fraction = importProgress() as shape number
  action pick(files: Picked[]):
    let path = match files.at(0) { case some(f) => f.path, case none => "" }
    if path != "":
      send result = importDictionary(path=path)
  view:
    column:
      input type="file" accept=".zip" change=pick aria-label="Import dictionary"
      progress value=fraction max=1 aria-label="Import progress"
      text (match result { case some(r) => `Entries: ${r.count}`, case none => "" })
```

Grant read access to temporary files in `app.json`.

```json
{
  "app": {"name": "Reader", "id": "org.example.reader"},
  "packages": ["local/dictionary"],
  "grants": ["fs.read app:/tmp"]
}
```

In `modules/dictionary/module.contract`, declare the same capability.
Only then does `self.context` have `withFile`, `readFile` and
`releasePickedFile`. Without `requires fs.read` the Swift compiler reports
`value of type 'ExactModuleContext' has no member 'withFile'`.

```text
type ImportResult = { count: int }

module:
  requires fs.read
  async importDictionary(path: string) -> ImportResult
  stream importProgress: number latest-value
```

Put this provider in `modules/dictionary/ios/Dictionary.swift` on iOS or
`modules/dictionary/macos/Dictionary.swift` on macOS. It counts
entries in a single-disk ZIP with no archive comment or ZIP64 records.
It reads the trailer and the fixed part of each directory entry. Use
your archive library inside `withFile` to validate and import the entries.
This example uses one progress subscription and imports one archive at a time.
Subscribe before starting the import.

```swift
import ExactAppModules
import ExactModules
import Foundation

final class DictionaryModule: ExactModule {
  private var progress: AsyncStream<Double>.Continuation?

  func importProgress(context: CallContext) -> AsyncStream<Double> {
    progress?.finish()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      progress = continuation
      continuation.yield(0)
    }
  }

  func importDictionary(context: CallContext, args: LocalDictionary_ImportDictionaryArgs)
    async throws -> ImportResult
  {
    try await self.context.withFile(args.path, for: context) { [progress] url in
      let file = try FileHandle(forReadingFrom: url)
      defer { try? file.close() }
      let invalid = CocoaError(.fileReadCorruptFile)
      let size = try file.seekToEnd()
      guard size >= 22 else { throw invalid }
      try file.seek(toOffset: size - 22)
      guard let end = try file.read(upToCount: 22), end.count == 22,
        end.starts(with: [80, 75, 5, 6, 0, 0, 0, 0]), end.suffix(2).elementsEqual([0, 0])
      else { throw invalid }
      func number(_ data: Data, _ range: Range<Int>) -> UInt64 {
        data[range].reversed().reduce(0) { ($0 << 8) + UInt64($1) }
      }
      let count = number(end, 10..<12)
      var offset = number(end, 16..<20)
      guard count < 65535, count == number(end, 8..<10),
        offset + number(end, 12..<16) == size - 22
      else { throw invalid }
      progress?.yield(count == 0 ? 1 : 0)
      for index in 0..<count {
        try Task.checkCancellation()
        try file.seek(toOffset: offset)
        guard let entry = try file.read(upToCount: 46), entry.count == 46,
          entry.starts(with: [80, 75, 1, 2])
        else { throw invalid }
        offset += 46 + number(entry, 28..<30) + number(entry, 30..<32) + number(entry, 32..<34)
        guard offset <= size - 22 else { throw invalid }
        progress?.yield(Double(index + 1) / Double(count))
      }
      guard offset == size - 22 else { throw invalid }
      try Task.checkCancellation()
      return ImportResult(count: Int64(count))
    }
  }
}
```

Each `withFile` call gives your library a private read-only URL. For
`Sample.epub` the last component is `file.epub`, even if you pick two books
with that name. The copies have separate directories. Exact keeps the final
extension if it consists of 1 to 32 ASCII letters or digits. Otherwise the
name is `file`. Check the contents before trusting the extension.

Keep all reads inside the closure. On cancellation, `Task.checkCancellation()`
throws at the next entry. Exact deletes the private copy when the closure
returns or throws. For small files, `try await self.context.readFile(args.path, for: context)`
reads the entire pick.

To free the selected copy after a successful import, put `let result =`
before `try await self.context.withFile` and add these lines after the closure.

```swift
try await self.context.releasePickedFile(args.path, for: context)
return result
```

The same read grant covers release. Pass the exact path that the current
call received. Releasing a pick prevents new reads, lets a running
`withFile` finish and leaves other picks available for retry. Exact removes
the selection directory after the last release or when the session closes.

On iOS and macOS, the same calls work for regular files that a view with
`dropAccept="x-exact/file"` receives from another app, such as Files on iOS or
Finder on macOS. Pass the `path` of a file in the drop action’s `e.files`.

`exact check macos` refuses `requires fs.write`. On macOS, use
`releasePickedFile` with `requires fs.read` instead. On iOS, `removeFile`
requires both `requires fs.write` in the module and `"fs.write app:/tmp"` in
`app.json`.

#### Hash a picked file

A server that stores uploads can ask for the SHA-256 of a file before it takes
the file. On iOS and macOS, neither Contract nor `app.ts` can read the bytes of a
picked file, so the hash needs a module. Declare an operation such as
`async fileHash(path: string) -> string` beside `importDictionary`, and add it
to the provider. It reads the file in parts, so a video of several gigabytes
needs no more memory than a small one.

```swift
import CryptoKit

extension DictionaryModule {
  func fileHash(context: CallContext, args: LocalDictionary_FileHashArgs) async throws -> String {
    try await self.context.withFile(args.path, for: context) { url in
      let file = try FileHandle(forReadingFrom: url)
      defer { try? file.close() }
      var hash = SHA256()
      while let part = try file.read(upToCount: 1 << 20), !part.isEmpty {
        try Task.checkCancellation()
        hash.update(data: part)
      }
      return hash.finalize().map { String(format: "%02x", $0) }.joined()
    }
  }
}
```

Then [send the file](https://exact.expo.dev/docs/learn/typescript#send-an-app-file) from
`app.ts` with the same `path` and the hash.

### Keep 64-bit IDs and revisions exact

An `int` in `module.contract` is an `Int64` in Swift and a `number` in
Contract and TypeScript. The safe range is **−9007199254740991 through
9007199254740991**, inclusive. On iOS and macOS, an operation or a view
command rejects the whole result if any `int` falls outside that range, even
inside a record or list. In `app.ts`, the promise rejects before the caller sees
a rounded value.

If a SQLite row ID or revision counter can use all 64 bits, declare it
as a `string` in `modules/ledger/module.contract`.

```text
type Row = { id: string, revision: string }
module:
  async latest() -> Row
```

Convert each integer directly to decimal in the Swift provider.

```swift
func latest(context: CallContext, args: LocalLedger_LatestArgs) async throws -> Row {
  let row = try await store.latest()
  return Row(id: String(row.id), revision: String(row.revision))
}
```

Keep both strings in `app.ts`. Converting them to numbers would make
`"9007199254740992"` and `"9007199254740993"` compare equal.

```ts
import { latest } from "local/ledger"

export async function rowKey(): Promise<string> {
  const row = await latest()
  return row.id + "/" + row.revision
}
```

## Read a page from a local module

Use `read` for a query that returns one result and is safe to repeat.
Declare it in `modules/cards/module.contract` and add `"local/cards"`
to `packages` in `app.json`.

```text
type SearchPage = { title: string }
module:
  read searchCards(deckID: string, query: string, offset: number) -> SearchPage
```

In `app.contract`, import the operation and its result. Contract checks
the named arguments against the declaration. No `app.ts` is needed.

```contract
use searchCards, SearchPage from "local/cards"

component App:
  state deckID = "birds"
  state query = "red"
  state offset = 0
  resource page = searchCards(deckID=deckID, query=query, offset=offset) as shape SearchPage
  action blue:
    query = "blue"
  action next:
    offset = offset + 1
  action again:
    refresh page
  view:
    column padding=32 gap=20:
      if failed(page):
        text "Search failed"
      if !pending(page) && !failed(page):
        text page.title testId="title"
      button "Blue" press=blue testId="blue"
      button "Next" press=next testId="next"
      button "Refresh" press=again testId="again"
```

On iOS and macOS, put this provider in `modules/cards/apple/Cards.swift`.
Replace the example lookup with your database query.

```swift
import ExactAppModules
import struct ExactModules.CallContext

final class CardsModule: ExactModule {
  func searchCards(context: CallContext, args: LocalCards_SearchCardsArgs) async throws -> SearchPage {
    let bird = args.query == "red" ? "red kite" : (args.offset == 0 ? "blue jay" : "blue tit")
    return SearchPage(title: args.deckID + " / " + bird)
  }
}
```

Press **Blue** and **Next** to see “blue jay” and “blue tit”. A late
“red kite” cannot replace either page. **Refresh** repeats the current
query. To try a view edit with the same linked provider, change only
`state query = "red"` to `state query = "blue"` and rebuild the plan.
The first page now shows “blue jay”. Changing an operation from `async`
to `read` changes the module interface and requires a new app build.

Android, the web and Linux use their own [provider entries](#implement-the-same-member-on-each-host)
with the same Contract.

## Give a module a server address

A provider cannot read `app.json` or `.env`. Read the address in `app.ts`
and pass it to the module as an argument. This works on the web, iOS,
Android and macOS.

List the setting in `app.json`, and write `LEDGER_URL=https://ledger.example`
in the `.env` file beside it:

```json
{
  "app": { "id": "org.example.ledger", "name": "Ledger" },
  "env": ["LEDGER_URL"],
  "modules": ["app-sources"],
  "packages": ["local/ledger"]
}
```

```ts
export function server(): string {
  return import.meta.env.LEDGER_URL ?? "";
}
```

The operation in `modules/ledger/module.contract` takes the address:

```text
module:
  read openBooks(server: string) -> string
```

```contract
use openBooks from "local/ledger"

component App:
  resource address = server() as shape string
  resource books = openBooks(server=address) when address != "" as shape string
  view:
    text books
```

Only the web reads `app-sources`. It runs `app.ts` as [trusted browser
code](https://exact.expo.dev/docs/learn/typescript), which can read settings but
cannot call the module, so call the module from Contract. The value ships
with the app. Keep secrets out of it.

## Cancel a thumbnail read when its key changes

On iOS and macOS, key the row by photo ID and the read by size and URL.
Resizing the window can then request a new thumbnail without replacing
the row.

Declare one operation in `modules/thumbnail/module.contract` and add
`"local/thumbnail"` to `packages` in `app.json`.

```text
module:
  async dimensions(url: string, size: number) -> string
```

A direct Contract call to this `async` operation needs a mutation. To
use it as a read, expose a named source in `app.ts`.

```ts
import { dimensions } from "local/thumbnail";

export async function readSize(url: string, size: number): Promise<string> {
  return await dimensions({ url, size });
}
```

In `app.contract`, declare the resource over `photos` in the root component.
A component inside a `for` row cannot own this request. Changing a `task`
key restarts its timer. It leaves any call the action already sent in flight.

```contract
type Window = {
  width: number,
}

type Photo = {
  id: number,
  url: string,
}

component App:
  state photos: Photo[2] = [Photo(id=1, url="a.jpg"), Photo(id=2, url="b.jpg")]
  resource window = exactViewport() as shape Window
  derive size = window.width < 600 ? 64 : 128
  resource labels = readSize(p.url, size) for p in photos key=`${size}:${p.url}` as shape string
  action remove(id: number):
    photos = photos.filter(p => p.id != id)
  view:
    column:
      for p, i in photos key=p.id:
        row gap=12 align-items="center":
          text p.url
          text (match labels.at(i) { case some(label) => label, case none => "" })
          button "Remove" press=remove(p.id) testId=`remove-${p.id}`
      if failed(labels):
        text "Could not read a thumbnail"
```

`labels` follows the order of `photos`, even when replies arrive out of
order. Rows with the same URL and size share a read. Removing the last
photo with that key retires its request. Scrolling the row out of view
leaves it in `photos`, so the read continues.

In `modules/thumbnail/apple/Thumbnail.swift`, supply your own async
`readThumbnailSize(url:size:)` helper. Have it resolve the relative URL,
decode off the main actor and return a label such as `64 × 48`.

```swift
import ExactAppModules
import struct ExactModules.CallContext

final class ThumbnailModule: ExactModule {
  func dimensions(
    context: CallContext, args: LocalThumbnail_DimensionsArgs
  ) async throws -> String {
    try Task.checkCancellation()
    let label = try await readThumbnailSize(url: args.url, size: args.size)
    try Task.checkCancellation()
    return label
  }
}
```

Shrink the window from 900 to 480 points. When Exact commits the change,
it retires the 128-pixel requests and asks for 64-pixel thumbnails.
The Apple host calls `cancel()` on each old Swift task still running
when it receives the notice. Cancellation is cooperative. The reader
can stop early or finish anyway. If it returns after cancellation,
the second `Task.checkCancellation()` throws.

Return the label to Exact and let Contract display it. The host discards
a cancelled task's result. Even if the reply races ahead of the host's
cancellation notice, the engine rejects replies to retired requests.
A late 128-pixel answer cannot overwrite the 64-pixel label.

## Implement the same member on each host

The [Shop example](../apps/shop/modules/) contains complete providers
for a reusable input and the operation that normalizes its text. The
[screen](../apps/shop/app.contract) imports them as follows.

```text
use normalize as normalizeItemCode from "local/item-code"
use item-entry from "local/item-entry"
```

When the input emits `entered`, the screen sends
`normalizeItemCode(value=value)` to its `itemCode` mutation. Only a
successful reply updates the query. The text field and service can be
replaced separately.

A Contract source in an installed package can import the same
`local/<slug>` providers. Each app that uses the package resolves the
import against its own `packages` list in `app.json` and its own
`modules/<slug>/` directory.

| Host | Provider entry | Libraries and resources |
|---|---|---|
| Web | Export operations from one `web/index.mjs`, `index.js` or `index.ts`. Each receives an options object and a context with an abort signal. Export `implementation(context)` for per-session state. | Use statically resolvable imports within the app. A library that few visits need can wait for a lazy import with a literal path, as in `await import("room-client")`. The publisher keeps it in a file of its own, which the page requests at the first call. If the request fails or the file has changed, the import rejects, and the next call tries again. A release build minifies the provider and its libraries, as it does `app.ts`, and `process.env.NODE_ENV` is `"production"`; with `--dev` they stay readable. Exports keep their names, but functions and classes do not. Set an error's `name` to a string, not to `this.constructor.name`. A second output such as an extracted CSS file requires separate packaging. The entry can [run the module's provider in Rust](#run-a-provider-in-rust-on-the-web). |
| iOS and macOS | Put shared Swift in `apple/`, and platform-specific files in `ios/` or `macos/`. Give each selected file a distinct name. Import `ExactAppModules`, subclass `ExactModule` and implement the generated method signature. An operation, stream or published value named after a Swift keyword keeps its name, written in backticks, as in `` func `import`(context: CallContext, args: LocalMeter_ImportArgs) async throws -> String ``. The generator also puts backticks around Swift keywords used to name arguments, record types and fields, view properties or view commands, as in `` public let `default`: String ``. Wire keys and argument validation errors use the declared names without backticks. | Put a shared Swift package under `apple/SDK/<Product>/Package.swift` or a platform-specific one under `ios/SDK/` or `macos/SDK/`. Use the product name for its directory. [Pin Swift dependencies](#pin-swift-dependencies) in `modules/Package.resolved`. Use `Resources/*.bundle` and `Frameworks/<sdk>/*.framework` for native inputs. Put Metal shaders (`.metal`) and their headers beside the Swift files. A shader in `ios/` or `macos/` includes a shared header as `"../apple/Name.h"`. The build compiles the shaders of all selected modules into the app's default library, which [`makeDefaultLibrary()`](https://developer.apple.com/documentation/metal/mtldevice/makedefaultlibrary()) and SwiftUI's [`ShaderLibrary.default`](https://developer.apple.com/documentation/swiftui/shaderlibrary) open, so give each function a name of its own. A module without Swift sources can [answer its operations in Rust](#write-a-provider-in-rust). |
| Android | Put Kotlin sources under `android/` in the generated package. Implement a suspending function with `ExactModuleContext` first, followed by the declared arguments in order. A record type is a data class whose constructor takes its fields in the order of `module.contract`. The class path holds Kotlin's standard library without `kotlinx.coroutines`: to wait, use `suspendCoroutine` with an Android callback or a `Handler`. A view gets its props as strings and sends a record as a `JSONObject`: [Build a widget](#build-a-widget) shows both. | Place JARs and AARs alongside the Kotlin provider. Give resource libraries distinct namespaces. A byte-identical shared archive is packaged once. A module without Kotlin sources can [answer its operations in Rust](#write-a-provider-in-rust). |
| Linux | Put the provider in one `linux/lib.rs`. Any other file or directory in `linux/` is refused. Import the generated `super::api` module. For `async` and `read` operations, implement `Operations` on a `pub struct Provider` that implements `Default`. For `present` operations, implement `Presentations` on a `pub struct Presenter`. For a view, implement the view's `Implementation` on a `pub struct` named after the view in PascalCase, such as `ItemEntry`. Its `widget` method returns a `gtk::Widget`. | The provider builds against the `exact-linux` crate alone, and any other compiler input is refused. Keep it self-contained in `lib.rs`. A module without `linux/lib.rs` can [answer its operations in Rust](#write-a-provider-in-rust) with other crates. Use GTK from `exact_linux::desktop::views::gtk`. An `image` can show a file that the provider saved in `data_dir()`, as `app:/data/modules/<name>/<file>`. Operation arguments can be `bool`, `number`, `string` or `Id<T>` values, lists of them, and optional. View props must be required values of those four types, and view events take no payload or one of them. A result, also that of a view command, can be `unit`, one of those types or a record, and a record can hold lists, optional fields and other records. A Linux module can require at most one capability: `clipboard.write`, `media.camera` or `process.run`. Each operation and stream of a module that requires `process.run` takes the program as `command: string`, and the app's grant decides [which programs it may start](#run-a-command-line-tool). With another capability, a module needs at least one operation, and every operation must be `present` and return `bool` (`media.camera` also allows `string` or `Id<T>` and needs a view). A view command must use `once` and take only required `bool`, `number`, `string` or `Id<T>` arguments, none named `target`. For a stream, the function also takes a [`Sender`](#send-a-stream-from-rust). Published values are refused. An app that uses Linux modules cannot use custom protocol handlers. It can have [live Rust queries](https://exact.expo.dev/docs/learn/rust-data) if it has no `app.ts`, collection or reminders, and [some apps cannot have an `app.ts` beside them](https://exact.expo.dev/docs/learn/typescript#wait-for-a-promise). |
| Windows | Put the provider in one `windows/lib.rs`, written as for Linux. For `async` and `read` operations, implement `Operations` on a `pub struct Provider` that implements `Default`. Any other file or directory in `windows/` is refused. | Call Win32 through `super::api::windows_sys`, the [`windows-sys`](https://docs.rs/windows-sys) crate. The provider can use no other crate. A module without `windows/lib.rs` can [answer its operations in Rust](#write-a-provider-in-rust) with other crates, `windows-sys` among them. Arguments and results are those of a Linux operation. A module can require `clipboard.write` and `device` grants that the app lists. An `image` can show a file that the provider saved in `data_dir()`, as `app:/data/modules/<name>/<file>`. For a stream, the function also takes a `Sender`, and a stream can have arguments. Windows refuses published values, views and `present` operations except for the installed `global-pointer` module’s `startListening()`, which requires a user action and opens no window. The app can also have an `app.ts` that [calls the module](https://exact.expo.dev/docs/learn/typescript#wait-for-a-promise), unless it imports `exact:http`. |

An app that declares `surfaces` or `worlds` in `app.json` can use Swift modules
on iOS and macOS. Build from an Exact checkout. On iOS, `exact dev ios` and
`exact build ios --sdk simulator` link the providers and Rust drawing into
the same app. The separate iOS host for a `canvas` drawn by `data/` cannot
link Swift modules.

`ExactModule` runs on the main actor, and so does a closure written inside one
of its methods. If a system framework calls that closure on a thread of its
own, the app stops with `SIGTRAP` and no message. This concerns any callback
that is not called on the main thread and whose type is not marked
`@Sendable`, such as the render block of an `AVAudioSourceNode` or the block
given to `installTap`. Create the closure in a `nonisolated` function outside
the class, and pass it what it needs as arguments.

For completion and Go to Definition in SourceKit-LSP, make a development
build for the target you edit. For example, in Stocktake’s app directory,
run these commands once with no existing compilation database at the root.

```sh
exact build macos --unsigned
ln -s .exact/build/macos/work/ExactEditor/compile_commands.json compile_commands.json
```

Open the app directory as the workspace. In `modules/stock/apple/Stock.swift`,
Go to Definition on `LocalStock_TallyArgs` opens the generated Swift file.
After changing `module.contract` or an import, rebuild and reopen the workspace.
Exact writes the bindings and commands for all selected local providers before
compiling the first one. Even if Swift rejects an old argument name, the editor
can show the new one. Removing the last provider leaves an empty database.

For the iOS Simulator, run `exact build ios --sdk simulator` with an installed
toolchain. From a checkout, first build the simulator host with
`cargo run --locked -p exact-apple-tool -- pack-dev-sim ../ios-host-simulator`
and pass `--host-pack ../ios-host-simulator` to the build in the same app
directory. Link the iOS database at the workspace root instead of the Mac one.

```sh
ln -s .exact/build/ios/work/ExactEditor/compile_commands.json compile_commands.json
```

The last development build for each platform sets its target, including the
choice of simulator or device. The database stays in the app directory even
with a custom output. Keep the link local and select one platform at a time.

For a Swift package that returns records, see [Reuse a Swift package
result](#reuse-a-swift-package-result).

### Leave a module out of one host

Put each use of the module under a condition on
[`page.platform`](PACKAGES.md#call-a-package-on-some-platforms-only). This
Android app draws its own field:

```contract
use item-entry from "local/item-entry"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state code = ""
  action enter(value: string):
    code = value
  view:
    column:
      if page.platform != "android":
        item-entry(prompt="Enter item code", entered=enter, width="100%", height=44)
      else:
        input(value=code, input=enter, aria-label="Item code")
```

The module needs no `android/` provider, and the Android build has none of its
libraries, permissions or manifest entries. `exact module inspect android`
lists the packages that the APK records: your modules, and the standard packages
whose libraries the build links. A use that Android can reach still needs the
provider, and `exact check android` refuses the app without it.

To put a module in the binary before the app uses it, so that a later update
can, add `"link": ["local/item-entry"]` to `app.json`. Every host then links the
module, whatever the conditions say, and needs its provider.

### Write a provider in Rust

Put the provider in `modules/<slug>/rust/lib.rs`, written as for Linux. Each
host builds it when the module has no provider of its own for that host:

- iOS: no Swift in `ios/` or `apple/`.
- macOS: no Swift in `macos/` or `apple/`.
- Android: no Kotlin in `android/`.
- Linux: no `linux/lib.rs`.
- Windows: no `windows/lib.rs`.

On the web, [a script in `web/` imports it](#run-a-provider-in-rust-on-the-web).

Delete the files that `exact module new` put there, or keep one to use a
host’s own language, toolkit or features on that host alone.

For a module that declares
`read catalog(source: string, limit: number) -> Page`, which a Contract
[resource can request](#read-a-page-from-a-local-module), the provider can be
as follows.

```rust
use super::api::{CatalogArgs, Context, Operations, Page};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn catalog(&mut self, _: &Context, args: CatalogArgs) -> Result<Page, String> {
        let entries = catalog::read(&args.source, args.limit as usize)?;
        Ok(Page { title: entries.title, count: entries.rows.len() as f64 })
    }
}
```

To use other crates, add a `Cargo.toml` to `rust/`, run
`cargo generate-lockfile` there and check in the `Cargo.lock`. For a crate in
the app’s `catalog` folder, the manifest can be as follows.

```toml
[package]
name = "library"
version = "0.1.0"
edition = "2024"

[lib]
path = "lib.rs"

[dependencies]
catalog = { path = "../../../catalog" }

[workspace]
```

A dependency can name one of the app’s own crates by `path`. Keep that crate
in a folder of its own, because a change to a file there requires a new
[native release](#check-an-update). The build uses the dependencies,
features, patches and `[profile.release]` settings of the manifest. For iOS
and macOS it compiles the provider as a static library in one codegen unit,
for Android, Linux and Windows as a shared library, and for the web as a
WebAssembly module. It ignores the
`rustflags`, the compiler and the wrappers of a Cargo configuration. It
refuses a build script in the provider’s own package, vendored crates, and a
local crate that only a Cargo configuration names or only a downloaded crate
uses.

The provider and its crates compile without your environment variables, such
as `RUSTFLAGS` or one that `env!` names. Put a value that they need in the
`[env]` table of `rust/.cargo/config.toml`. The Cargo configuration of your
computer applies too, but [an update](#check-an-update) does not notice a
change to it.

A dependency’s build script or macro can generate code from the files of
its crate. Keep what it reads or links there, because an update does not
notice a change to a file elsewhere. The build refuses one that the script
names in `rerun-if-changed`, even if it does not exist yet, and cannot see
one that nothing names. It also refuses a path that goes through a link, or
through another folder and back, as in `../other/../words/list.txt`. If a
macro reads hidden files or tests of the crate that calls it, give that
crate a build script, so that an update notices a change to them.

The provider compiles only inside the app, where `super::api` exists.
`exact check` does not compile it, so `exact build` or `exact dev` is the
first to show an error in its Rust. Put logic that you want to test with
`cargo test` in a crate of its own.

Each session has its own provider, which opens on the first call, runs on
its own thread and takes one call at a time. On macOS, Linux and Windows,
[`context.later`](#answer-while-other-calls-run) lets others run meanwhile.
Stop long work when `context.cancelled()` answers `true`. An `Err` or a panic
fails the call with the message `native provider declined the request` on iOS and macOS and
`Android module operation failed` on Android. On Linux and Windows the
message is the text of the `Err`, or `provider panicked`. The text of a
panic goes to standard error on iOS, macOS, Linux and Windows, and to the
console on the web, where the messages are those of Linux. On Android,
the host logs a panic that retires the provider under the tag `Exact`. To
include the line, set a panic hook in the provider. A panic that escapes
the operation retires the provider, so the module’s remaining calls in that
session fail too. A panic inside `context.later` fails only that call.
Save files in the module's own folder in this app. `context.data_dir()`
returns it as `Result<&Path, String>`, and you create it before you write:

```rust
let folder = context.data_dir()?;
std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
std::fs::write(folder.join("take.wav"), &bytes).map_err(|e| e.to_string())?;
```

On Windows, `context.app_window()` is the app’s window, for
[a dialog that needs an owner](https://exact.expo.dev/docs/platforms/windows#open-a-dialog-over-the-apps-window).

Arguments and results are those of a Linux operation, as in
`type Page = { rows: Row[], best: Row? }`. An enum is a Rust `enum`: the choice
`"read-only"` of `Mode` is `Mode::ReadOnly`. Only macOS, Linux, Windows and the
web take lists and optional values as arguments.

`bytes` can also be an argument, a result, or part of a result, as in
`type Thumbnail = { pixels: bytes, width: number }`. In Rust they are a
`Vec<u8>`. Call such an operation from `app.ts`, where they are a `Uint8Array`,
because Contract has no bytes. This module turns a picture gray:

```text
module:
  async gray(pixels: bytes) -> bytes
```

```rust
use super::api::{Context, GrayArgs, Operations};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn gray(&mut self, _: &Context, args: GrayArgs) -> Result<Vec<u8>, String> {
        let mut pixels = args.pixels;
        for pixel in pixels.chunks_exact_mut(4) {
            let sum: u32 = pixel[..3].iter().map(|&c| u32::from(c)).sum();
            pixel[..3].fill((sum / 3) as u8);
        }
        Ok(pixels)
    }
}
```

```ts
import { gray } from "local/picture";

export async function firstGray(): Promise<number> {
  const pixels = new Uint8Array([30, 60, 90, 255]);
  return (await gray({ pixels }))[0]; // 60
}
```

Contract shows the answer with `resource first = firstGray() as shape number`.

`app.ts` has 64 MiB of memory, and a call whose bytes do not fit fails with an
error that names the limit. On Android that is enough for a photo of 3 MB and
an answer of the same size. On Linux and Windows a call can take 10 MB and
answer with 10 MB. In a release build on a busy Linux server, such a call took
about 0.3 s, and one with 1 MB each way about 35 ms. On iOS, macOS and the web,
where bytes cross as text, keep each of the two to about 1 MB, also for a
provider in Swift. Keep a larger file in the folder that `context.data_dir()?`
gives and pass its name. An operation or a stream in `linux/lib.rs` or
`windows/lib.rs` cannot carry `bytes`. On Linux and Windows, `app.ts` can also
[read a stream of `bytes`](#read-a-stream-in-appts).

A provider in Rust can [send a stream](#send-a-stream-from-rust) on iOS, macOS,
Android, Linux and Windows, and not on the web. Views, published values and
`present` operations need a provider in the host’s own folder on every host.

The build needs [Rust](https://rustup.rs) and the target
`aarch64-apple-ios`, `aarch64-apple-ios-sim` for the simulator,
`aarch64-apple-darwin` for a Mac, `aarch64-linux-android` or, for the web,
`wasm32-unknown-unknown`. A Linux or
Windows app builds on that system, for that computer’s own target. Android
also needs the NDK, where the `cc` crate finds the compiler for C code. An
Android module can link the [libraries of the
NDK](https://developer.android.com/ndk/guides/stable_apis) that Android 10
has, such as `liblog` and `libz`. Link any other library statically. The
build refuses a crate with a function that Android itself can call, such as
`JNI_OnLoad`.

On Linux and Windows the library belongs in the app’s package. `exact build`
puts it beside the program, as `exact_module_<slug>.so` or `.dll` with `_`
for each `-`, and in the Debian package or the zip file. If you pack the app
yourself, keep every such file in the program’s folder. The program loads it
from there alone and refuses one from another build of the app. The Debian
package depends only on what Exact itself needs, and on Windows the library
finds only the DLLs of Windows itself. If a crate links another library,
such as OpenSSL, select the crate’s feature that builds it in, often named
`vendored` or `bundled`.

Each module in Rust brings its own copy of the standard library, so keep
related operations in one module. On iOS and macOS, two modules cannot use
the same distributed slice, as in `linkme`. `exact dev` watches the app’s
folder. After an edit in a crate outside it, press `r` for iOS and macOS,
and save a file of the app for Linux and Windows.

For a dynamic Apple framework, select the platform directory
`iphoneos`, `iphonesimulator` or `macosx` inside `Frameworks/`. Supply the
matching architecture, deployment target, bundle identifier, executable
and `FMWK` package type. Give the binary an install name such as
`@rpath/Reader.framework/Reader`. A versioned macOS framework can use
`@rpath/Reader.framework/Versions/A/Reader` with the normal relative
aliases. Include each non-system framework dependency separately on
the same platform. Keep nested executable code out of iOS frameworks.
On macOS a framework can include command-line tools, apps and XPC
services. Use only relative aliases to matching entries under
`Versions/Current`. Exact signs the helpers with their own entitlements
before signing the framework and then the app.
The iOS simulator builder also signs embedded frameworks before the app.
A device build needs a provisioning profile and a signature before installation.

A Swift package in `ios/SDK/<Product>/` or `macos/SDK/<Product>/` can supply
the framework as a binary target instead. Put the XCFramework inside the
package and name it in `Package.swift`:

```swift
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
  name: "Maps",
  products: [.library(name: "Maps", targets: ["Maps"])],
  targets: [
    .binaryTarget(name: "Tiles", path: "Tiles.xcframework"),
    .target(name: "Maps", dependencies: ["Tiles"]),
  ])
```

Select an Xcode whose `xcrun swift build --help` lists `swiftbuild` under
`--build-system`. Exact links the slice for the device, Simulator or Mac that
you build for, and embeds it if the framework is dynamic. That slice must hold
a `.framework`. A dynamic one must also meet the requirements above.

The product that [`host.ios.widgetBundle`](https://exact.expo.dev/docs/reference/app-json/system-integration#your-own-widgetkit-extension)
names cannot use a binary target, even through a dependency. Give the widget
a product without one.

**Update a Mac app distributed outside the store**

For a direct release, put Sparkle’s `Sparkle.xcframework` under
`modules/updater/macos/SDK/Updates/`. Use the package above with `Updates`
in place of `Maps` and `Sparkle` in place of `Tiles`. Set your package’s
minimum system version, for example `platforms: [.macOS(.v13)]`. In
`Sources/Updates/Updates.swift`, keep the controller alive and let the
`present` call return before Sparkle opens a window.

```swift
import Foundation
import Sparkle

@MainActor public final class Updates {
  public init() {}
  private let controller = SPUStandardUpdaterController(
    startingUpdater: true, updaterDelegate: nil, userDriverDelegate: nil)
  public var ready: Bool { controller.updater.canCheckForUpdates }
  public func check() {
    DispatchQueue.main.async { [controller] in
      if controller.updater.canCheckForUpdates { controller.checkForUpdates(nil) }
    }
  }
}
```

In `modules/updater/module.contract`, declare the value and the operation.

```text
module:
  value canCheckForUpdates: bool
  present checkForUpdates() -> bool
```

In `modules/updater/macos/Updater.swift`, report whether the request was
scheduled. Sparkle handles the result.

```swift
import ExactAppModules
import ExactModules
import Updates

final class UpdaterModule: ExactModule {
  private let updates = Updates()
  var canCheckForUpdates: Bool { updates.ready }

  func checkForUpdates(context: CallContext, args: LocalUpdater_CheckForUpdatesArgs) async throws -> Bool {
    guard canCheckForUpdates else { return false }
    updates.check()
    return true
  }
}
```

Use the value to enable the command below About in the app menu.

```contract
use canCheckForUpdates, checkForUpdates from "local/updater"
component App:
  resource ready = canCheckForUpdates() as shape bool
  mutation requested as shape bool
  action check:
    send requested = checkForUpdates()
  view:
    button "Check for Updates…" -exact-menu="about" disabled=(!ready) press=check
```

Include the module, menu command and feed only in the direct build. Merge
these settings into `app.json` with your feed URL and the public key from
`generate_keys`. Set `SUEnableAutomaticChecks` explicitly so other checks
do not wait for an answer to the first automatic-check prompt.

```json
{
  "packages": ["local/updater"],
  "host": {"macos": {"infoPlist": {
    "SUFeedURL": "https://example.com/appcast.xml",
    "SUPublicEDKey": "your public key",
    "SUEnableAutomaticChecks": true
  }}}
}
```

Use `exact build macos --release --profile direct --sign-identity "<Developer ID Application identity>"`
to sign each helper, the framework and the app with the hardened runtime.
Add `--notary-profile "<keychain profile>"` to submit the app for notarization.

An Android AAR can supply compiled classes, resources and native libraries.
Approve the permissions it requests in `app.json` under `android.permissions`
and [its native code](#approve-native-code-in-an-android-library) under
`android.contributions`. The builder compiles resources with `aapt2`. Check
resource names for conflicts across packages. Libraries can repeat a value, such
as a string, if their declarations are the same. They can also declare a
`declare-styleable` of the same name, and the app gets one with the attributes
of all.
Files in `res/raw` and its qualified variants can also have no extension or end in `.binarypb` or `.glsl`.

The builder collects the nonempty files `third_party_licenses.txt`,
`LICENSE`, `LICENSE.txt`, `NOTICE` and `NOTICE.txt` at the root of an AAR
in the app’s `ExactNotices.txt` asset. Each distinct text appears once,
under the name of the first archive that supplies it. To display the
licenses, read the asset with Android’s `AssetManager.open` method.
The builder omits the asset when no library supplies license text.

An AAR cannot raise the app's minimum Android API. The default is 29.
If your library needs Android 11 and you can drop support for Android 10,
set `host.android.minSdkVersion` to the integer `30` in `app.json`.
A `tools:overrideLibrary` in an AAR does not change this. The builder
checks the minimum of each library, also of the ones that it names.

```json
{
  "host": {
    "android": {
      "applicationId": "org.example.shop",
      "minSdkVersion": 30
    }
  }
}
```

Choose an API from 29 through 36 that the installed NDK supports.
Write an integer without a decimal point. Apps with an embedded game
world default to 33 and require at least 30. The app sets the target with
`host.android.targetSdkVersion` (36 by default, or 37). An AAR cannot change it. Omit `android:targetSdkVersion` from your module’s own
manifest fragment. Without NDK metadata, `exact check` checks the declared
minimum against the API bounds alone.
On Windows, restage the host pack after changing the minimum.
If a library needs a higher API than the app supports, select a compatible
version of the library or raise the app minimum and rebuild.

### Run a provider in Rust on the web

Write this line in the module’s `web/index.ts`. The build then compiles
`rust/lib.rs` to WebAssembly, and Contract and `app.ts` call the module as on the
other hosts.

```ts
export * from "exact:rust";
```

The provider runs in a worker, so the page stays responsive while it works. It
keeps its fields until the page closes or reloads, and it has nothing but its
own memory, of at most 256 MiB:

- `context.data_dir()` does not exist. In a provider that also runs elsewhere,
  put the code that uses it under `#[cfg(not(target_family = "wasm"))]`, and
  write what the web does under `#[cfg(target_family = "wasm")]`.
- Files and network requests of the standard library return the error
  `Unsupported`. `Instant::now`, `SystemTime::now`, `thread::spawn` and
  `thread::sleep` panic.
- A panic hook of the provider has to call the hook that `panic::take_hook`
  returns. Otherwise the console does not get the text of the panic.
- A crate must not import JavaScript. The build names the import of one that
  does. Turn off the crate feature that needs it, often named `js`.
- `context.cancelled()` stays `false` while a call runs. The call completes and
  its answer is dropped. A cancelled call that still waits never starts.
- A panic, memory that runs out, or a call that runs for 60 seconds while the
  page shows ends the module until the page reloads.

To give Rust the time or data from the network, wrap the import. This module
declares `read due(now: number) -> number`, and its web provider ignores the
argument of the app:

```ts
import { implementation as rust } from "exact:rust";

export function implementation() {
  const module = rust();
  return { ...module, due: (_, context) => module.due({ now: Date.now() }, context) };
}
```

### Answer while other calls run

A call that takes long holds up the module's next call. Give its work to
`context.later` and return what that gives:

```rust
fn import(&mut self, context: &Context, args: ImportArgs) -> Result<f64, String> {
    let rows = self.rows.clone();
    context.later(move |cancelled| {
        let mut count = 0.0;
        for line in std::fs::read_to_string(args.path).map_err(|e| e.to_string())?.lines() {
            if cancelled() {
                return Err("cancelled".into());
            }
            rows.lock().unwrap().push(line.to_owned());
            count += 1.0;
        }
        Ok(count)
    })
}
```

On macOS, Linux and Windows the work gets a thread of its own. Its result
answers the call. Share what it needs of the provider with an `Arc`, as `rows`
here. When the call is cancelled or the session ends, `cancelled()` answers
`true` and the page no longer gets the answer. A panic in the work fails that
call alone. On iOS, Android and the web the work runs before `later` returns,
so the module's next call still waits for it. A function that opens a stream
cannot use `context.later`. Send values through its `Sender` instead.

### Send a stream from Rust

On iOS, macOS, Android, Linux and Windows, a provider in `rust/` can keep one
connection open and send what arrives to the page. Each subscription gets its
own sender. When a screen leaves, use that sender’s `on_close` hook to cancel
the subscription while other screens keep using the connection.

Declare the stream in `modules/room/module.contract`, with what happens when
messages arrive faster than the page takes them:

```text
type Message = { number: number, text: string }
module:
  stream messages(room: string): Message lossless(32)
  async post(text: string) -> unit
```

| Policy | When the page has not taken the values before |
|---|---|
| `lossless(32)` | `send` waits while 32 values wait. On iOS, macOS and Android one more can be on its way to the page. |
| `loss-tolerant(32)` | The oldest of 32 waiting values gives way. |
| `latest-value` | Only the newest value waits. The page takes one for each frame at most. |

In a native `windows/lib.rs` or `linux/lib.rs` provider, use
`sender.send_or_fail(value)` when waiting would block other readers. A
full lossless stream keeps its queued values and then reports `OverflowError`.
Drop the sender when this call returns `false`. To end the read for another
reason, call `sender.fail(reason)`.

In `modules/room/rust/lib.rs`, the function of a stream takes a `Sender`. Return
soon, because the module’s other calls wait for it, and send the values from a
thread. This provider reads lines from a server on your computer. An Android
device reaches it after `adb reverse tcp:7000 tcp:7000`.

```rust
use super::api::{Context, Message, MessagesArgs, Operations, PostArgs, Sender};
use std::{
    io::{BufRead, BufReader, Write},
    net::{Shutdown, TcpStream},
    thread,
};

const SERVER: &str = "127.0.0.1:7000";

#[derive(Default)]
pub struct Provider {
    connection: Option<TcpStream>,
}

impl Operations for Provider {
    fn messages(
        &mut self,
        _: &Context,
        args: MessagesArgs,
        sender: Sender<Message>,
    ) -> Result<(), String> {
        let connect = || {
            let mut connection = TcpStream::connect(SERVER)?;
            writeln!(connection, "join {}", args.room)?;
            Ok((connection.try_clone()?, connection.try_clone()?, connection))
        };
        let (writing, closing, reading) = connect().map_err(|e: std::io::Error| e.to_string())?;
        self.connection = Some(writing);
        // The thread waits for the socket, so closing the page has to end that wait.
        sender.on_close(move || {
            let _ = closing.shutdown(Shutdown::Both);
        });
        thread::spawn(move || {
            for (index, line) in BufReader::new(reading).lines().enumerate() {
                let Ok(text) = line else { break };
                let number = index as f64 + 1.0;
                if sender.send(Message { number, text }).is_err() {
                    break;
                }
            }
        });
        Ok(())
    }

    fn post(&mut self, _: &Context, args: PostArgs) -> Result<(), String> {
        let connection = self.connection.as_mut().ok_or("no room is open")?;
        writeln!(connection, "{}", args.text).map_err(|e| e.to_string())
    }
}
```

The page opens the stream as a resource, and other calls of the module run
while it is open:

```contract
use messages, post, Message from "local/room"

component App:
  resource message = messages(room="birds") as shape Message
  action greet:
    post(text="hello")
  view:
    column:
      if current(message):
        text `${message.number}: ${message.text}`
      button "Say hello" press=greet
```

When the page closes the resource, or the session ends, `send` fails and each
function given to `on_close` runs once. `closed()` says whether that has
happened. The stream ends when the last `Sender` is dropped, also by a panic in
its thread, and the resource keeps the last value. A stream has failed if it
ends without a value, if its function returns an `Err`, or if it sends an
infinite number or NaN.

Android 15 and later
[restrict the network](https://developer.android.com/about/versions/15/behavior-changes-all#background-network-access)
of an app that has left the screen. Its sockets close some seconds later, and
the stream above stays silent from then on. Open it only while the page shows,
so that it connects again when the user returns:

```contract
use messages, Message from "local/room"

type Page = { visibilityState: string }

component App:
  resource page = exactPage() as shape Page
  resource message = messages(room="birds") when page.visibilityState == "visible" as shape Message else empty()
  view:
    column:
      if current(message):
        text `${message.number}: ${message.text}`
```

### Read a stream in `app.ts`

On Linux and Windows, `app.ts` can read a stream of the app’s own module with
`for await`. The values can be `bytes`, or records with `bytes` in them, which
Contract cannot hold. This module sends binary messages:

```text
type Packet = { room: string, body: bytes }
module:
  stream packets(room: string): Packet lossless(8)
```

```rust
use super::api::{Context, Operations, Packet, PacketsArgs, Sender};
use std::thread;

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn packets(
        &mut self,
        _: &Context,
        args: PacketsArgs,
        sender: Sender<Packet>,
    ) -> Result<(), String> {
        thread::spawn(move || {
            for number in 0..13 {
                let packet = Packet { room: args.room.clone(), body: vec![number; 100] };
                if sender.send(packet).is_err() {
                    break;
                }
            }
        });
        Ok(())
    }
}
```

```ts
import { packets } from "local/link";

export async function received(room: string): Promise<number> {
  let size = 0;
  for await (const { body } of packets({ room })) size += body.length;
  return size; // 1300
}
```

Contract shows the answer with
`resource size = received("birds") as shape number`. The function answers once,
so return when you have what the page needs.

The loop takes one value at a time, and the policy of the stream decides what
happens to the others. Each loop opens the stream anew. Leaving the loop, a
return from the function or closing the page closes it, and then `send` fails
and the `on_close` hooks run. The loop ends with the stream, also when no value
came. If the provider answers with an `Err`, the loop throws an error with that
text.

One array can have at most 48 MiB, and must fit in the 64 MiB that `app.ts`
has. A longer one makes the loop throw an error that names the limit, and closes
the stream. iOS, macOS, Android and the web refuse to build an `app.ts` that
imports a stream, and `exact test` cannot run such a loop.

### Approve Android library declarations

Create `android/AndroidManifest.xml` at the app root. Copy the declarations
you accept from the selected libraries. Match their Android attributes.
The following example approves a service query and an optional feature,
then removes one library’s permission request.

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
          xmlns:tools="http://schemas.android.com/tools">
  <queries>
    <intent><action android:name="example.store.BIND"/></intent>
  </queries>
  <uses-feature android:name="android.hardware.wifi" android:required="false"/>
  <uses-permission android:name="android.permission.ACCESS_WIFI_STATE"
                   tools:node="remove" tools:selector="example.store"/>
</manifest>
```

A library query can name a package, a provider or an intent with one literal action.
Inside `<application>`, copy a `<meta-data>` with a literal value or an
[XML file](#name-an-xml-file-in-the-manifest), or a
private `<activity>` with a fully qualified class name, explicit
`android:exported="false"` and no children. An activity can also specify
`android:configChanges`, `android:launchMode`, `android:theme`,
`android:excludeFromRecents`, `android:stateNotNeeded` and
`android:visibleToInstantApps`. You can leave out `android:enabled="true"`
and an activity’s `android:fitsSystemWindows`, which change nothing.
Only requested declarations enter the app. A module’s own manifest
cannot approve a library. Besides permissions it can declare
[services of its own](#run-an-android-service-from-a-module), private
content providers and queries for `android.intent.action.TTS_SERVICE` and
`android.speech.RecognitionService`.

For a provider, copy its authority, export and enablement settings,
permissions, metadata and intent filters. Keep `${applicationId}` in
authorities and callback hosts so a package override also changes them.
It can stand alone or precede a suffix such as `.sync`. Each provider
needs a distinct authority after substitution.
On the application, copy `android:supportsRtl="true"` if the library requests it
and `android:appComponentFactory` if the library sets it, as AndroidX Core does
with `androidx.core.app.CoreComponentFactory`.

```xml
<application>
  <provider android:name="example.SyncProvider"
            android:authorities="${applicationId}.sync"
            android:exported="false">
    <meta-data android:name="example.mode" android:value="local"/>
  </provider>
</application>
```

To share a file from private storage, a module can declare a
[content provider](https://developer.android.com/guide/topics/providers/content-provider-creating)
in its own Kotlin package. Give the class a public constructor with no
arguments. For a module named `photos`, put the following element inside
`<application>` in both `modules/photos/android/AndroidManifest.xml` and
the app’s `android/AndroidManifest.xml`.

```xml
<provider android:name="exact.local.photos.PhotoProvider"
          android:authorities="${applicationId}.photos"
          android:exported="false"
          android:grantUriPermissions="true"/>
```

Only a private provider can set `android:grantUriPermissions="true"`.
To let the recipient read one file, attach its content URI to the intent
and set [`FLAG_GRANT_READ_URI_PERMISSION`](https://developer.android.com/training/secure-file-sharing/share-file).

A `<uses-library>` names a library that some devices have, such as
`androidx.window.extensions` on foldables. Copy it with its `android:required`.
Without the value `false`, only devices with that library can install the app.

An exported service, receiver, activity alias or enabled provider needs an
explicit permission. Only services that Exact generates for car screens,
media browsing and Wear updates from [app.json](../contract/reference/APP-JSON.md)
can omit it. If you have not approved a component, or your copy
differs, the error prints the element to add. Several libraries can declare
parts of one service, such as the entries of a component registry. Approve
one element that holds every part. Your copy of a service can also add
attributes that its library leaves out, such as `android:foregroundServiceType`,
and the `<property>` of a [`specialUse` service](#run-an-android-service-from-a-module).
The app gets them too. A value that a library sets has to match, so you cannot
add a second type to its `android:foregroundServiceType`. The app gets metadata
and intent filters only if a library declares them.

A service can have the `android:label` and `android:icon` that the system
shows for it. The label is a text or a `@string/` name. The icon is a
`@drawable/` or `@mipmap/` name of a library, or a `@android:drawable/` name.
Set both on a
[Quick Settings tile](https://developer.android.com/develop/ui/views/quicksettings-tiles),
because a tile without them shows the app's name and icon to the person who
adds it. Declare this one in the manifest of the module `glance` and in the app's:

```xml
<service android:name="exact.local.glance.BackTile"
         android:exported="true"
         android:icon="@android:drawable/ic_menu_revert"
         android:label="Go back"
         android:permission="android.permission.BIND_QUICK_SETTINGS_TILE">
  <intent-filter>
    <action android:name="android.service.quicksettings.action.QS_TILE"/>
  </intent-filter>
</service>
```

A library can write `tools:node="merge"`, which is the default, and
`tools:ignore` and `tools:targetApi`, which only lint reads. The build refuses
any other `tools:` attribute of a library and names its element.

AndroidX declares a permission under `${applicationId}` with the protection
level `signature`. Only your app can hold it. Copy the `<permission>` element.
It also approves the request for it, which needs no entry in `app.json`.

Approve the target of an activity alias as an
activity. An exported activity must have an intent filter. Copy its actions,
categories and any scheme and host pairs. If the activity declares a theme,
copy the full reference, such as `@style/Auth` or
`@android:style/Theme.Translucent.NoTitleBar`. Keep library callback schemes
out of the app’s `protocol_handlers` so each link has one recipient.

Use literal metadata values under `androidx.startup.InitializationProvider`.
The value `androidx.startup` identifies an initializer by its class name.
Providers, receivers, services and initializers need a public no-argument
constructor.
To omit Profile Installer, remove its provider contribution and receiver with
`tools:selector="androidx.profileinstaller"`. Remove the provider from
`androidx.startup` only if no other selected library still declares it.

A removal must match one declaration. It can also drop a component that Exact
refuses, such as an exported service without a permission. Copies of the same
AAR count once.
Use the library manifest’s package as `tools:selector` to distinguish
libraries. Omit the selector for a unique match in an AAR without a
package. Required features cannot be removed.

To keep an independent app permission, declare it in this file without
the marker and approve it in `app.json` under `android.permissions`.
Android grants the permission to the whole app, including its libraries.
To prompt with `context.requestPermission` after removing a library’s
request, add the same `<uses-permission>` to the calling module’s
`modules/<slug>/android/AndroidManifest.xml` and call from a `present`
operation.

Run `exact check android` or `exact build android --plan` to check selected
module manifests and adjacent AARs and JARs. Archive inspection requires
`python3`. Neither command runs Gradle. A full build also checks the libraries
Gradle produces and resolves any remaining removals. An AAR can hold AIDL
files that only declare its own classes as parcelable, not interfaces. The
builder leaves out a library’s baseline profile, which speeds up launches but
changes no behavior.

The files that an AAR has under `assets/` go into the app at the same paths and
need no approval. The build refuses two libraries with different files at one
path, and a path that Exact uses itself, such as `assets/app.plan`.

### Approve native code in an Android library

An AAR can carry compiled C or C++ code under `jni/`. Approve each file for
`arm64-v8a` in `app.json`. Name a library from Gradle by its Maven coordinate
with the version, and an AAR in the module by its path there.

```json
{
  "android": {
    "contributions": {
      "org.maplibre.gl:android-sdk-opengl:13.6.1": [
        "jni/arm64-v8a/libmaplibre.so"
      ],
      "android/meter.aar": ["jni/arm64-v8a/libmeter.so"]
    }
  }
}
```

If an approval is missing, `exact check android` or the build prints the name
and the entry to add. Native code runs with every permission of the app.

An app with native code from a library or a
[Rust provider](#write-a-provider-in-rust) runs on 64-bit Arm only. The build
refuses that code when it builds for `armeabi-v7a`. Leave out
[`host.android.abis`](https://exact.expo.dev/docs/reference/app-json/identity-and-install),
or set it to the default, `["arm64-v8a"]`.

The builder skips a library's files for other processors, and `prefab/`,
which only C++ builds use. Each approved file must support [16 KB pages](https://developer.android.com/guide/practices/page-sizes).
It can load the [NDK libraries](https://developer.android.com/ndk/guides/stable_apis)
of Android 10 and other approved files. Two libraries can include the same
file, such as `libc++_shared.so`, only if the bytes match.

The shrinker keeps `native` methods in every Android library. If native code
finds another class or method by name, keep it with a consumer rule.

### Keep Android classes used through reflection

Every Android library gets the rules of Android's default configuration. They
keep `values()` and `valueOf` of enums, `CREATOR` of parcelables, the setters
and getters of views, methods for `onClick` in layouts, methods marked
`@JavascriptInterface`, and everything marked `@Keep` from
`androidx.annotation`.

Ship consumer rules in the AAR’s `proguard.txt` or under `META-INF/proguard/`
in a JAR. For example, a library that calls `Bridge.ping` by name can keep
the class and that method with this rule.

```proguard
-keep class example.bridge.Bridge {
    public static java.lang.String ping();
}
```

Selecting the library approves its rules. A rule and its `-if` condition
can match the classes of the library, of the libraries that it depends on
and of those that use it. The provider Kotlin of your modules uses every
library. A locked Gradle project names the dependencies. An adjacent AAR
or JAR names none, so it counts as using every library of its module and
as used by them. A rule never matches a class of the Exact host.

Exact replaces each class pattern with the names that it matches there. A
class name can refer to a wildcard in the class name or in a type of the
condition, such as `<1>JsonAdapter`. The build leaves out these rules:

- A rule that matches no class. The build prints its archive, file and line.
- An `-assumenosideeffects`, `-assumevalues` or other `-assume…` rule. It only
  lets R8 remove more code, and R8 also applies it to superclasses and
  subclasses outside the library.
- An `-identifiernamestring` or `-keeppackagenames` rule. Both serve a build
  that renames classes, and Exact renames no class.
- `LineNumberTable`, `SourceFile` or a name that is no attribute in
  `-keepattributes`. R8 keeps line numbers without a rule.

`assets/ExactKeep.json` in the APK lists the rules of the last three kinds.

Exact refuses an app-wide switch, a file include or a request to write
output and reports the archive, file and line. It also refuses
`-keepattributes` with `SourceDebugExtension`, `LocalVariableTable`,
`LocalVariableTypeTable` or `StackMapTable`, or with a pattern that matches
one of them, such as `*`. Remove that option from the library’s consumer
rules.

For `ServiceLoader`, put the public provider’s binary name on a line in
`META-INF/services/<service binary name>`. Supply the service class and
a public no-argument constructor on the provider, and make the provider
implement the service. Exact does not check that. Exact combines providers
once per name and checks the descriptors and classes in the signed APK.

### Run an Android service from a module

Work that has to go on after the user leaves the app, such as recording a
track, needs a [foreground service](https://developer.android.com/develop/background-work/services/fgs).
Write the class in the module’s Kotlin package and declare it in the module’s
`android/AndroidManifest.xml`, here for `local/recorder`:

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <uses-permission android:name="android.permission.FOREGROUND_SERVICE"/>
  <uses-permission android:name="android.permission.FOREGROUND_SERVICE_LOCATION"/>
  <application>
    <service android:name="exact.local.recorder.RecorderService"
             android:exported="false"
             android:foregroundServiceType="location"/>
  </application>
</manifest>
```

The app decides. Copy the `<service>` element to the app’s own
`android/AndroidManifest.xml` and list the permissions in `app.json` under
`android.permissions`. If the copy is missing or differs, `exact check android`
prints the element to add.

Start the service from a `present` operation, while the app is visible:

```kotlin
suspend fun start(context: ExactModuleContext): String {
    if (!context.requestPermission("android.permission.ACCESS_FINE_LOCATION")) return "denied"
    val app = context.androidContext ?: return "unavailable"
    app.startForegroundService(Intent(app, RecorderService::class.java))
    return "started"
}
```

The service has to call `startForeground` with a notification within a few
seconds. Each [type](https://developer.android.com/develop/background-work/services/fgs/service-types)
has its own permission. Google Play asks for the reason that an app uses it.

If the module also [records on iOS](#record-a-route-on-ios), its
`module.contract` requires `geolocation` and `geolocation.background-updates`.
The same two `grants` in `app.json` then cover both hosts. On Android they
approve no service or permission: keep the app’s copy of the `<service>` and
the list in `android.permissions`. `exact check android` refuses such a module
if neither it nor a library declares a service of the type `location`. A module
for Android alone can leave out both requirements.

A service of the type `specialUse` states its use in a
[`<property>`](https://developer.android.com/develop/background-work/services/fgs/service-types#special-use).
Write it in the app’s copy. If the module’s element has it too, the texts have
to match:

```xml
<service android:name="exact.local.recorder.RecorderService"
         android:exported="false"
         android:foregroundServiceType="specialUse">
  <property android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE"
            android:value="Records the ride until the user stops it"/>
</service>
```

The text cannot be a resource such as `@string/reason` or contain a backslash.
Exact also accepts this property on a service that a library declares, and no
other `<property>`.

### Let Android Auto browse audio

Set `host.android.mediaBrowserService` in `app.json` to
`{ "name": "com.example.charge.Radio" }`. In a linked module’s `android/`
directory, add `Radio.kt`. This example lists one item when a client opens
the root.

```kotlin
package com.example.charge

import android.media.MediaDescription
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaSession
import dev.exact.media.CatalogService

class Radio : CatalogService() {
    override fun createSession() = MediaSession(this, "Radio")

    override fun children(parentId: String): List<MediaItem> {
        if (parentId != ROOT) return emptyList()
        val news = MediaDescription.Builder().setMediaId("news").setTitle("News").build()
        return listOf(MediaItem(news, MediaItem.FLAG_PLAYABLE))
    }
}
```

Import a call or view from the module in your app. Leave the service out
of both manifests. Only the generated service may declare the
`android.media.browse.MediaBrowserService` action. Exact generates the browser filter and adds `media` to
the Android Auto descriptor. You can also declare car screens.

The [media browser](https://developer.android.com/media/legacy/audio/mediabrowserservice)
accepts the app itself, platform-signed callers on the system UID, and the
pinned signers of Android Auto and the automotive templates host. The first
accepted connection creates the session. The service releases it on destruction.
For playback, set a `MediaSession.Callback` on that session and handle
`onPlayFromMediaId` for the IDs you list. Return children from memory since
Android calls `children` on the main thread.

### Name an XML file in the manifest

Android reads some settings from an XML file that a `<meta-data>` names, such as
those of an
[accessibility service](https://developer.android.com/guide/topics/ui/accessibility/service#service-config).
Put the file under `res/xml/` in an Android library of the module and name it in
both copies of the `<service>`:

```xml
<service android:name="exact.local.assist.AssistService"
         android:exported="true"
         android:permission="android.permission.BIND_ACCESSIBILITY_SERVICE">
  <intent-filter>
    <action android:name="android.accessibilityservice.AccessibilityService"/>
  </intent-filter>
  <meta-data android:name="android.accessibilityservice"
             android:resource="@xml/assist"/>
</service>
```

A `<meta-data>` of the application can name a file too. Android Auto shows the
[message notifications](https://developer.android.com/training/cars/communication/notification-messaging)
of an app whose descriptor says `<automotiveApp><uses name="notification"/></automotiveApp>`.
Write the element inside `<application>` in the library's manifest and in the
app’s `android/AndroidManifest.xml`:

```xml
<meta-data android:name="com.google.android.gms.car.application"
           android:resource="@xml/automotive_app_desc"/>
```

The app approves the exact `@xml/<name>` in its manifest for a locked
dependency or an AAR that ships beside the module’s Kotlin files or is
built by its Gradle project. Only application and service metadata can use
`android:resource`. An app with [car screens](#show-screens-on-android-auto)
or a [media browser](#let-android-auto-browse-audio) uses the descriptor the build writes for it.

### Show screens on Android Auto

Android Auto shows an app's
[Car App Library](https://developer.android.com/training/cars/apps) templates.
Write them in Kotlin in one of the app's modules, here for `local/stations`,
and name the service in `app.json`:

```json
{ "host": { "android": { "carAppService": {
  "name": "com.example.charge.ChargeCarService", "category": "POI", "minCarApiLevel": 1
} } } }
```

`category` is `POI`, `NAVIGATION`, `WEATHER`, `IOT` or `MEDIA`. Android
deprecates `CHARGING` and `PARKING`, so write `POI` for both.

The class goes in `modules/stations/android/ChargeCarService.kt` and extends
`dev.exact.car.PoiCarAppService`, whatever the category:

```kotlin
package com.example.charge

import android.content.Intent
import androidx.car.app.CarContext
import androidx.car.app.Screen
import androidx.car.app.Session
import androidx.car.app.model.Action
import androidx.car.app.model.Pane
import androidx.car.app.model.PaneTemplate
import androidx.car.app.model.Row
import androidx.car.app.model.Template
import dev.exact.car.PoiCarAppService
import java.io.File

class ChargeCarService : PoiCarAppService() {
    override fun onCreateSession(): Session = object : Session() {
        override fun onCreateScreen(intent: Intent): Screen = Station(carContext)
    }
}

private class Station(context: CarContext) : Screen(context) {
    override fun onGetTemplate(): Template {
        val file = File(carContext.filesDir, "station.txt")
        val name = if (file.exists()) file.readText() else "No station saved"
        return PaneTemplate.Builder(Pane.Builder().addRow(Row.Builder().setTitle(name).build()).build())
            .setTitle("Charge")
            .setHeaderAction(Action.APP_ICON)
            .build()
    }
}
```

The build writes the exported service with its intent filter, the metadata and
the `automotive_app_desc.xml` resource. It adds the permission
`androidx.car.app.MAP_TEMPLATES` for `POI` and
`androidx.car.app.NAVIGATION_TEMPLATES` for `NAVIGATION`. The app has to import
a call or a view of the module.

**The library.** Add `androidx.car.app:app-projected:1.7.0` to the module's
[Gradle library](#lock-a-gradle-library), and copy what it declares to the
app's `android/AndroidManifest.xml`, or remove it there, as for
[any library](#approve-android-library-declarations). Without the library,
`exact check android` names it.

**Who can bind.** Any app on the phone can find the service. The base class
admits the [hosts that Google lists](https://developer.android.com/training/cars/apps#host-validation)
and refuses every other caller before `onCreateSession` runs. This includes
calls from the app's own UID. Only a debuggable build admits any host.
The class cannot override `createHostValidator`,
`onBind`, `onUnbind`, `onCreate` or `onStartCommand`. Android creates the service before it
knows the caller, so keep its constructor and properties empty and set up state
in the `Session`.

**The data.** The car screens run without an Exact session, also when the app
is not open. They cannot show Contract views or read the app's state. Read the
data in Kotlin, for example from a file that a call of the module wrote:

```kotlin
suspend fun save(context: ExactModuleContext, name: String): String {
    val app = context.androidContext ?: return "unavailable"
    File(app.filesDir, "station.txt").writeText(name)
    return name
}
```

### Lock a Gradle library

To use a Gradle library, keep the Kotlin adapter alongside a standalone
`android/SDK/` project. Supply a Java library or an Android library with
a release variant, settings and build files, `gradle.lockfile` and
`gradle/verification-metadata.xml`. Enable
`dependencyLocking { lockAllConfigurations() }`. With the project's
Gradle and JDK installed, generate the lock and checksums from the SDK
directory. For a Java library use the following command.

```sh
gradle --write-locks --write-verification-metadata sha256 assemble dependencies --configuration runtimeClasspath
```

For an Android library use `assembleRelease` and `releaseRuntimeClasspath`.
Review and check in the pins. Exact invokes Gradle offline on a copy of
the selected inputs. Warm the cache or include a local Maven repository
in the SDK. All build profiles use the same locked release selections.

An app has one Kotlin standard library, the one of the compiler that builds
it. The Android Gradle plugin asks for its own version, and a library can ask
for a newer one. In an Android library's `build.gradle`, set the version that
`kotlinc -version` prints:

```groovy
kotlin { coreLibrariesVersion = '2.1.20' }
dependencies {
    constraints {
        api('org.jetbrains.kotlin:kotlin-stdlib') { version { strictly '2.1.20' } }
    }
}
```

Align the versions and checksums of shared libraries. If two JARs define a
class, keep one copy or share
the same JAR byte for byte, as the Stocktake camera and labels providers do.

**Share the language model's dependencies.** If a local SDK and
`@exact/language-model` need different versions of AndroidX, resolve them
together in one selected module's `android/SDK/`. Copy
[`build.gradle`](packages/language-model/android/prompt/build.gradle) and
[`settings.gradle`](packages/language-model/android/prompt/settings.gradle)
there. Put your extra dependencies in `sdk.gradle` beside them. The
project already requests ML Kit and Android coroutines.

```groovy
dependencies {
    runtimeClasspath 'androidx.credentials:credentials:1.6.0'
    runtimeClasspath 'androidx.credentials:credentials-play-services-auth:1.6.0'
    runtimeClasspath 'com.google.android.libraries.identity.googleid:googleid:1.2.0'
    runtimeClasspath 'com.revenuecat.purchases:purchases:11.11.1'
    runtimeClasspath 'androidx.media3:media3-transformer:1.11.2'
}
```

If the app also uses Exact's maps or push package, set `partner=maps`,
`partner=push` or `partner=both` in `gradle.properties`. For immediate
passkey sign-in set `passkeys=immediate`. For account change signals
set `passkeys=signal` instead.

In `android/SDK/`, lock both configurations in one run.

```sh
gradle --write-locks --write-verification-metadata sha256 dependencies
```

Check the report for `FAILED` even if Gradle exits successfully. If the SDK
requests a different version of a direct package dependency, align the
request with the version in `build.gradle` and run the command again.
Keep metadata verification enabled without trusted artifact exemptions.

Review and commit the project, lock and checksums. Gradle selects the
versions on `runtimeClasspath`. The `exactLanguageModel` rows give Exact
the part of that lock the standard packages use. The local module still
needs the app's approval for its permissions and manifest entries.
Regenerate both configurations when the SDK or the selected packages change.

For maps or push, also [approve the native libraries](#approve-native-code-in-an-android-library)
in `app.json` under `android.contributions`. Use the coordinates in
`gradle.lockfile`. For example, an app with both packages and DataStore
1.2.0 approves these two entries.

```json
{
  "org.maplibre.gl:android-sdk-opengl:13.6.1": ["jni/arm64-v8a/libmaplibre.so"],
  "androidx.datastore:datastore-core-android:1.2.0": ["jni/arm64-v8a/libdatastore_shared_counter.so"]
}
```

## Pin Swift dependencies

If two modules depend on remote Swift packages, resolve them together.
Running `swift package resolve` inside one SDK sees only its dependencies.
SwiftPM ignores that SDK's lock when building the app. Exact builds the
selected products together for each target. Both iOS and macOS read
`modules/Package.resolved` with automatic resolution disabled.

Set the minimum OS each library supports in its `Package.swift`. For
example, a package using SQLiteData 1.13.0 can declare
`platforms: [.iOS(.v16), .macOS(.v13)]`. SwiftPM builds each dependency
at its own minimum. The provider and app keep the app’s `minimumOS`,
which must be high enough to use the selected products.

To create the shared lock, give SwiftPM one temporary package that
depends on every selected product. Start with an empty `.exact/SwiftPins/`
in your app and save this as `.exact/SwiftPins/Package.swift`. Replace
the paths and product names with yours.

```swift
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
  name: "SwiftPins",
  dependencies: [
    .package(path: "../../modules/books/ios/SDK/BookKit"),
    .package(path: "../../modules/labels/ios/SDK/LabelKit")
  ],
  targets: [
    .target(name: "SwiftPins", dependencies: [
      .product(name: "BookKit", package: "BookKit"),
      .product(name: "LabelKit", package: "LabelKit")
    ])
  ]
)
```

Here the `macos/SDK/` packages require the same dependencies as their
`ios/SDK/` counterparts, so each product appears once. Include any
macOS-only products with their `macos/SDK/` paths. A shared dependency
needs a version that satisfies both platforms.

Run this from the app directory to create the lock or refresh it after
a manifest change. SwiftPM keeps existing pins that still satisfy the
requirements. If resolution fails, the app's lock stays untouched.

```sh
(
  set -e
  pins=.exact/SwiftPins
  mkdir -p "$pins/Sources/SwiftPins"
  touch "$pins/Sources/SwiftPins/Anchor.swift"
  if [ -f modules/Package.resolved ]; then
    cp modules/Package.resolved "$pins/"
  fi
  xcrun swift package --package-path "$pins" resolve
  cp "$pins/Package.resolved" modules/
)
```

To [update dependencies](https://docs.swift.org/main/documentation/packagemanagerdocs/resolvingpackageversions/)
within the declared ranges, replace `resolve` with `update`. To request an
update for one package, use its `identity` from the lock, for example
`update pagestore`.

Review and commit `modules/Package.resolved` with the SDK manifests.
Leave `.exact/SwiftPins/` out of version control. From a clean checkout,
run `exact build ios --sdk simulator` and `exact build macos`. Both builds
should use the committed pins without changing the lock.

## Reuse a Swift package result

On iOS and macOS, a provider must return the Swift type Exact generates
from `module.contract`. A package type with the same fields is a different
Swift type. For a small, one-shot query, use `Codable` to convert the
result without writing another struct or copying each field by hand.
This costs one extra JSON encode and decode per call.

Suppose your `Lexicon` package uses SQLiteData and returns this row.

```swift
import Foundation
import SQLiteData

@Table("words")
public struct WordSummary: Codable, Sendable {
  public let id: String
  public let spelling: String
  public let reading: String?
  public let due: Date?
  public let day: String
}
```

Keep the database and query in the package. Inside
`public func lookup(id: String) async throws -> WordSummary`, use the
package's open database and its error for a missing row.

```swift
return try await database.read { db in
  guard let row = try WordSummary.find(id).fetchOne(db) else {
    throw LookupError.missing
  }
  return row
}
```

Add `"local/words"` to `packages` in `app.json`. Give the reply a distinct
name in `modules/words/module.contract`.

```text
type WordReply = { id: string, spelling: string, reading: string?, due: number?, day: string }

module:
  async lookup(id: string) -> WordReply
```

Put `Package.swift` in `modules/words/apple/SDK/Lexicon/`. Both platforms
build the `Lexicon` library for their own destination. A migration edit
requires a new binary on both. Keep iOS-only code in `ios/` to leave
the Mac receipt unchanged. Give each product one directory per build. [Pin its dependencies](#pin-swift-dependencies)
in `modules/Package.resolved`. For C imports such as `GRDBSQLite`, select
an Xcode whose `xcrun swift build --help` lists `swiftbuild` under
`--build-system`. Exact reads the module maps and header paths from
Swift Build’s `manifest.pif` and passes them to Swift.
Use the same provider in `modules/words/apple/Words.swift` on both hosts.
With Swift Build, the provider can also use macros from selected
dependencies. For example, if `Lexicon` depends on the `SQLiteData`
product, write `import SQLiteData` and use `#sql` directly in
`Words.swift`. Swift runs the macro on the build Mac. The executable
stays out of the app bundle.

```swift
import ExactAppModules
import struct ExactModules.CallContext
import Foundation
import Lexicon

final class WordsModule: ExactModule {
  func lookup(
    context: CallContext, args: LocalWords_LookupArgs
  ) async throws -> WordReply {
    let word = try await Lexicon.lookup(id: args.id)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .millisecondsSince1970
    let data = try encoder.encode(word)
    return try JSONDecoder().decode(WordReply.self, from: data)
  }
}
```

In `app.ts`, add `import { lookup } from "local/words"` and call
`await lookup({ id: "1" })` inside an async function. Check that the
package's JSON keys and types match the declaration. Swift's decoder
ignores extra keys.

Use Unix milliseconds for an instant. Foundation’s default encodes midnight
UTC on 2001-01-01 as `0`. That number decodes successfully but displays
1970-01-01. With the encoder above, `due` is `978307200000` and
`formatDate(978307200000, 0, "iso")` returns `"2001-01-01"`. Unwrap
`due` with `match` before calling `formatDate`. Keep a calendar day such
as `"2024-02-29"` in `day` as a `YYYY-MM-DD` string so a time zone change
cannot shift it.

For `{"id":"1","spelling":"猫","day":"2024-02-29"}`, Swift decodes both
`reading` and `due` as `nil`. Exact sends both keys with `null`. A reading
of `"ねこ"` passes through unchanged. A missing `id`, `spelling` or `day`
throws `DecodingError.keyNotFound`.

When saving a `WordReply` back to Swift, set the matching strategy on
the decoder that constructs the package row.

```swift
let decoder = JSONDecoder()
decoder.dateDecodingStrategy = .millisecondsSince1970
let word = try decoder.decode(WordSummary.self, from: JSONEncoder().encode(reply))
```

### Stream a Swift fetch model

On iOS and macOS 26 or later, expose one [SQLiteData model per window](https://exact.expo.dev/docs/platforms/macos#open-a-persistent-store-while-windows-load).
Set each target's `minimumOS` to `"26.0"`. If you put the example's
`WordKit` in `SDK/WordKit/`, declare `platforms: [.iOS("26.0"), .macOS("26.0")]`
in its `Package.swift`. [Pin the dependencies](#pin-swift-dependencies)
and let SwiftPM build them at their own minimums. This lets
`PerceptionCore` 2.0.12 use `Bindable`, which is obsolete on iOS 17 and
macOS 14. Add `"local/words"` to `packages` and start the account before
creating the providers.

Use this declaration in `modules/words/module.contract`.

```text
type WordPage = { rows: string[], total: int, loading: bool, readFailed: bool, failedAttempt: int }
module:
  stream words: WordPage latest-value
  async retryOpen(attempt: int) -> bool
  async addWord(word: string) -> bool
```

Use the generated initializer to convert each snapshot. In
`modules/words/apple/Words.swift`, capture the login once. A delayed
write from this window must never reach the next login.

```swift
import ExactAppModules
import struct ExactModules.CallContext
import WordKit

final class WordsModule: ExactModule {
  private weak var account = Account.current
  private var output: AsyncStream<WordPage>.Continuation?

  func words(context: CallContext) -> AsyncStream<WordPage> {
    output?.finish()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      output = continuation
      guard let account else { return continuation.finish() }
      account.observe(continuation, makePage: WordPage.init)
    }
  }

  func retryOpen(context: CallContext, args: LocalWords_RetryOpenArgs) async throws -> Bool {
    guard let account else { throw CancellationError() }
    return account.retry(args.attempt)
  }

  func addWord(context: CallContext, args: LocalWords_AddWordArgs) async throws -> Bool {
    guard let account else { throw CancellationError() }
    try await account.insert(args.word)
    return true
  }

  override func destroy() {
    output?.finish()
    output = nil
  }
}
```

Mount one resource per window. Closing it cancels the reader through
`onTermination`. A fast open can replace the loading snapshot before
the first frame, so also check `current(page)`.

```contract
use WordPage, words, retryOpen, addWord from "local/words"

component App:
  resource page = words() as shape WordPage
  mutation retried as shape bool
  mutation added as shape bool
  action retry:
    send retried = retryOpen(attempt=page.failedAttempt)
  action add:
    send added = addWord(word="oak")
  view:
    column:
      if !current(page) || page.loading:
        text "Loading"
      elif page.failedAttempt > 0:
        button "Retry" press=retry disabled=pending(retried)
      else:
        text `Total: ${page.total}`
        text page.rows.slice(0, 50).join(" ")
        if page.readFailed:
          text "Read failed"
        button "Add oak" press=add
      if failed(added) || failed(retried):
        text "Action failed"
```

### Share one observation between a list and its count

Resources that read a `latest-value` stream with the same arguments share one
call of your provider and take each value together. This holds on iOS, macOS,
tvOS, Android, Windows and the web, and in `exact test`. Linux has no module
streams. The list and the count below both ask for every bird, so Exact calls
`observeDeck` once. A search gives the list a call of its own, and the count
keeps the first one. The first call ends when neither reads it.

Declare the stream in `modules/cards/module.contract`.

```text
type DeckPage = { rows: string[], count: int }
module:
  stream observeDeck(deck: string, search: string): DeckPage latest-value
```

Observe the database in `modules/cards/apple/Cards.swift`. `Deck.pages` stands for
a query of your own that returns an `AsyncSequence`. Cancel the observation in
`onTermination`.

```swift
import ExactAppModules
import struct ExactModules.CallContext

final class CardsModule: ExactModule {
  func observeDeck(context: CallContext, args: LocalCards_ObserveDeckStreamInput)
    -> AsyncThrowingStream<DeckPage, any Error>
  {
    AsyncThrowingStream(bufferingPolicy: .bufferingNewest(1)) { output in
      let observation = Task {
        do {
          for try await page in Deck.pages(args.deck, search: args.search) {
            output.yield(DeckPage(rows: page.rows, count: Int64(page.count)))
          }
          output.finish()
        } catch {
          output.finish(throwing: error)
        }
      }
      output.onTermination = { _ in observation.cancel() }
    }
  }
}
```

On the web and Android the query lives in the provider of that host, and the
page stays the same. Exact ends a call that no resource reads any more, for
example after the search changed, and drops a value or an error that still comes
from it.

In `modules/cards/web/index.mjs`, `deckPages` stands for a query of your own that
is an async iterable and ends when `signal` aborts.

```js
export async function* observeDeck({deck, search}, {signal}) {
  for await (const page of deckPages(deck, search, signal)) {
    yield {rows: page.rows, count: page.count}
  }
}
```

In `modules/cards/android/Cards.kt`, `openPages` stands for a query of your own.
Its `next` suspends until the rows change and returns `null` at the end. The
providers of an app share one thread, so a query that blocks it holds up the next
search too.

```kotlin
package exact.local.cards

import exact.android.ExactModuleContext

suspend fun observeDeck(
    context: ExactModuleContext, deck: String, search: String, emit: suspend (DeckPage) -> Unit,
): DeckPage {
    val pages = openPages(deck, search)
    context.onStop { pages.close() }
    var last = checkNotNull(pages.next())
    while (true) {
        emit(last)
        last = pages.next() ?: return last
    }
}
```

Give each part of the page its own resource.

```contract
use DeckPage, observeDeck from "local/cards"

component App:
  state search = ""
  state counted = true
  resource page = observeDeck(deck="birds", search=search) as shape DeckPage
  resource all = observeDeck(deck="birds", search="") when counted as shape DeckPage else empty()
  action close:
    counted = false
  action again:
    refresh page
  view:
    column:
      input bind=search aria-label="Search"
      if counted:
        text `${all.count} cards`
        button "Hide the count" press=close
      if failed(page):
        button "Try again" press=again
      for row in page.rows key=row:
        text row
```

- The list and the count never show different values of one call, and a
  resource that waits for them to agree is not closed in between.
- A resource that joins a running call shows its latest value at once.
- An error reaches every resource that reads the call. `refresh` then opens a new
  call for the resource that you name.
- While a call runs, `refresh` replaces it for every resource that reads it. The
  others keep their value until the new call answers.
- A `lossless(n)` or `loss-tolerant(n)` stream is never shared.
- In a test, one [`answer events`](https://github.com/expo/exact/blob/main/docs/site/pages/testing.md#answer-a-stream)
  for either resource answers both.

Give each lossless sample a sequence number. Two packets can carry the
same bytes. A task keyed by the bytes would see only one change. For
example, declare this stream in `modules/meter/module.contract`.

```contract
type Packet = { seq: int, hex: string }
module:
  stream samples: Packet lossless(32)
```

Key the task by sequence and gate it on `current(packet)` so that it runs
only on a live reading. Each value gets its own turn. Its immediate
`change` actions run before the next value or error, even at the same
millisecond. The page can draw the result once for the burst. A delayed
task still restarts when its key changes.

```contract
use samples, Packet from "local/meter"
component App:
  resource packet = samples() as shape Packet
  state log = ""
  task collect when current(packet) key=packet.seq:
    change(record)
  action record:
    log = log + packet.hex
  action reconnect:
    refresh packet
  view:
    column:
      text log testId="log"
      text (failed(packet) ? "Disconnected" : "Receiving") testId="status"
      button "Reconnect" testId="again" press=reconnect
```

Packets numbered 1, 2 and 3 with values `0048`, `0048` and `0049` leave
`004800480049` in the log. A disconnect or overflow follows the values
already accepted. A refresh retires the old call and its pending replies.

### Rebuild the Swift adapter with the app

On iOS and macOS, a precompiled library can own the query and return
`Lexicon.WordSummary` through its own interface. Keep references to
generated types in `modules/words/apple/Words.swift`. The 1.x guarantee for
generated Swift covers rebuilding that source with the app. Only an
explicitly versioned external interface can carry a binary guarantee.

For a live list that needs just three fields, use this smaller reply
in place of the dated one.

```text
type WordReply = { id: string, spelling: string, reading: string? }
type LeftResult = { items: WordReply[] }
```

In the Swift provider, declare that the package row supplies the fields
of the reply. List `WordReply.Fields` directly on the row or its extension.
On iOS and macOS, Exact generates the protocol and initializer under
the same `#if` conditions as the conformance. If your provider already
declares a type named `Fields` in an extension of `WordReply`, Exact
leaves that type and your initializer in place.

```swift
extension Lexicon.WordSummary: WordReply.Fields {}

func page(_ rows: [Lexicon.WordSummary]) -> LeftResult {
  let items = rows.map(WordReply.init)
  return LeftResult(items: items)
}
```

Swift checks every name and type, even if you add a nullable field to
the reply. The initializer reads only the declared fields and skips the
intermediate JSON conversion. Private columns stay in the library.
The generated encoder sends `null` for a `nil` reading. For an `Int64` ID
declared as `id: int`, the encoder rejects values outside ±9,007,199,254,740,991.

If the row calls the spelling `headword`, supply the missing property in
the same extension. For a nested record or enum, return the generated
type. For example, suppose the reply also declares `detail: Detail`
and `status: Status`, with these types.

```text
type Detail = { meaning: string }
enum Status = "active" | "archived"
```

If the row stores a definition and an archive flag, use this extension
instead. The computed properties must be public because the package row
and the protocol are public.

```swift
extension Lexicon.WordSummary: WordReply.Fields {
  public var spelling: String { headword }
  public var detail: Detail { Detail(meaning: definition) }
  public var status: Status { archived ? .archived : .active }
}
```

You can still use the labeled initializer for a custom conversion.

If the reply also has a string property named `Fields`, use a typed key
path after opting in. Write `let key: KeyPath<WordReply, String> = \.Fields`
so Swift resolves the property even when it sees the nested protocol.

If a package schema adds an **omittable** `tag`, the same call to
`LeftResult(items: items)` rebuilds with `tag` set to `nil`. The initializer
symbol changes to `init(items:tag:)`. A precompiled caller still needs the
old symbol. In a local `module.contract`, `tag: string?` is a required field
with a nullable value. Pass `tag: nil` explicitly there.

### Keep SQLiteData dependencies inside a static framework

To hide the package’s imports from the provider, build the query and
conversion together in a static framework. If you only need an earlier
deployment target, [declare it in the package](#pin-swift-dependencies)
and import `Lexicon` directly.

Create `WordReader/` next to `Lexicon/`. In `WordReader/Package.swift`,
enable library evolution so the public interface can omit the internal
import.

```swift
// swift-tools-version: 6.1
import PackageDescription

let package = Package(
  name: "WordReader",
  platforms: [.iOS(.v16), .macOS(.v13)],
  products: [.library(name: "WordReader", type: .static, targets: ["WordReader"])],
  dependencies: [.package(path: "../Lexicon")],
  targets: [
    .target(
      name: "WordReader",
      dependencies: ["Lexicon"],
      swiftSettings: [.unsafeFlags(["-enable-library-evolution"])]
    )
  ]
)
```

In `Sources/WordReader/WordReader.swift`, take the reply type as an
argument so the package can decode it without importing the app.

```swift
import Foundation
internal import Lexicon

public func lookup<Reply: Decodable & Sendable>(
  id: String, as type: Reply.Type
) async throws -> Reply {
  let word = try await Lexicon.lookup(id: id)
  let encoder = JSONEncoder()
  encoder.dateEncodingStrategy = .millisecondsSince1970
  let data = try encoder.encode(word)
  return try JSONDecoder().decode(type, from: data)
}
```

Use the same Swift toolchain as the app. This command builds the macOS
library from `WordReader/` on an Apple silicon Mac.

```sh
swift build -c release --product WordReader --triple arm64-apple-macos13.0 \
  --sdk "$(xcrun --sdk macosx --show-sdk-path)"
```

For each target, substitute the SDK and triple from the table. Repeat
the command with `--show-bin-path` to locate the products. Under
the matching directory below, create `WordReader.framework/`. Copy
`libWordReader.a` there as `WordReader`, and copy `WordReader.swiftmodule/`
into its `Modules/` directory. Put the product's `.bundle` directories in
`Resources/` next to `Frameworks/`.

| SDK | Target triple | Directory under `modules/words/` |
|---|---|---|
| `macosx` | `arm64-apple-macos13.0` | `macos/Frameworks/macosx/` |
| `iphonesimulator` | `arm64-apple-ios16.0-simulator` | `ios/Frameworks/iphonesimulator/` |
| `iphoneos` | `arm64-apple-ios16.0` | `ios/Frameworks/iphoneos/` |

Keep `Lexicon` outside the app's `SDK/` directories to avoid linking
it twice. In `Words.swift`, replace `import Lexicon` with
`import WordReader` and replace the method body with
`try await WordReader.lookup(id: args.id, as: WordReply.self)`. Rebuild
the framework when the query or its dependencies change.

## Test a Swift provider

On a Mac with Xcode, run `exact module test words` from the app directory.
Exact builds the modules selected by the Mac app and links their generated
bindings, Swift packages and frameworks into a fresh Swift Testing target.
Tests can use the same package macros as the provider. The app doesn't
launch. A module listed in `packages` alone doesn't qualify. Use
a call from `local/words` in the app or select the module with `link`.

Suppose `insert(id:)` adds a word with no reading to a store owned by the
provider. Its `lookup(id:)` returns a record with a nullable `reading`
or throws `LookupError.missing` from the provider's `Lexicon` package.
Put these tests in `modules/words/tests/Words.swift`.

```swift
import Foundation
import Lexicon
import LocalWords
import Testing

@Test @MainActor func nullableReading() async throws {
  try await withModule { call in
    let args = #"{"id":"1"}"#
    _ = try await call("insert", args)
    let data = try await call("lookup", args)
    let word = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
    #expect(word["reading"] is NSNull)
  }
}

@Test @MainActor func emptyStore() async throws {
  try await withModule { call in
    await #expect(throws: LookupError.missing) {
      _ = try await call("lookup", #"{"id":"1"}"#)
    }
  }
}
```

Each `withModule` creates a provider and an `ExactModuleContext`, then
closes the context and destroys the provider when the block ends. Supply
a separate in-memory database per test if the provider uses shared storage.
The call takes an operation name and JSON text. It returns the adapter's
reply bytes. Checking for `NSNull` fails if the key is absent.

Keep Swift test files directly in `tests/`. The command tests Swift calls
on macOS. It supplies a foreground app call without a user gesture, window
or device services. Use `exact dev macos` for a window and `answer call`
in a Contract test to check how the page handles a given reply.

## Build for a phone

Start with the toolchain pinned by the app. Use Xcode on a Mac for iOS
modules or the Android SDK, NDK, Kotlin and JDK 17 for Android. On macOS
and Linux, Android builds also need `python3` and `zip` on your `PATH`.
Run `exact setup --check` to check these Android tools. The first build
fetches the matching platform part. Later builds reuse verified files.

```sh
exact build ios --profile app-drop --unsigned
exact build android --profile app-drop
```

These commands prepare an unsigned device IPA and a test-signed APK. Upload the file
shown by the command to AppDrop when ready to share it. Omit `--release`
for an iOS preview. Use `--sdk simulator` with the direct profile to test
locally on an iOS simulator. Run `exact build macos` for a development
build. Add `--release` for a Mac release. Choose a toolchain that publishes
the matching host recipe.

The pinned release determines available native features. If the required
host is missing, select a release that includes it. A build plan inspects
the pin without downloading a host. A build checks the actual native links.

For iOS development builds, `exact build ios` links a local module in an
app that also uses `app.ts`, HTTP data sources, links, gestures, layout
pans, `image` elements, UIKit glass or custom fonts. An older host pack can
lack these features. The refusal then asks you to update the pack.
Listing a module in `packages` alone does not link it.

Run `exact build ios --sdk device --unsigned --plan --json` for a device or
`exact build ios --sdk simulator --plan --json` for the Simulator. If both
`stampable` and `module_link` are false, `native_reasons` lists what the
prebuilt host lacks. Run `exact check ios` to check the app itself.

If the app passes that check but neither prebuilt host can run it, use a CLI
built from an Exact checkout on a Mac with Xcode. Repeat the build command
without `--plan --json` to
[link the whole app from source](https://exact.expo.dev/docs/platforms/ios#build-the-app).
Leave out `--host-pack` and `--profile app-drop`. Sign the device app separately.

With a source toolchain, set `ANDROID_HOME` to the installed Android SDK
and select JDK 17. Run `exact build android --release --out dist`.
The builder compiles the native host and verifies `dist/app.apk`.
This APK uses a local test key unless you
[sign with your own key](https://exact.expo.dev/docs/platforms/android#sign-with-your-own-key).
Use one with the test key on test devices. The Play profile
and unsigned output are unavailable through this command. Use `--plan`
to inspect the host selection without producing an APK.

For streams, return an async iterator on web. On Apple, return an `AsyncStream`,
or an `AsyncThrowingStream` if the source can fail.
The Kotlin function takes a final suspending `emit` callback and returns
its terminal value. A stream receives its arguments as a `read` does. On web, a
stream without arguments receives `{signal}` alone. Keep work scoped to the supplied context. Never route
a result to whichever screen happens to be current.

### Sign a development build for your iPhone

On a Mac with Xcode, use an Apple Development identity already in your
Keychain and a current [development provisioning profile](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles).
The profile must cover the certificate, phone, app ID and requested
entitlements and allow debugging (`get-task-allow`).

Find the identity with `security find-identity -v -p codesigning`. In the
app directory, supply its 40-digit SHA-1 fingerprint or the certificate’s
64-digit SHA-256 fingerprint and the path to the profile. An exact
certificate name works only if it identifies one valid identity.

```sh
exact build ios --sdk device --sign-identity <fingerprint> \
  --provisioning-profile <path> --device <UDID>
```

Omit `--device` to skip the check for a specific phone. Exact reads the
team and App ID prefix separately from the profile. It signs only for
this build. It never registers devices or creates credentials.

The same command signs an app linked from source, including an app with
`auth`, `event_streams` or `dataActor`. Use a CLI built from an Exact
checkout and omit `--host-pack`. Set `app.id` in `app.json`. If you set
`host.ios.bundleId`, use that ID for the profile.

Supply one profile for the app and one for each extension. For
example, an app with a widget and a share target uses three profiles.

```sh
exact build ios --sdk device --profile direct \
  --sign-identity "$IDENTITY" --device "$UDID" \
  --provisioning-profile app.mobileprovision \
  --provisioning-profile widgets.mobileprovision \
  --provisioning-profile share.mobileprovision
```

Exact matches each profile by its `application-identifier` in any order.
Use the app’s bundle ID, that ID with `.widgets` for the WidgetKit bundle
and with `.share` for the share extension. Widgets, controls and Live
Activities use one WidgetKit bundle. Omit the profile for an extension
the build leaves out. Each profile must match just one bundle, include
the same signing certificate and cover the phone you name. If the phone
is missing from one profile, the error names that bundle. Add the phone
to that profile and regenerate it before building again. Bundles that
share a Keychain group need the same `ApplicationIdentifierPrefix` in
their profiles.

For a [compiled keyboard](../contract/reference/APP-JSON.md#compiled-ios-extensions)
in place of the share target, replace `share.mobileprovision` with the
profile for the keyboard’s `CFBundleIdentifier`. Supply an unsigned device
product. Exact signs the copy in the app and leaves the original untouched.

For an app with a `watch` entry in `app.json`, `exact build ios` refuses
`--sign-identity`, because the watch app needs a provisioning profile of
its own. From an Exact checkout, run
`exact build ios --sdk device --unsigned` without a host pack. Then sign
the watch app and the iPhone app as `contract/reference/APP-JSON.md`
describes under "An Apple Watch app".

Use the original profile file, up to 2 MiB. Exact accepts the standard
Apple XML plist declaration and binary plists. It refuses symbolic links,
internal DTD subsets and entity declarations. These checks catch mismatches
early. Exact decodes the profile without verifying its CMS signature.
The iPhone verifies the profile at installation and can reject a build
that passed the local checks.

Exact signs nested code before the app. It verifies each signature and
checks each bundle’s certificate, entitlements and embedded profile
before publishing the app in
`.exact/build/ios/device-signed/` or your chosen `--out` directory.
A failed build leaves the previous output intact. Keep the signed copy
private because it contains the profile.

Use Xcode’s Devices and Simulators window to install the app. This path
is **unverified on a physical iPhone** until a device test installs and
launches the app, upgrades it in place and confirms the saved data survives.
Its tests sign with a self-signed identity and a synthetic profile, so no
Apple-issued development certificate or iOS profile has been through it.

#### Sign externally

For CI or a separate signer, run `exact build ios --sdk device --unsigned`.
AppDrop also requires `--unsigned` and signs its own preview archives.
Use separate output directories for signed and unsigned builds.

`product.json` lists the complete entitlement template under
`signing_inputs.entitlements`. The sibling `entitlements.plist` lists
the app’s requests alone. Replace `$(AppIdentifierPrefix)` with the profile’s
App ID prefix **including a trailing period** and `$(TeamIdentifier)` with
the team ID. These values can differ. Sign a private copy.

```sh
set -eu
profile="$HOME/Downloads/Development.mobileprovision"
identity="REPLACE_WITH_IDENTITY_HASH"
out=.exact/build/ios/device
record="$out/product.json"
work=$(mktemp -d)
security cms -D -i "$profile" -o "$work/profile.plist"
prefix=$(plutil -extract ApplicationIdentifierPrefix.0 raw "$work/profile.plist")
team=$(plutil -extract TeamIdentifier.0 raw "$work/profile.plist")
plutil -extract signing_inputs.entitlements xml1 -o "$work/template.plist" "$record"
sed -e "s/\$(AppIdentifierPrefix)/$prefix./g" -e "s/\$(TeamIdentifier)/$team/g" \
  "$work/template.plist" > "$work/entitlements.plist"
plutil -p "$work/entitlements.plist"
```

Check the expanded values against the profile. See Apple’s
[`codesign` guidance on nested code and DER entitlements](https://developer.apple.com/documentation/xcode/using-the-latest-code-signature-format).
Sign the listed frameworks and Swift runtime libraries in order, each without a profile or entitlements.
Sign the app last with the original profile embedded. Start with a trusted
unsigned build. Apple does not support command-line re-signing of iOS apps.

```sh
name=$(basename "$(plutil -extract bundle raw "$record")")
app="$work/$name"
ditto "$out/$name" "$app"
cp "$profile" "$app/embedded.mobileprovision"
count=$(plutil -extract signing_inputs.nested_code raw "$record")
i=0
while [ "$i" -lt "$count" ]; do
  item=$(plutil -extract "signing_inputs.nested_code.$i" raw "$record")
  codesign --force --sign "$identity" --timestamp=none "$app/$item"
  codesign --verify --strict "$app/$item"
  i=$((i + 1))
done
codesign --force --sign "$identity" --timestamp=none --generate-entitlement-der \
  --entitlements "$work/entitlements.plist" "$app"
codesign --verify --strict "$app"
codesign -d --entitlements - --xml "$app"
echo "$app"
```

Compare the displayed entitlements with the expanded template. Install
the printed app path through Xcode’s Devices and Simulators window.
Only the device can confirm that the profile authorizes the installation.

## Build a widget

Use [the input declaration](../apps/shop/modules/item-entry/module.contract)
and its five providers to see the same prop, `prompt`, and event, `entered`,
on each host. The binding names below follow the package `local/item-entry`
and exported view `item-entry`.

- On web, export a `roster` with an entry for each declared view. The view
  must be constructible with `new`. Use a class or ordinary function.
  It receives its mount element, initial props and event sink. A package with
  operations also exports `implementation(context)`. Resolve a presentation
  after the SDK has dismissed its UI, including on cancel.
- On iOS and macOS, import `ExactAppModules`. Register the generated view
  factory in `ItemEntryModule.views`. Subclass `LocalItemEntry_ItemEntry`,
  return the native control from `view`, update it in `update(_ props: Props)`
  and call `try emitEntered(value)` from its action. An operation returning
  `string` uses `async throws -> String`, as in [ItemCode](../apps/shop/modules/item-code/ios/ItemCode.swift).
- On Android, export `fun exactModule(context: ExactModuleContext): ExactModule`.
  Override `views` with a map from the tag to an `ExactNativeFactory`.
  The factory receives the module, props and events. Return an
  `ExactNativeInstance` whose `view` is the Android control.
- On Linux, implement `super::api::item_entry::Implementation` on
  `pub struct ItemEntry`. Build the GTK control in `new(events: Events)`,
  return it from `widget`, update it in `update(&mut self, props: Props)` and
  call `events.emit_entered(value)` from its signal handler.

On iOS, macOS and Android, a view can place Contract children. Declare one unnamed
`slot` in `modules/card/module.contract` and add `"local/card"` to `packages`
in `app.json`.

```contract
module:
  view glass-card:
    prop title: string
    slot
```

Import `glass-card` with `use glass-card from "local/card"`. Put the children
under the tag in the app’s `view` and keep their actions in Contract.

```contract
glass-card title="Total" width="100%" height=220:
  button "Add one" press=add width="100%" height=44
```

In the provider for [Apple](https://github.com/expo/exact/blob/main/apple/tool/tests/native_views/slots/modules/card/apple/Card.swift)
or [Android](https://github.com/expo/exact/blob/main/android/hybrid/tests/fixtures/slots/modules/card/android/Card.kt),
override `slotChange(_ assigned: [ExactSlotted])` or
`slotChange(assigned: List<ExactSlotted>)`. Exact calls it after the
first props and when children enter, move or leave. Each keyed row keeps
its `id` and its `view` across moves. Place each view once in the order
received. Exact detaches a departing view even if the provider retains it.

In [SwiftUI](https://github.com/expo/exact/blob/main/apple/tool/tests/native_views/slots/modules/card/ios/Face.swift),
use `ForEach(assigned) { child in ExactSlottedView(child) }`. In UIKit
or [AppKit](https://github.com/expo/exact/blob/main/apple/tool/tests/native_views/slots/modules/card/macos/Face.swift),
add `child.view` as a subview. During layout, call
`child.view.sizeThatFits(CGSize(width: available, height: 0))` and place
the view at the returned size. The first fit uses the last known height.
Exact lays out the child at the offered width and requests layout again
if its size changes.

In [Compose](https://github.com/expo/exact/blob/main/android/hybrid/tests/fixtures/slots/modules/card/android/SDK/src/main/kotlin/CardFace.kt),
keep the assigned children in state and give each its own key:

```kotlin
for (child in children) key(child.id) {
    AndroidView(factory = { child.view }, modifier = Modifier.fillMaxWidth())
}
```

In a `ViewGroup`, add `child.view` with a width of `MATCH_PARENT` and a height
of `WRAP_CONTENT`. Read `view` only where you add it, because a child whose view
you never read stays in Exact’s column over the card. The first measure uses the
last known height. Do not place the children in a container that recycles its
rows, such as `LazyColumn`.

Compose looks for a lifecycle owner in its window, and Exact’s activity has
none. Install one as the card’s
[`WindowOwner`](https://github.com/expo/exact/blob/main/android/hybrid/tests/fixtures/slots/modules/card/android/SDK/src/main/kotlin/WindowOwner.kt)
does before the view is attached. Compose code also needs its own compiler
plugin, so keep it in the module’s [Gradle library](#lock-a-gradle-library).
The app approves what the libraries of Compose declare, as this
[manifest](https://github.com/expo/exact/blob/main/android/hybrid/tests/fixtures/slots/android/AndroidManifest.xml) and
[`app.json`](https://github.com/expo/exact/blob/main/android/hybrid/tests/fixtures/slots/app.json) do.

Until the card places them, children stack at the card’s width, even while the
provider is loading.

The web and Linux can use the same declaration with their own provider if the
card has no children there. If it has children, `exact check` refuses it for
those hosts. There, put the view and its children in a `column` instead.
Windows refuses app-owned views with or without children.

For a folder hierarchy on iOS or macOS, copy [the outline module](https://github.com/expo/exact/tree/main/apps/apple-list/outline/modules/outline)
into your app’s `modules/` directory. Add `"local/outline"` to `packages` in
`app.json`. The [example](https://github.com/expo/exact/blob/main/apps/apple-list/outline/app.contract) imports
`Folder` and `folder-outline`. Give each folder a unique, nonempty ID. Use
`parent=""` for roots and a parent ID for each child. Keep up to 32 folders
and 32 expanded IDs. Toggle only the ID the view sends so reopening a folder
restores its expanded descendants. On a Mac, Left collapses the selected
folder and Right expands it. On other hosts, supply a provider or
use a keyed loop for each known level.

On Android, each prop arrives as a `String`. A number is its digits, such as
`3` or `0.5`, a boolean is `true` or `false`, and a record or a list is JSON
text. A prop that is `none` is missing from the map. Convert each one to its
declared type, and send a number in an event as a number.

```kotlin
override fun setProps(props: Map<String, String>) {
    dial.steps = props.getValue("steps").toInt()
    dial.level = props.getValue("level").toDouble()
    dial.isEnabled = !props.getValue("locked").toBooleanStrict()
    dial.marks = JSONArray(props.getValue("marks"))
    dial.caption = props["caption"]
}

private fun turned(step: Int) {
    events.event("turned", step)
}

private fun picked(name: String, step: Int) {
    events.event("picked", JSONObject().put("name", name).put("step", step))
}
```

`picked(mark: Mark)` sends a record, here `type Mark = { name: string, step: number }`,
as a `JSONObject`. Send a list as a `JSONArray`. Both are in `org.json`.

A view on Android draws its own colors, so the host tells it those of the page
around it. Override `setColors` to follow them. `accent` is `null` where the app
sets no `accent-color`; use the accent of the system there.

```kotlin
override fun setColors(dark: Boolean, accent: Int?) {
    dial.setTheme(dark, accent ?: systemAccent(dark))
}
```

For a command without an answer, implement `command(name, args)` on the web,
`override fun command(name: String, arguments: Map<String, Any?>)` on
Android, `override func perform(_ command: Command) throws` on Apple and
`fn command(&mut self, command: Command)` on Linux. Switch on the
generated Swift cases or Rust `Command` variants. A
`command shutter(delay: boolean) once` declaration produces
`case .shutter(let delay)` in Swift and `Command::Shutter { delay }` in
Rust.

For a presented Swift operation, give the awaited result an explicit type.
A Boolean result uses `let accepted: Bool = try await self.context.present(context) { presenter, reply in … }`.
The callback receives an `ExactSDKReply<Bool>`. Call `reply.send(true)`
after dismissal, or `reply.send(false)` on cancel. Return a closure from the
presentation block to dismiss the UI if the request is revoked.

A web widget can mount a native input and remove it when its screen closes.

```js
class ItemEntry {
  constructor({ element, props, events }) {
    this.input = element.ownerDocument.createElement("input")
    this.input.onchange = () => events.emit("entered", this.input.value)
    this.setProps(props)
    element.append(this.input)
  }
  setProps({ prompt }) {
    this.input.setAttribute("aria-label", prompt)
  }
  destroy() {
    this.input.remove()
  }
}

export const roster = { "item-entry": { view: ItemEntry } }
```

After the page opens, it fetches the code of the app's own modules when it is
idle, so a page that goes offline later can still show their views and call
their operations. If the connection is lost before that, the view shows
“View unavailable. Retry”. Load a file that the module fetches itself, such as
a font or a WebAssembly binary, before the person needs it offline.

A view also shows “View unavailable. Retry” when its `constructor` or
`setProps` throws. Each time a view shows it, the browser console has the
error.

To run a worker of the app’s `modules/web`, write `import { moduleURL } from "exact:modules"`
and `new Worker(moduleURL("worker.mjs"), { type: "module" })`. In the worker,
`new URL("./model.bin", import.meta.url)` names the file beside it.

In TypeScript, an editor needs a declaration of `exact:modules`. Put it beside
the provider, in `modules/viewer/web/exact-modules.d.ts`:

```ts
declare module "exact:modules" {
  /** The address of a file in `modules/web`, or of one that `assets` in `app.json` lists. Throws for a name such as `../x`. */
  export function moduleURL(name: string): string
}
```

Then name that file in the first line of `modules/viewer/web/index.ts`:

```ts
/// <reference path="./exact-modules.d.ts" />
import { moduleURL } from "exact:modules"

class Viewer {
  worker = new Worker(moduleURL("worker.mjs"), { type: "module" })
  destroy() {
    this.worker.terminate()
  }
}

export const roster = { "viewer-view": { view: Viewer } }
```

`exact check` checks the declaration and its callers. It also reads the scripts
in `modules/` and warns about a name that nothing in scope declares. A window
and a worker have globals such as `name`, `status` and `event`, so without the
warning a helper that is out of scope reads the global and fails later. The
check reads up to 512 KB of a script, also when a string holds it, as for a
worker or JavaScriptCore. Keep that program inside `modules/`. Build each target
to compile its provider. A mistake in a provider is listed by file, line and
column. `exact dev macos --once` and `exact dev ios --once` compile Swift
providers before the rest of the first build, so they find one in seconds. Exercise the widget in the built app to check mounting,
event payloads, commands and cleanup. If a hostless walk reaches a call it cannot
answer, `exact verify` reports `verify.incomplete`. Test that call on its target.

On iOS and macOS, a mounted widget can start an animation in `update(_:)`, for
example with `UIView.animate` or `NSAnimationContext.runAnimationGroup`. A
`CALayer` that you add yourself animates a change on its own, as it does outside
Exact. Set it inside a `CATransaction` with `setDisableActions(true)` to change
it at once.

The first update of a new view runs without animations. So does an update inside
another animation: on iOS one that moves the page, such as the keyboard, a
rotation, a window resize or a sheet, and on macOS an animation group with
`allowsImplicitAnimation`. To animate then, start the animation in
`DispatchQueue.main.async`.

On iOS and macOS, call `events.frames` on the `events` object the host passes
to your widget. Keep the ticket because releasing or stopping it ends the calls.

```swift
private var ticket: ExactTicket?

override init(events: ExactNativeEvents) {
  super.init(events: events)
  ticket = events.frames { [weak self] tick in self?.draw(tick) }
}
```

`tick.now` is the frame time and `tick.dt` is the time since the last tick of
the module clock, both in milliseconds. Calls pause while another page or pane
covers the widget's page, or while the widget or an ancestor has
`display="none"`. The same instance resumes with its drawing intact.

On iOS, calls also pause while search results cover the page. A Back swipe
that reveals the page resumes calls. Cancelling the swipe pauses them again.
The host tracks which pages participate in the presentation. Scrolling out of sight or
drawing another box on top keeps the calls going. So do sheets and iOS
overlays that keep the page behind a backdrop, even if the overlay paints
over every pixel.
`context.frames` in an `ExactModule` follows the module's lifetime.

On iOS and macOS, if a Swift widget fails its first update, the app shows
“Native view unavailable” in its place. In a development build, look for
`initial update failed` in the log. The message includes the widget tag and
Swift error type and appears only once until an update succeeds. For example,
`DecodingError.typeMismatch at lines[]` means an element of `lines` has the
wrong type. The log replaces array indices and dynamic keys with `[]` and
omits prop values and error descriptions.

For widgets, follow [the web roster](../apps/shop/modules/item-entry/web/index.mjs),
[the UIKit provider](../apps/shop/modules/item-entry/ios/ItemEntry.swift),
[the Kotlin factory](../apps/shop/modules/item-entry/android/ItemEntry.kt),
[the AppKit provider](../apps/shop/modules/item-entry/macos/ItemEntry.swift)
or [the GTK provider](../apps/shop/modules/item-entry/linux/lib.rs).

An event whose payload does not match its declaration never reaches the app. If
an action does not run, look for the event's name in the browser console, in the
log on iOS and Android, or in the terminal that runs the app on macOS and Linux.
The message omits the payload.

Explicit width and height work across hosts. When its preferred size
changes, a widget can call `events.intrinsicSize(width, height)` on Android,
with positive dimensions in dp, or `events.intrinsicSize(size)` on iOS and
macOS, with a `CGSize` in points. The host ignores stale mount updates.

A widget that reports no size and gets none is 0 high on the native hosts, so
nothing shows. To fill the space that is left with `flex=1`, give the `column`
around it a height, such as `height="100%"` on the app's outermost `column`.
`exact check` warns about a `flex=1` with no space to fill
(`lower-view-no-height`).

If a widget draws text, add the distance from its top to the baseline of its
first line, as in `events.intrinsicSize(width, height, firstBaseline)` on
Android and `events.intrinsicSize(size, firstBaseline: baseline)` on iOS and
macOS. A row with `align-items="baseline"` then lines that text up with the text
beside the widget. The
[native views recipe](https://github.com/expo/exact/blob/main/contract/reference/docs/recipes/native-views.md#line-up-a-native-view-with-text)
shows how to measure the baseline.

- The baseline must lie between 0 and the height. Otherwise the call throws an
  `IllegalArgumentException` on Android, and iOS and macOS ignore the report
  and log why.
- Report again when only the baseline changes, for example after a font
  change.
- A call without a baseline clears the last one, and the row then uses the
  bottom edge of the widget.

On Android, a widget is a view behind the page, seen through an opening cut
in it. The opening also removes text, images and borders that come before the
widget and lie inside its box, even where the widget is transparent. Only
backgrounds and gradients of those earlier elements stay visible. Put the
widget first, then the text to draw over it with `position="relative"`.

On macOS, Tab skips a widget unless its instance overrides `keyView`. Return
the widget's `view` or a view inside it. That view must return `true` from
`acceptsFirstResponder` and `canBecomeKeyView`. In the AppKit provider linked
above, return the text field:

```swift
override var keyView: NSView? { field }
```

Exact reads `keyView` again when the person presses Tab, so a widget can
replace that view without a props update. Return `nil`, the default, to leave
the widget out of the Tab order.

If a widget has several controls, return the first enabled one from `keyView`.
Tab skips the whole widget if that view cannot take focus. Link the others in
Tab order with `nextKeyView`. Exact connects the last control to the next stop
on the page.

A plain `NSButton` follows the system's Keyboard Navigation setting, but not
`host.macos.keyboardNavigation` in `app.json`. To follow both, subclass
`NSButton` and override `canBecomeKeyView`. Return `false` for a disabled or
hidden button. Otherwise, find the nearest ancestor that conforms to
`ExactButtonNavigation` and return its `visitsButtons`. The
[action row](schema/src/local/install/fit-actions/Provider.swift) links its
buttons and follows both settings.

Test navigation away and back, two widgets
at once, focus, button overlays and denied permission on every target.

**Let a short card bounce after reveal**

In a standalone iOS app, a hatch can change the mounted scroll view inside a horizontal pager. Add `"hatches":{"card":["ios"]}` and `"data":["phase"]` to `app.json`. Keep the hatch on the inner view as the answer changes.

```contract
scroll hatch="card" data-phase=(revealed ? "always" : "fit"):
  text question
  if revealed:
    text answer
```

In `modules/apple/Card.swift`, leave keyboard dismissal and pull to refresh in charge of bounce on views that use them. UIKit still scrolls long content in either state and the pager handles horizontal swipes.

```swift
import UIKit

@MainActor let exactModule: ExactModule.Type = Card.self

final class Card: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {
    guard name == "card", let scroll = view as? UIScrollView,
      scroll.keyboardDismissMode == .none, scroll.refreshControl == nil
    else { return }
    scroll.alwaysBounceVertical = data["phase"] == "always"
  }
}
```

### Put the AirPlay button beside a player

On iPhone, put an [AVRoutePickerView](https://developer.apple.com/documentation/avkit/avroutepickerview)
beside the chapter controls. The system lists the outputs. Choosing one
changes the route for every player using the app’s audio session. The
picker needs no reference to the private player inside `audio`.

In `app.json`, register the local module and set `audio_session` to
`playback`. On the first audible play, the standalone iOS app selects
[long-form audio for AirPlay](https://developer.apple.com/documentation/avfoundation/supporting-airplay-in-your-app).
The [playback category](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/playback)
also lets the chapter play with the silent switch on. If a recording is
under way, the chapter uses the recorder’s session settings. In an app
with a `device.calls` provider, omit `audio_session` so the provider
controls the session.

```json
{
  "app": { "id": "org.example.reader", "name": "Reader" },
  "packages": ["local/route-picker"],
  "audio_session": "playback"
}
```

Declare the view in `modules/route-picker/module.contract`.

```text
module:
  view route-picker:
```

In `modules/route-picker/ios/RoutePicker.swift`, return the system button.
Leave video devices at their normal priority.

```swift
import AVKit
import ExactAppModules
import UIKit

final class RoutePickerModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Picker.tag: Picker.factory { _, events in Picker(events: events) }]
  }
}

private final class Picker: LocalRoutePicker_RoutePicker {
  private let picker = AVRoutePickerView()
  override var view: UIView { picker }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    picker.prioritizesVideoDevices = false
  }
}
```

In `app.contract`, replace the example URL with your chapter. The menu
sets the speed on the same player whichever output you choose.

```contract
use route-picker from "local/route-picker"

component App:
  state paused = true
  state speed = "1.25"
  action toggle:
    paused = !paused
  action stopped:
    paused = true
  view:
    row:
      audio src="https://example.org/chapter.mp3" paused=paused playbackRate=(speed == "1.25" ? 1.25 : 1) pause=stopped ended=stopped
      button (paused ? "Play" : "Pause") press=toggle
      select bind=speed aria-label="Speed":
        option "1×" value="1"
        option "1.25×" value="1.25"
      route-picker width=44 height=44
```

Run `exact check ios`. On an iPhone, start at 1.25×, choose a speaker
and switch back to the phone. Dismissing the picker without a selection
leaves the route and speed alone. If iOS pauses playback when an output
disconnects, press Play to resume.

### Get the answer of a view command

A command answers when its declaration names a type:

```text
type UndoResult = { changed: boolean, remaining: number }

module:
  view ink-canvas:
    command undo() -> UndoResult once
```

The app sends the command to a mutation of that type. It cannot call the
command on its own, because the answer would be lost.

```text
use UndoResult, ink-canvas from "local/ink"

component App:
  mutation undone as shape UndoResult
  action undo:
    send undone = ink-canvas.undo(target="a")
  view:
    column:
      ink-canvas id="a" height=300
      button "Undo" press=undo
      match undone:
        some(done):
          text `Strokes left ${done.remaining}`
        none:
          text ""
```

`failure(undone).code` is `targetGone` when no single visible view has the ID,
or when that view left before it answered. The command did not reach another
view. On the web, a view can take time to answer. New props or a hidden view do
not end the wait. An answer of the wrong type, or an error in the view, gives `refused` on
the web and `error` on iOS, macOS, Android and Linux.

On iOS and macOS, override the generated method on the view. It runs on the
main actor. For example, if the view keeps its strokes in an array, it can
remove the last stroke and return the count in one call.

```swift
override func undo() throws -> UndoResult {
  let changed = strokes.popLast() != nil
  return UndoResult(changed: changed, remaining: Double(strokes.count))
}
```

An empty canvas returns `changed: false` and `remaining: 0`. A command with
arguments uses their declared labels, as in
`override func undo(count: Double) throws -> UndoResult`. Only commands
without an answer go to `perform(_:)`. If the method conflicts with a
Swift view member, `exact check` names the command to rename. For example,
use `clear()` to erase a drawing. The host calls `destroy()` to retire the view.

- On the web, return the value from `command(name, args)`, or a promise of it.
- On Android, return it from `command(name, arguments)`, as the class that the
  build generates in the package of the module, such as
  `UndoResult(changed = true, remaining = 1.0)`. A `number` is a `Double`.
- On Linux, implement the method that the build generates for the command,
  `fn undo(&mut self, args: UndoArgs) -> Result<UndoResult, String>`. The
  `Command` enum holds only the commands without an answer. An `Err` fails the
  call and leaves the view in place. An answer can hold what the
  [result of an operation](#implement-the-same-member-on-each-host) can. A command that
  answers cannot be named `new`, `widget`, `update` or `command`.

### Show a live picture on macOS

The [viewer](../apps/live-video/app.contract) uses an app-owned Swift
provider. Run `exact build macos` in `apps/live-video`. For a local test,
start a generated picture before opening the viewer.

```sh
ffmpeg -re -f lavfi -i testsrc2=size=960x540:rate=60 -an -c:v mjpeg -f mpjpeg -listen 1 http://127.0.0.1:8090/frames
```

To use it in another app, copy [the module](../apps/live-video/modules/live-video/)
to `modules/live-video/`, add `"local/live-video"` to `packages` in `app.json`
and import `live-video`, `VideoSize` and `VideoInput` as in the viewer.
Rebuild the app after changing the provider. Other hosts refuse this import.

Point `source` at a trusted HTTPS endpoint. The view makes a GET
request without shared credentials or cookies. The server must return
`200 OK` without a redirect. For local testing, plain HTTP works with
`127.0.0.1` and `[::1]`.

Choose the response body with `format`.

- `mjpeg` accepts a sequence of JPEGs, including a multipart response.
- `avcc` accepts a sequence of records. Begin each with a four-byte
  big-endian length covering the one-byte tag and the payload. Send an
  AVC decoder configuration record (tag 1), then an H.264 keyframe (2)
  and dependent frames (3) in decode order without B-frames. Each frame
  contains length-prefixed NAL units. Repeat the configuration and keyframe
  after a size change. Send periodic keyframes so the view can recover from
  a dropped reference. Tag 4 carries an independent JPEG preview.

Keep each JPEG or record within 8 MiB and the configuration within 65,535
bytes. Each side can be at most 8,192 pixels and the image at most 16,777,216
pixels. Set `description` to the accessible name. Set `rotation` to 0, 90,
180 or 270 clockwise degrees. The picture fits inside the view.

`playing` gives the encoded width and height on the first picture of each
connection and whenever the dimensions change. `stalled` reports interruption
or three seconds without a picture. The view retries after half a second.
Set `paused=true` to close the connection while keeping the view mounted.
Set `paused=false` to reconnect and wait for `playing` before showing the
stream as live. Hiding or removing the view also stops decoding.

#### Send input from the picture

Set `interactive=true` and handle `interaction(value: VideoInput)`. A click
inside the picture focuses the view. Read `kind` to interpret the record.

- `pointerdown`, `pointermove`, `pointerup` and `pointercancel` carry `x`
  and `y` in the original, unrotated picture. Both range from 0 to 1 with
  the origin at top left. Presses in the margins are ignored. A drag
  outside the picture ends at the nearest edge.
- `scroll` carries the same position and AppKit scroll deltas `dx` and
  `dy` along the original picture axes. A wheel step counts as ten points.
- `keydown` and `keyup` carry the macOS virtual key `code`. A key press
  includes `text` and `repeated`. The `modifiers` bits are Shift (1),
  Control (2), Option (4) and Command (8). Command shortcuts stay local.
- `focus` and `blur` delimit keyboard input. Losing focus cancels the drag
  and releases any held keys before `blur`. Pressing Command also releases
  them, because macOS does not report a key that comes up while Command is
  down.

The viewer shows event names locally. To exercise a round trip, keep the
generated stream running on port 8090. From `apps/live-video`, run the
[example receiver](../apps/live-video/receiver.mjs) and the app from the
same shell so they share a fresh token.

```sh
exact build macos --out build
export VIEWER_INPUT_TOKEN="$(openssl rand -hex 32)"
bun receiver.mjs &
receiver=$!
build/Viewer.app/Contents/MacOS/Viewer
kill "$receiver"
unset VIEWER_INPUT_TOKEN
```

Choose **Send input to loopback** and click the picture. The receiver
prints event names. Choose **Stop sending** to disconnect. The example
accepts only the local source shown above and connects to
`ws://127.0.0.1:8091/input`. The receiver checks the host, origin and bearer
token before accepting the socket. Keep `relay` off for other sources.
Your app can send the typed events over its own authenticated connection.

### Recognize selected strokes on iPad

Start with the [transparent canvas](https://github.com/expo/exact/blob/main/apple/tool/tests/appearance/ink/app.contract).
For a two-character exercise, draw one character in each half. Split
the strokes by the center of their ink bounds. Only the request number
and answer cross back to Contract. For a lasso, use its selected IDs
in place of the half-width test.

Use the iOS 27 SDK. Replace the fixture's `modules` entry with
`"packages": ["local/ink"]` and replace its provider with the one below.
Declare the view in `modules/ink/module.contract`.

```text
type Recognition = { request: int, text: string }
module:
  view ink-canvas:
    prop request: int
    prop choice: string
    event recognized(result: Recognition)
```

In `app.contract`, change the request on every selection, retry, clear
and manual edit. A result queued before the props changed can arrive
afterwards, so check its number in the action too.

```contract
use ink-canvas, Recognition from "local/ink"

component App:
  state request = 0
  state choice = "idle"
  state answer = ""
  action select(side: string):
    request = request + 1
    choice = side
    answer = ""
  action edit(value: string):
    request = request + 1
    choice = "idle"
    answer = value
  action receive(result: Recognition):
    if result.request == request:
      answer = result.text
  view:
    column:
      column position="relative" width=240 height=120:
        view position="absolute" left=119 width=2 height=120 background-color="-exact-separator"
        ink-canvas position="absolute" inset=0 request=request choice=choice recognized=receive
      button "Left" press=select("left")
      button "Right" press=select("right")
      button "Clear" press=select("clear")
      input value=answer input=edit aria-label="Answer"
```

In `modules/ink/ios/Ink.swift`, give each request its own
[recognizer](https://developer.apple.com/documentation/pencilkit/pkstrokerecognizer).
An old drawing update can then finish without changing the new
recognizer's input.

```swift
import ExactAppModules
import PencilKit
import UIKit

final class InkModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Ink.tag: Ink.factory { _, events in Ink(events: events) }]
  }
}

private final class Ink: LocalInk_InkCanvas {
  private let canvas = PKCanvasView()
  private var active: Int64?
  private var work: Task<Void, Never>?
  override var view: UIView { canvas }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    canvas.isOpaque = false
    canvas.backgroundColor = .clear
    canvas.drawingPolicy = .anyInput
    canvas.tool = PKInkingTool(.pen, color: .label, width: 3)
  }

  override func update(_ props: Props) {
    guard active != props.request else { return }
    work?.cancel()
    active = props.request
    if props.choice == "clear" { canvas.drawing = PKDrawing() }
    guard #available(iOS 27, *), props.choice == "left" || props.choice == "right",
      let language = PKStrokeRecognizer.supportedLanguages.first(where: {
        $0.languageCode?.identifier == "ja"
      })
    else { return }
    let drawing = canvas.drawing
    let selectedIDs = Set(drawing.strokes.filter {
      ($0.renderBounds.midX < canvas.bounds.midX) == (props.choice == "left")
    }.map(\.id))
    guard !selectedIDs.isEmpty else { return }

    work = Task { [weak self, request = props.request] in
      let recognizer = PKStrokeRecognizer(preferredLanguages: [language])
      await recognizer.updateDrawing(drawing)
      guard !Task.isCancelled,
        let text = await recognizer.recognizedText(strokeIDs: selectedIDs),
        !Task.isCancelled, let self, active == request, canvas.drawing == drawing
      else { return }
      do {
        try emitRecognized(Recognition(request: request, text: text))
      } catch {
        NSLog("Could not send the handwriting result")
      }
    }
  }

  override func destroy() {
    active = nil
    work?.cancel()
  }
}
```

Keep the input available on older systems, when Japanese is absent or
when recognition returns `nil`. Test Japanese on a supported iPad.
In a test double, suspend the left reply, select **Right** and resume
the left reply. Repeat with **Clear**. Neither reply should emit.
Queue a matching event, type an answer before dispatch and check that
the typed answer survives.

### Host a SwiftUI chart and present Translate

Use one local module for a Swift Charts view and a Translate button.
The [panel fixture](https://github.com/expo/exact/blob/main/host/macos/tests/package/Panel.contract) shows
how to place multiple instances on one screen. For this example, set
`host.ios.minimumOS` to `"17.4"` and `host.macos.minimumOS` to `"14.4"`
or later. Add `"local/stats"` to `packages` and save this as
`modules/stats/module.contract`.

```text
type Day = { id: string, count: int }
module:
  view daily-counts:
    prop counts: Day[]
    event selected(day: string)
  view translation-anchor:
    prop sentence: string
    command show(sentence: string) once
```

In `app.contract`, give each paragraph a positioned box. The paragraph
sets the height and its anchor fills the same box. Put the button
outside the box. The paragraph and the anchor read the same sentence
in the same revision.

```contract
use Day, daily-counts, translation-anchor from "local/stats"

component App:
  state selectedDay = ""
  state count = 3
  state firstSentence = "猫がいます。"
  state sentence = "犬が走ります。"
  action select(day: string):
    selectedDay = day
  action add:
    count = count + 1
  action showFirst:
    translation-anchor.show(target="first", sentence=firstSentence)
  action showSecond:
    translation-anchor.show(target="second", sentence=sentence)
  view:
    column:
      daily-counts counts=[Day(id="Mon", count=count), Day(id="Tue", count=5)] selected=select width="100%" height=160
      text selectedDay
      button "Add one" press=add
      column position="relative":
        text firstSentence
        translation-anchor id="first" position="absolute" inset=0 pointer-events="none" sentence=firstSentence
      button "Translate first" press=showFirst
      column position="relative":
        text sentence
        translation-anchor id="second" position="absolute" inset=0 pointer-events="none" sentence=sentence
      button "Translate second" press=showSecond
```

Put both widgets in `modules/stats/apple/Stats.swift`. Create the model
and hosting view once per mount. On iOS,
[UIHostingConfiguration](https://developer.apple.com/documentation/swiftui/uihostingconfiguration)
supplies a content view. On Mac use
[NSHostingView](https://developer.apple.com/documentation/swiftui/nshostingview).
Give each day a stable, unique ID. Update the counts in place.
Only a selection sends an event.

```swift
import Charts
import ExactAppModules
import SwiftUI
import Translation

final class StatsModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      Bars.tag: Bars.factory { _, events in Bars(events: events) },
      Anchor.tag: Anchor.factory { _, events in Anchor(events: events) }
    ]
  }
}

@MainActor private final class ChartModel: ObservableObject {
  @Published var days: [Day] = []
  @Published var selected: String?
  var send: ((String) -> Void)?

  func choose(_ id: String) {
    guard days.contains(where: { $0.id == id }), id != selected else { return }
    selected = id
    send?(id)
  }
}

private struct Counts: View {
  @ObservedObject var model: ChartModel

  var body: some View {
    Chart(model.days, id: \.id) { day in
      BarMark(x: .value("Day", day.id), y: .value("Count", day.count))
        .foregroundStyle(day.id == model.selected ? Color.orange : Color.accentColor)
    }
    .accessibilityRepresentation {
      ForEach(model.days, id: \.id) { day in
        Button("\(day.id), \(day.count)") { model.choose(day.id) }
      }
    }
    .chartOverlay { chart in
      GeometryReader { layout in
        Color.clear.contentShape(Rectangle()).onTapGesture { point in
          guard let frame = chart.plotFrame, layout[frame].contains(point),
            let id: String = chart.value(atX: point.x - layout[frame].minX)
          else { return }
          model.choose(id)
        }
      }
    }
  }
}

private final class Bars: LocalStats_DailyCounts {
  private let model = ChartModel()
  private lazy var hosted: ExactNativeView = { [model] in
    #if os(iOS)
      UIHostingConfiguration { Counts(model: model) }.makeContentView()
    #else
      NSHostingView(rootView: Counts(model: model))
    #endif
  }()
  override var view: ExactNativeView { hosted }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    model.send = { [weak self] id in
      do { try self?.emitSelected(id) }
      catch { NSLog("Could not send the selected day") }
    }
  }

  override func update(_ props: Props) { model.days = props.counts }
  override func destroy() { model.send = nil }
}
```

On iOS, Translate needs a presenter. Give the anchor its own
[child hosting controller](https://developer.apple.com/documentation/uikit/creating-a-custom-container-view-controller).
Attach it to the nearest controller when the anchor enters the window
and remove it when the anchor leaves. On Mac, the hosting view can
present directly.

Match the command's text to the current prop
before presenting. Dismiss when that prop changes or the mount closes.
Leave out the replacement action so the system handles language
selection and dismissal without editing the paragraph.

```swift
@MainActor private final class TranslationModel: ObservableObject {
  @Published var showing = false
  @Published var sentence = ""
}

private struct TranslationTarget: View {
  @ObservedObject var model: TranslationModel

  var body: some View {
    Color.clear
      .accessibilityHidden(true)
      .translationPresentation(isPresented: $model.showing, text: model.sentence)
  }
}

private final class Anchor: LocalStats_TranslationAnchor {
  private let model = TranslationModel()
  private lazy var hosted: ExactNativeView = { [model] in
    #if os(iOS)
      return PassiveTarget(model: model)
    #else
      return PassiveTarget(rootView: TranslationTarget(model: model))
    #endif
  }()
  override var view: ExactNativeView { hosted }

  override func update(_ props: Props) {
    if model.sentence != props.sentence {
      model.showing = false
      model.sentence = props.sentence
    }
  }

  override func perform(_ command: Command) throws {
    switch command {
    case .show(let sentence):
      guard sentence == model.sentence, !sentence.isEmpty,
        hosted.window != nil, !hosted.bounds.isEmpty
      else { throw CancellationError() }
      model.showing = true
    }
  }

  override func destroy() { model.showing = false }
}

#if os(iOS)
  private final class PassiveTarget: UIView {
    private let controller: UIHostingController<TranslationTarget>

    init(model: TranslationModel) {
      controller = UIHostingController(rootView: TranslationTarget(model: model))
      super.init(frame: .zero)
      isUserInteractionEnabled = false
      controller.view.backgroundColor = .clear
    }

    required init?(coder: NSCoder) { nil }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      var ancestor: UIResponder? = window == nil ? nil : next
      while let node = ancestor, !(node is UIViewController) { ancestor = node.next }
      let parent = ancestor as? UIViewController
      guard parent !== controller.parent else { return }
      if controller.parent != nil {
        controller.willMove(toParent: nil)
        controller.view.removeFromSuperview()
        controller.removeFromParent()
      }
      if let parent {
        parent.addChild(controller)
        controller.view.frame = bounds
        controller.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(controller.view)
        controller.didMove(toParent: parent)
      }
    }
  }
#else
  private final class PassiveTarget: NSHostingView<TranslationTarget> {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
  }
#endif
```

Select **Mon** and press **Add one**. Change appearance and resize the
window. The selected bar should stay orange, with one event in total.
Press **Translate second**, dismiss the [system translation view](https://developer.apple.com/documentation/swiftui/view/translationpresentation%28ispresented%3Atext%3Aattachmentanchor%3Aarrowedge%3Areplacementaction%3A%29)
and press **Translate first**. On iPad or Mac, check the popover's
sentence and attachment each time. Both paragraphs should stay unchanged.

#### Translate inside a routed screen

Declare the action in the component that places the anchor. Each visit to a
route is an instance of its component, so the command goes to the anchor of the
visit that ran the action. Two routes can share the component, and a visit
further down the stack keeps its own anchor.

```contract
use translation-anchor from "local/stats"

routes nav:
  home "/" Home:
    review "/review/:id" Study
    deck "/deck/:id" Study
  notfound NotFound

component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet

component Home:
  view:
    column:
      link "Review" href=path("review", "today")
      link "Animals" href=path("deck", "animals")

component Study(id: string):
  state sentence = "猫がいます。"
  action show:
    translation-anchor.show(target="anchor", sentence=sentence)
  view:
    column:
      text id
      column position="relative":
        text sentence
        translation-anchor id="anchor" position="absolute" inset=0 pointer-events="none" sentence=sentence
      button "Translate" press=show

component NotFound:
  view:
    text "Not found"
```

### Open a SwiftUI Settings scene on macOS

An app with Contract windows can keep its SwiftUI `Settings` scene and the
model behind it. The first command registers the scene in an
[NSHostingSceneRepresentation](https://developer.apple.com/documentation/swiftui/nshostingscenerepresentation),
so no launch part is needed. The type needs macOS 26.

```json app.json
{
  "app": { "id": "org.example.notes", "name": "Notes" },
  "host": { "macos": { "minimumOS": "26.0" } },
  "packages": ["local/settings"]
}
```

```text modules/settings/module.contract
module:
  async openSettings() -> bool
```

The button with `Meta+,` is the **Settings…** item in the app menu. Every
window that shows it sends the same command.

```contract app.contract
use openSettings from "local/settings"

routes nav:
  home "/"
  notfound

component App:
  mutation opened as shape bool
  action settings:
    send opened = openSettings()
  action another:
    openWindow(path("home"), reuse=false)
  view:
    column padding=24 gap=12:
      button "Settings" press=settings aria-keyshortcuts="Meta+," testId="settings"
      button "New window" press=another testId="another"
      if failed(opened):
        text "Settings could not open." role="alert"
```

The model and the scene are static, so all windows share them. The scene is
added once per process, and later commands bring the same window forward.

```swift modules/settings/macos/Settings.swift
import AppKit
import ExactAppModules
import ExactModules
import SwiftUI

@MainActor @Observable
final class ReviewSettings {
  static let shared = ReviewSettings()
  var newCards = 20
}

private struct ReviewPane: View {
  @Bindable var settings: ReviewSettings

  var body: some View {
    Form {
      Stepper("New cards a day: \(settings.newCards)", value: $settings.newCards, in: 0...100)
    }
    .padding()
  }
}

final class SettingsModule: ExactModule {
  private static let scene = {
    let scene = NSHostingSceneRepresentation {
      Settings { ReviewPane(settings: .shared) }
    }
    NSApplication.shared.addSceneRepresentation(scene)
    return scene
  }()

  func openSettings(
    context: CallContext, args: LocalSettings_OpenSettingsArgs
  ) async throws -> Bool {
    Self.scene.environment.openSettings()
    return true
  }
}
```

### Tell the system which rows are selected

On iOS and macOS, a list with `bind` keeps the keys of selected rows after
the rows scroll away. Pass those keys to a view in your module and let it
map each one to your
[App Entity](https://developer.apple.com/documentation/appintents/appentity).
The system asks for the identifiers when it needs them, on iOS 18.4 and
macOS 15.4 or later.

Add `"local/library"` to `packages` and save this as
`modules/library/module.contract`.

```text
module:
  view article-selection:
    prop keys: string[]
```

Put the list and the view in one positioned box. With `pointer-events="none"`
the rows keep their taps and clicks.

```contract
use article-selection from "local/library"

component App:
  state articles: string[100] = ["A", "B", "C"]
  state selected: string[100]? = some([])
  derive keys = match selected { case some(ids) => ids, case none => [] }
  view:
    column position="relative":
      list virtualized=true bind=selected height=290:
        for article in articles key=article:
          button article height=48
      article-selection keys=keys position="absolute" inset=0 pointer-events="none"
```

In `modules/library/apple/Library.swift`, set the view's
[`appEntityUIElementProvider`](https://developer.apple.com/documentation/uikit/uiview/appentityuielementprovider)
whenever the keys change. Import UIKit or AppKit by name, because Swift adds
this property only to a file that imports it beside App Intents. Replace
the entity and its query with your own.

```swift
import AppIntents
import ExactAppModules

#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

struct ArticleEntity: AppEntity {
  static let typeDisplayRepresentation: TypeDisplayRepresentation = "Article"
  static let defaultQuery = ArticleQuery()
  let id: String
  var displayRepresentation: DisplayRepresentation { .init(title: "\(id)") }
}

struct ArticleQuery: EntityQuery {
  func entities(for ids: [String]) async throws -> [ArticleEntity] {
    ids.map(ArticleEntity.init)
  }
}

final class LibraryModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Selection.tag: Selection.factory { _, events in Selection(events: events) }]
  }
}

private final class Selection: LocalLibrary_ArticleSelection {
  private let anchor = ExactNativeView()
  override var view: ExactNativeView { anchor }

  override func update(_ props: Props) {
    guard #available(iOS 18.4, macOS 15.4, *) else { return }
    let keys = props.keys
    anchor.appEntityUIElementProvider = { view, context in
      guard context.requests.contains(.selected) else { return [] }
      return keys.map { key in
        AppEntityUIElement(
          identifier: EntityIdentifier(for: ArticleEntity.self, identifier: key),
          bounds: view.bounds, state: .init(isSelected: true))
      }
    }
  }
}
```

The provider reports the selection only. Each element has the bounds of the
list, because a selected row may have no view. For number keys, declare the
prop as `int[]` and convert each key to your entity's identifier.

The system can also ask which rows are
[in a rectangle](https://developer.apple.com/documentation/appintents/appentityuielementscontext/elementsrequest/visible(rect:)).
Let each row answer for itself. Add a second view to `module.contract`.

```text
  view article-row:
    prop article: string
    prop selected: bool
```

Let it fill each row. The row itself cannot be positioned, so the view goes
into a positioned box inside the row.

```contract
use article-selection, article-row from "local/library"

component App:
  state articles: string[100] = ["A", "B", "C"]
  state selected: string[100]? = some([])
  derive keys = match selected { case some(ids) => ids, case none => [] }
  view:
    column position="relative":
      list virtualized=true bind=selected height=290 estimated-item-height=48:
        for article in articles key=article:
          button padding=0:
            column position="relative" padding=14:
              text article
              article-row article=article selected=keys.includes(article) position="absolute" inset=0 pointer-events="none"
      article-selection keys=keys position="absolute" inset=0 pointer-events="none"
```

In `Library.swift`, add `Row.tag: Row.factory { _, events in Row(events: events) }`
to `views`, and this class.

```swift
/// Each row makes one of these and drops it when the row leaves the list.
private final class Row: LocalLibrary_ArticleRow {
  private let anchor = ExactNativeView()
  override var view: ExactNativeView { anchor }

  override func update(_ props: Props) {
    guard #available(iOS 18.4, macOS 15.4, *) else { return }
    let (article, selected) = (props.article, props.selected)
    anchor.appEntityUIElementProvider = { view, context in
      let visible = context.requests.contains { request in
        guard case .visible(let rect) = request else { return false }
        return rect.intersects(view.bounds)
      }
      guard visible else { return [] }
      return [
        AppEntityUIElement(
          identifier: EntityIdentifier(for: ArticleEntity.self, identifier: article),
          bounds: view.bounds, state: .init(isSelected: selected))
      ]
    }
  }
}
```

The rectangle and the bounds are in the coordinates of the row's own view, so
they stay right when the list scrolls or a row changes its height. The list
keeps some rows ready outside the screen. They answer only if the rectangle
reaches them. If the system asks for the selection and a rectangle at once, a
selected row in the rectangle is in the answer twice, once from each view.

On iOS, `bind` on a list needs a standalone app. To try this in Simulator, run
`exact dev ios` with a CLI installed from a clone of Exact. It
[links the whole app](https://exact.expo.dev/docs/platforms/ios#link-the-whole-app-from-a-checkout).
Siri also needs your entity type in the app's App Intents metadata, which Exact
does not extract from a module yet.

### Embed a child controller on iOS

To put the system dictionary inside a Contract sheet, create a local
`lookup` module with this `module.contract`.

```text
module:
  view word-lookup:
    prop term: string
```

Add `"local/lookup"` to `packages` in `app.json`. Import
`use word-lookup from "local/lookup"` and put
`word-lookup term=word width="100%" flex=1` in the sheet's column.
In `modules/lookup/ios/Lookup.swift`, return the controller that supplies
the view.

```swift
import ExactAppModules
import UIKit

final class LookupModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Lookup.tag: Lookup.factory { _, events in Lookup(events: events) }]
  }
}

private final class Lookup: LocalLookup_WordLookup {
  private var dictionary: UIReferenceLibraryViewController?
  override var viewController: UIViewController? { dictionary }

  override func update(_ props: Props) {
    if dictionary == nil {
      dictionary = UIReferenceLibraryViewController(term: props.term)
    }
  }
}
```

Supply the controller by the end of the first `update(_:)` and keep it
for the life of the mount. If you supply neither `viewController` nor
`view`, Exact refuses the mount. If the first update throws, `destroy()`
still runs, so allow for a controller that was never created.

Exact waits until the widget has a size in the window and its owner is
on screen or being presented. It then adds the child and sizes its view.
UIKit forwards appearance callbacks. Closing the route removes the child
before `destroy()`.

This example looks up one word per sheet visit. If the word arrives
later, put the widget inside an `if` that waits for a nonempty word.
Reopening the sheet creates a fresh controller for the new word.

### Show a hosted page on iOS

For a hosted checkout, use an app-owned widget in place of `iframe`.
Run `exact module new hosted-page` and replace the contents of
`modules/hosted-page/module.contract` with this declaration.

```text
module:
  view hosted-page:
    prop url: string
    event navigated(url: string)
    event navigationFailed(reason: string)
```

Add `use hosted-page from "local/hosted-page"` to `app.contract`. In
`ios/HostedPage.swift`, replace the starter `read` method with a view factory
as in [Shop’s UIKit provider](../apps/shop/modules/item-entry/ios/ItemEntry.swift).
Return a `WKWebView` from `view`. Load `props.url` on the first update and
when it changes.

When the page fills a route, let the navigation bar follow the page as
it scrolls. In your widget instance, return the web view’s scroll view
even while the document is loading.

```swift
override var view: UIView { webView }
override var contentScrollView: UIScrollView? { webView.scrollView }
```

Put the widget directly under the route. A widget whose root is a
`UIScrollView` already supplies that view. An override can return a scroll
view inside the widget. Exact waits for that view to scroll vertically
before attaching it to the bar. This keeps the large title expanded while
WebKit lays out the first page. No navigation observer is needed.

If two views compete, use `navigationScroll` to name a Contract scroller.
That choice takes precedence. See
[Duo Lab’s hosted page](https://github.com/expo/exact/blob/main/apps/duo-lab/modules/guide-list/ios/GuideList.swift).

To go back through links before leaving a pushed page, set
`navigationBack="back"` on the navigation root. Put one `hosted-page`
directly under the pushed route, beside its `header`. In the iOS provider,
make the instance conform to `ExactNavigationHistory` and add this property.

```swift
var navigationBack: ExactNavigationBack {
  .init(webView, canGoBack: \.canGoBack) { $0.goBack() }
}
```

Keep the same web view mounted. Leave `allowsBackForwardNavigationGestures`
off so only one recognizer handles the leading edge. While WebKit has a
previous page, Back and a completed edge swipe each go back one page.
The arrow follows the drag. To cancel, drag a short way, pause and lift.
Both histories stay intact. A drag from inside the page stays in the page. When
`canGoBack` becomes false, the button and swipe return to the route.

This works in a standalone iOS app with a native bar. A route or inspector
guard takes precedence. Only visible, interactive widgets with nonempty
bounds count. If two such widgets offer history, Back belongs to the route
even if only one has a previous page. For a custom view, change the observed
flag on the main actor. This hook does not add WebKit’s page preview or
forward gesture, and does not apply to an `iframe` or to other hosts.
See the [working widget and stack](https://github.com/expo/exact/tree/main/apple/tool/tests/native_views/hosted/).

Choose which HTTPS origins to allow. Check the initial URL, links and
redirects against that list. Use the
[navigation delegate](https://developer.apple.com/documentation/webkit/wknavigationdelegate)
to report when the main page loads or fails. Decide whether to allow new
windows in the [UI delegate](https://developer.apple.com/documentation/webkit/wkuidelegate).
In `destroy()`, stop loading and set both delegates to `nil`.

If the widget can switch documents, add `prop requestID: number` and
include `requestID` in both event payloads. In Contract, increment the ID
for each load or retry, even when returning to the same URL. Keep the ID
when only the tint changes.

In Swift, start a load only when the ID changes. Pair the ID with the
`WKNavigation` returned by `load` and ignore callbacks for other
navigations. Return the paired ID with each event. The selection can
change after Swift emits the event, so check that the ID still matches
in Contract before changing state. The native views recipe in the Contract
reference shows both checks under “Matching delayed events to a page load”.

### Fit a short HTML note to the pane on iOS and macOS

For a `WKWebView` between native rows, set the width in Contract and leave
the height automatic. Call `events.intrinsicSize` with **the assigned width
and the height measured at that width**. Exact uses the last pair as an
aspect ratio until the next report. A 320 × 120 note can briefly occupy
640 × 240 after a resize. If the text now needs 60 points, send 640 × 60.

The built-in reader's measurement helper is internal. This widget measures
a block of trusted HTML from the app. It assumes static content in normal
flow, no viewport insets and no links or scripts. It passes input through
so the outer Contract view handles scrolling.

Add `"local/note"` to `packages` in `app.json`. In
`modules/note/module.contract`, declare the HTML fragment.

```text
module:
  view inline-note:
    prop html: string
```

In `app.contract`, give WebKit a one-point minimum so it can lay out
before the first measurement.

```text
use inline-note from "local/note"

component App:
  state narrow = false
  state note = "Keep your <strong>receipt</strong> until the return period ends."
  action shorten:
    note = "All done."
  action resize:
    narrow = !narrow
  view:
    scroll overflow-y="scroll" width="100%" height="100%":
      column width=(narrow ? 160 : 320):
        button "Change width" press=resize
        inline-note html=note width="100%" min-height=1
        button "Shorten note" press=shorten
```

Put the shared provider in `modules/note/apple/Note.swift`. A change in
the pane's width can happen without a prop update. Check `bounds.width`
after native layout and when the current navigation finishes. Ignore
height-only changes so applying a report cannot start a measurement loop.

```swift
import ExactAppModules
import WebKit

final class NoteModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Note.tag: Note.factory { _, events in Note(events: events) }]
  }
}

private final class Note: LocalNote_InlineNote {
  private let page = NotePage()
  override var view: ExactNativeView { page }

  override func update(_ props: Props) {
    page.show(props.html, events: events)
  }

  #if os(macOS)
    override func snapshot(_ reply: @escaping @MainActor (NSImage?) -> Void) {
      page.picture(reply)
    }
  #endif

  override func destroy() {
    page.close()
  }
}

private final class NotePage: WKWebView, WKNavigationDelegate {
  weak var events: ExactNativeEvents?
  private var navigation: WKNavigation?
  private var ready = false
  private var lastWidth: CGFloat = 0
  private var request = 0

  #if os(macOS)
    private var waiting: [@MainActor (NSImage?) -> Void] = []

    func picture(_ reply: @escaping @MainActor (NSImage?) -> Void) {
      guard let navigation else { return reply(nil) }
      guard ready else { return waiting.append(reply) }
      takeSnapshot(with: nil) { [weak self] image, _ in
        reply(self?.navigation === navigation ? image : nil)
      }
    }
  #endif

  func close() {
    events = nil
    navigationDelegate = nil
    stopLoading()
    reset()
  }

  private func reset() {
    navigation = nil
    ready = false
    #if os(macOS)
      let replies = waiting
      waiting.removeAll()
      for reply in replies { reply(nil) }
    #endif
  }

  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
    if let navigation, navigation === self.navigation { reset() }
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: Error
  ) {
    if let navigation, navigation === self.navigation { reset() }
  }

  func show(_ html: String, events: ExactNativeEvents) {
    reset()
    self.events = events
    request += 1
    navigationDelegate = self
    #if os(iOS)
      isUserInteractionEnabled = false
      scrollView.contentInsetAdjustmentBehavior = .never
    #endif
    navigation = loadHTMLString(
      """
      <!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
      <style>body{margin:0;font:18px/24px system-ui}main{display:flow-root}</style>
      <main>\(html)</main>
      """, baseURL: nil)
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    guard let navigation, navigation === self.navigation else { return }
    ready = true
    #if os(macOS)
      let replies = waiting
      waiting.removeAll()
      for reply in replies {
        if navigation === self.navigation { picture(reply) } else { reply(nil) }
      }
    #endif
    lastWidth = 0
    measure()
  }

  #if os(iOS)
    override func layoutSubviews() {
      super.layoutSubviews()
      measure()
    }
  #else
    override func layout() {
      super.layout()
      measure()
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
  #endif

  private func measure() {
    let width = bounds.width
    guard ready, events != nil, width != lastWidth else { return }
    lastWidth = width
    request += 1
    guard width > 0 else { return }
    readHeight(width, request, attempt: 0)
  }

  private func readHeight(_ width: CGFloat, _ stamp: Int, attempt: Int) {
    guard stamp == request, events != nil, bounds.width == width else { return }
    callAsyncJavaScript(
      """
      const box = document.querySelector("main").getBoundingClientRect();
      if (Math.abs(innerWidth - width) >= 1 || Math.abs(box.width - width) >= 1) return null;
      return Math.max(1, Math.ceil(box.height));
      """, arguments: ["width": width], in: nil, in: .defaultClient
    ) { [weak self] result in
      guard let self, self.request == stamp, self.bounds.width == width,
        case .success(let value) = result
      else { return }
      if value is NSNull, attempt < 8 {
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(1 << attempt)) {
          [weak self] in self?.readHeight(width, stamp, attempt: attempt + 1)
        }
        return
      }
      guard let h = value as? NSNumber, h.doubleValue.isFinite, h.doubleValue > 0 else { return }
      self.events?.intrinsicSize(CGSize(width: width, height: h.doubleValue))
    }
  }
}
```

At the initial scale, one CSS pixel is one point. WebKit can report a
640-point viewport while the text still wraps at 320 points. Check both
the viewport and the full-width `main` box, allowing for rounding. Read
the box height in the same turn. The document's scroll height can include
the old viewport and prevent shrinkage.

A hidden document can miss animation frames. Swift retries a width
mismatch up to eight times, doubling the delay from 1 to 128 milliseconds.
If the widths still disagree, it sends nothing.

The navigation check ignores a previous load. The request number rejects
late measurements even if the pane returns to the same width. Clearing
`events` on teardown stops delivery when the row retires.

Press **Change width** twice. The lower button should move down and
then back up. Press **Shorten note** at the original width. The button
should move up again as the new document fits on one line.

On macOS, override `ExactNativeInstance.snapshot` when AppKit cannot draw
the view's contents. Here the note waits for its document to load and asks
WebKit for the visible page. Reply once on the main actor with an image
that replaces the view's drawing or with `nil` to keep AppKit's drawing.
The note replies with `nil` if its document changes during capture. All
views share a two-second deadline. The host ignores late replies.

To capture a hidden page, launch the app with
`--exact-background --exact-probe report.json --exact-snapshot-png page.png`.
The launch probe waits for deferred native views to mount. The control
socket's `snapshot` asks only the views already mounted when the request
arrives. A capture with `"scope":"window"` uses the window server.

### Show a sentence on the outer display of iPhone Duo

Keep the camera controls and notes on the inner display. Pass only the
current sentence to a [camera capture accessory](https://developer.apple.com/documentation/swiftui/cameracaptureaccessory).
Build with Xcode 27.1 or later. On iOS 27.1 or later, the system decides
when to show the accessory. SwiftUI supplies the scene role. Leave the
scene manifest and entitlements unchanged.

Start with an iOS app and run `exact module install camera`. In
`app.json`, add `"media.camera"` to `grants` and set
`apple.permissions.NSCameraUsageDescription` to a reason such as
“Show the rear camera during practice.” Add `prop sentence: string`
under `view camera-preview:` in `modules/camera/module.contract`.

Use this camera screen in `app.contract`. It starts a live preview after
permission and stops it by removing the widget. It saves no recording.

```contract
use requestCamera, camera-preview from "local/camera"

component App:
  state active = false
  state sentence = "Read this aloud."
  mutation permission as shape bool then authorized
  action authorized:
    active = permission ?? false
  action start:
    send permission = requestCamera()
  action advance:
    sentence = "Try the next sentence."
  action stop:
    active = false
  view:
    column:
      if active:
        camera-preview sentence=sentence width="100%" height=320
        text "Private notes"
        button "Next" press=advance
        button "Stop" press=stop
      else:
        button "Start" press=start
```

The preview uses the rear camera on iPhone by default. Add these
definitions at file scope in `modules/camera/apple/Provider.swift`.
The label reports availability to the operator. Only the content inside
`CameraCaptureAccessory` goes outside.
Keep the registration in place while unavailable so iOS can report when
it becomes available again.

```swift
#if os(iOS)
import SwiftUI

@MainActor
private final class PromptModel: ObservableObject {
  @Published var sentence = ""
}

private struct Prompt: View {
  @ObservedObject var model: PromptModel
  @State private var available = false

  var body: some View {
    let sentence = model.sentence
    if #available(iOS 27.1, *) {
      Text(available ? "Outer display available" : "Outer display unavailable")
        .padding(6)
        .background(.regularMaterial)
        .sceneAccessory {
          CameraCaptureAccessory {
            Text(sentence).font(.largeTitle).padding()
          }
          .onAvailabilityChange { available = $0 }
        }
    }
  }
}
#endif
```

Add these members inside `Surface`. Attach the hosting controller to the
camera view's nearest controller while the preview is in a window.

```swift
  #if os(iOS)
  let model = PromptModel()
  lazy var prompt = UIHostingController(rootView: Prompt(model: model))

  override func didMoveToWindow() {
    super.didMoveToWindow()
    var node: UIResponder? = window == nil ? nil : next
    while let current = node, !(current is UIViewController) { node = current.next }
    let parent = node as? UIViewController
    guard parent !== prompt.parent else { return }
    if prompt.parent != nil {
      prompt.willMove(toParent: nil)
      prompt.view.removeFromSuperview()
      prompt.removeFromParent()
    }
    if let parent {
      parent.addChild(prompt)
      prompt.view.backgroundColor = .clear
      prompt.view.frame = bounds
      prompt.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      addSubview(prompt.view)
      prompt.didMove(toParent: parent)
    }
  }
  #endif
```

Add these lines at the start of the existing `Feed.update(_:)`, before
`guard preview.select(props.front)`. Pressing **Next** changes the
sentence even when the lens stays the same. The preview keeps its
hosting controller and availability observer.

```swift
    #if os(iOS)
      surface.model.sentence = props.sentence
    #endif
```

If a router keeps the camera screen mounted, set `active` to false
when leaving it. In a recorder, mount the accessory on the existing
camera view so both use one session.

If the camera cannot start, the preview and its availability label stay
hidden. To check the prompt in the simulator without a camera, temporarily
set `state active = true` and set a breakpoint on the lens guard. It stops
once when the preview mounts. Continue, press **Next** and check at the
second stop that `surface.model.sentence` is the new sentence and
`props.front` is still `false`.

Restore `state active = false` and run the app full screen on the inner
display of a fully open iPhone Duo. Start the rear camera, press
**Next** and check that only the sentence changes outside. Check that
the prompt disappears when availability ends, on **Stop** and on leaving
the screen.

### Show a quiz on an external display

On iOS and iPadOS 27 or later, keep the answer and grading buttons on
the device and show the question on a projector. Copy `modules/projector`
from the [quiz fixture](../apple/tool/tests/native_views/projector/) into
your app. In `app.json`, add `"local/projector"` to `packages` and set
`host.ios.minimumOS` to `"27.0"`. Mount the view beside your controls.

```contract
use quiz-projector from "local/projector"

component App:
  state revealed = false
  action reveal:
    revealed = true
  view:
    column:
      button "Reveal" press=reveal
      quiz-projector question="Two plus three?" answer=(revealed ? "Five" : "") width=1 height=1
```

The provider registers a [scene accessory](https://developer.apple.com/documentation/uikit/presenting-content-on-a-connected-display)
and passes it only these two properties. Pass an empty answer until it
may be seen. After a reconnect, the display shows the current values.

An app with one window needs no scene setting. To let people open several
quiz windows on iPad, [mark a route `window=new`](https://exact.expo.dev/docs/learn/windows),
which makes the build declare support for multiple scenes. Each window
registers its own accessory and UIKit chooses which one to present.
Until UIKit presents it, the display can mirror the device. Check the
projector before you show private material.

## Ask for access

Add a line such as `requires media.camera` inside the module section.
Authorize the same capability in the app's `grants`. A declaration and a
platform prompt serve different purposes. The person using the device
can still deny access.

To hear when APNs replaces a token while the app is running, add
`requires notifications.push` under `module:` and `"notifications.push"` to
`grants` in `app.json`. Implement this method on the module’s `ExactModule`
subclass in `ios/`.

```swift
func pushRegistration(_ result: Result<Data, Error>) {
  switch result {
  case .success(let token): updateRegistration(token)
  case .failure(let error): registrationFailed(error)
  }
}
```

Supply the two handlers in your module. Check which account is signed in
before sending the new token to your server. The host calls the method on
the main actor in each live session, in the order UIKit reports results.
An error leaves the module listening. There is no replay when a session opens.

The requirement selects the callback and the APNs entitlement in a
standalone iOS build from source. It does not prompt or start registration.
After opt-in, call `UIApplication.shared.registerForRemoteNotifications()`
or use [`subscribePush()`](PACKAGES.md#register-for-push) for one result per
call. For live registration, enable push on the app identifier and sign
with a matching profile. Prebuilt hosts, other platforms and Rust providers
cannot use this callback. Remove the requirement there.

Local reminders need no push grant. In a standalone iOS, macOS or Android app
without collections, use `scheduleLocal` with `notifications.deliver` to show a
reminder now or at a [set time](PACKAGES.md#remind-at-a-set-time). On iOS,
leave out Canvas drawers in `data/`. For `surfaces` or `worlds` on iOS or
macOS, build from an Exact checkout.

On Linux, use `scheduleLocal` with the same grant in an app that meets its
[Linux requirements](PACKAGES.md#exactnotifications). `exact check` refuses a
set time there.

On iOS and macOS, your own provider can instead request authorization directly
from `UNUserNotificationCenter`. To post from your own Android provider,
declare `android.permission.POST_NOTIFICATIONS` in the module's
`android/AndroidManifest.xml`, approve it in the app's `android.permissions`
and request it from a foreground `present` operation.

For camera capture, supply a localized, nonblank purpose in
`apple.permissions.NSCameraUsageDescription`. On Android, declare
`android.permission.CAMERA` as a literal `uses-permission` in the package's
`android/AndroidManifest.xml` and approve it in the array
`android.permissions` of `app.json`. The top-level `permissions`, with usage
text for each name, is for the [standard packages](PACKAGES.md).
Ask for access from the foreground request. For example, call
`try await self.context.request(.camera, for: call)` in Swift or
`context.requestPermission("android.permission.CAMERA")` in Kotlin.

In Kotlin, `requestPermission` returns `false` when access is denied. It
throws `SecurityException` if Android interrupts the request without an
answer, and the call fails unless you catch it. To report that case, catch
the exception and return your own result, such as `"unanswered"` from an
operation declared `-> string`.

When Android needs related permissions together, make one request. For
example, on Android 14 or later a photo browser can ask for image access
and access to selected photos in the same dialog. Declare both permissions
in the module and approve both in `app.json`.

```kotlin
val images = "android.permission.READ_MEDIA_IMAGES"
val selected = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED"
val grants = context.requestPermissions(listOf(images, selected))
val access = when {
    grants.getValue(images) -> "all"
    grants.getValue(selected) -> "selected"
    else -> "denied"
}
```

Pass a nonempty list of distinct names. The same foreground and
interruption rules apply as for `requestPermission`.

On Apple, `media.microphone` needs a nonblank purpose in
`apple.permissions.NSMicrophoneUsageDescription`, and `photos.library`
needs one in `apple.permissions.NSPhotoLibraryUsageDescription`.

For [photo access on Android through API 32](https://developer.android.com/about/versions/14/changes/partial-photo-video-access),
limit the legacy permission in the module's `android/AndroidManifest.xml`.

```xml
<uses-permission android:name="android.permission.READ_EXTERNAL_STORAGE"
                 android:maxSdkVersion="32"/>
```

Approve the permission by name in `android.permissions`. The limit also
applies if another module requests the same permission without a limit.
On newer Android versions, declare and request the media permissions you use.

For a Swift provider that uses Private Cloud Compute on iOS, declare
`requires device.private-cloud-compute` in the module and add
`"device.private-cloud-compute"` to the app's grants. When the app links
the provider, Exact requests the
[Private Cloud Compute entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.private-cloud-compute).
Request access from Apple
and sign with a provisioning profile that includes the capability.

For Sign in with Apple on iOS and macOS, declare `requires signin.apple`
in the provider's `module.contract` and add `"signin.apple"` to `grants`
in `app.json`. When the app links that provider, Exact requests the
[Sign in with Apple entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.applesignin)
with the value `["Default"]`. Enable the capability for the app ID. When
signing for an iOS device, use a provisioning profile that includes it.

For a Mac release, use a Mac development profile and its signing identity.

```sh
exact build macos --release --profile direct --sign-identity "$IDENTITY" \
  --provisioning-profile Probe.provisionprofile
```

Exact checks the profile against the app ID, team, certificate and restricted
entitlements, then embeds it in `Contents/embedded.provisionprofile`.
The profile must authorize `com.apple.developer.applesignin = ["Default"]`.
The provider cannot run with ad hoc signing or `exact dev macos`.

To sign externally, run `exact build macos --unsigned`, adding `--release` for a release.
For example, the builder writes `Probe.entitlements.plist` beside
`Probe.app`. It prints the plist path (`result.entitlements_path` with
`--json`).

Exact reports `build.entitlements-conflict`
(`exact explain build.entitlements-conflict` prints its full text)
if it cannot verify an existing plist or if a directory, symlink or other
non-regular entry blocks the digest path (`work/Probe.entitlements.sha`
in this example). Rebuild with a fresh `--out` directory. To reuse the
same directory, first move aside the plist, if present, and any entry
blocking the digest path.

Embed a Mac development or Mac App Store provisioning profile that sets
`com.apple.developer.applesignin` to `["Default"]`, then sign the app
externally with the generated entitlements. A
[Developer ID profile cannot authorize Sign in with Apple](https://developer.apple.com/help/account/reference/supported-capabilities-macos/).

For a protected device, use the bare grant in both `module.contract` and
`app.json`. Put the purpose text in `apple.permissions`.

| Grant | Purpose key | Hosts |
|---|---|---|
| `device.bluetooth` | [`NSBluetoothAlwaysUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsbluetoothalwaysusagedescription) | iOS, macOS |
| `device.calendar` | `NSCalendarsFullAccessUsageDescription` | iOS, macOS |
| `device.calendar-write-only` | `NSCalendarsWriteOnlyAccessUsageDescription` | iOS, macOS |
| `device.local-network` | `NSLocalNetworkUsageDescription` | iOS, macOS |
| `device.photos` | `NSPhotoLibraryUsageDescription` | iOS, macOS |
| `device.photos-add` | `NSPhotoLibraryAddUsageDescription`, on macOS also `NSPhotoLibraryUsageDescription` | iOS, macOS (optional) |
| `device.health-read` | `NSHealthShareUsageDescription` | iOS, macOS (optional) |
| `device.health-write` | `NSHealthUpdateUsageDescription` | iOS, macOS (optional) |
| `device.motion` | [`NSMotionUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsmotionusagedescription) (optional) | iOS, macOS |
| `device.tracking` | `NSUserTrackingUsageDescription`, and [`NSUserTrackingMarkdownUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsusertrackingmarkdownusagedescription) (optional) | iOS |
| `geolocation` | `NSLocationUsageDescription` or `NSLocationWhenInUseUsageDescription` (optional) | macOS |
| `local-auth` | [`NSFaceIDUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsfaceidusagedescription) | iOS |

The builder writes the text to `Info.plist`. It refuses to build without one,
unless the table says optional. Give an optional text if the provider uses an
API that asks for it: step counts need the motion text, for example, and the
accelerometer does not. A signed Mac app also gets the entitlement for the
device: Bluetooth, calendars, contacts, photos, camera, microphone or location.
A grant does not ask the person. Your provider does, through the
platform's own API.

Use `device.photos-add` alone to save photos without requesting library
read access. When a selected iOS provider requires either health grant,
the builder writes the corresponding purpose to `Info.plist` and requests
the [HealthKit entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.healthkit).
Enable HealthKit for the App ID and regenerate the provisioning profile
before signing. To [read new samples while the app is
closed](#read-new-health-samples-while-the-app-is-closed) on iOS, add
`device.health-background`.

A Swift provider that uses
[CloudKit](https://developer.apple.com/documentation/cloudkit) on iOS or macOS declares
`requires device.cloudkit`, and the app adds `"device.cloudkit"` to `grants`.
This needs no purpose text. The builder requests the CloudKit
[service](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.icloud-services)
and one container. Its name is `iCloud.` and the bundle ID. This defaults to
`app.id`. Override it with `host.ios.bundleId` on iOS or `--bundle-id` on macOS. For another container, name
it in the app's grant:

```json
{
  "packages": ["local/notes-sync"],
  "grants": ["device.cloudkit iCloud.org.example.shared"]
}
```

An app has one CloudKit container. The
[container environment](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.icloud-container-environment)
is `Production` in a distribution signature and `Development` in any other.
Deploy the schema to production in the CloudKit Console before you ship.
Turn on iCloud for the App ID, assign it the container and
regenerate the provisioning profile. On iOS and macOS, signing checks that
the profile allows the service, container and environment. For a direct Mac
release, run `exact build macos --release --profile direct --sign-identity "$IDENTITY" --provisioning-profile Notes.provisionprofile`.
For external signing, use `--unsigned`. The grant adds no push
notifications. On other hosts, select
a module without the grant, which can reach the container through
[CloudKit Web Services](https://developer.apple.com/library/archive/documentation/DataManagement/Conceptual/CloudKitWebServicesReference/).
A new container requires a new native release.

A Swift provider that reads and writes files in an app's
[iCloud Documents](https://developer.apple.com/documentation/foundation/filemanager/url(forubiquitycontaineridentifier:))
container on iOS or macOS declares `requires device.icloud-documents`. The app
grants it and can name one container. The default is `iCloud.` followed by
the bundle ID used for signing. On the Mac, `--bundle-id` overrides `app.id`.
To share a container across two bundle IDs, name it explicitly.

```json
{
  "packages": ["local/library"],
  "grants": ["device.icloud-documents iCloud.org.example.reader"],
  "host": {
    "ios": {
      "infoPlist": {
        "NSUbiquitousContainers": {
          "iCloud.org.example.reader": {
            "NSUbiquitousContainerIsDocumentScopePublic": true,
            "NSUbiquitousContainerName": "Reader",
            "NSUbiquitousContainerSupportedFolderLevels": "Any"
          }
        }
      }
    }
  }
}
```

[`NSUbiquitousContainers`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsubiquitouscontainers)
is optional. To show the container's `Documents` folder in Files on iOS or
iCloud Drive on the Mac, set it under `host.ios.infoPlist` or
`host.macos.infoPlist` respectively. Both builds refuse an ungranted container.
On the Mac, a build compares the key with the container of its own bundle ID, and
`exact check macos` with that of `app.id`. Name the container in the grant to
satisfy both when you pass `--bundle-id`.

The app is signed for the `CloudDocuments` service, the container and its
environment. On iOS the environment follows the signature. Both platforms accept both
grants, with the same container or with two. To see what the build requests, run
`exact build ios --plan --json` and read `entitlements`. Before you sign, turn
on iCloud for the App ID, assign it the container and regenerate the
provisioning profile. Signing refuses a profile that lacks a value, and names
the container.

For a direct Mac release, use the same signing options as for CloudKit.
For external signing, inspect `entitlements` in `exact build macos --unsigned --plan --json`.
Run the same command without `--plan` to write the app and the plist at
`entitlements_path`. The plist requests `Development` by default and
`Production` with `--release`. Have your signer verify that the profile allows
the container, service and environment, embed it as
`Contents/embedded.provisionprofile` and sign with the generated entitlements.
Exact cannot check an outside signer's profile.

In Swift, call `FileManager.default.url(forUbiquityContainerIdentifier:)` off
the main thread, because it can take a while. It returns `nil` when nobody is
signed in to iCloud. The provider downloads files and coordinates access to
them itself. A new container requires a new native release. On other hosts,
select a module without this requirement. It can read a file the person picks.

A Swift provider that starts its own
[Live Activity](https://developer.apple.com/documentation/activitykit) on iOS declares
`requires device.live-activities`, and the app adds `"device.live-activities"` to `grants`.
The builder then writes
[`NSSupportsLiveActivities`](https://developer.apple.com/documentation/bundleresources/information-property-list/nssupportsliveactivities)
to `Info.plist`. This needs no purpose text. The widget extension that draws the activity
is not part of the build: add it to the finished app and sign the app again.

For a heart rate strap or another Bluetooth device, the provider calls
[Core Bluetooth](https://developer.apple.com/documentation/corebluetooth)
itself. To keep receiving on iOS while the screen is locked, add the second
grant in both files:

```contract
module:
  requires device.bluetooth
  requires device.bluetooth-background
  async heartRate() -> string
```

```json
{
  "packages": ["local/strap"],
  "grants": ["device.bluetooth", "device.bluetooth-background"],
  "apple": {
    "permissions": {
      "NSBluetoothAlwaysUsageDescription": "Reads your heart rate from the strap."
    }
  }
}
```

On iOS, the second grant adds `bluetooth-central` to
[`UIBackgroundModes`](https://developer.apple.com/documentation/bundleresources/information-property-list/uibackgroundmodes).
A Linux module cannot require these grants. On Android, declare
[`android.permission.BLUETOOTH_CONNECT` and `android.permission.BLUETOOTH_SCAN`](https://developer.android.com/develop/connectivity/bluetooth/bt-permissions)
in the module's `android/AndroidManifest.xml` and approve them in
`android.permissions`.

If the app [never derives physical location from Bluetooth scans](https://developer.android.com/develop/connectivity/bluetooth/bt-permissions#assert-never-for-location),
it can say so in the **app's** `android/AndroidManifest.xml`. Android may then
filter some beacons out of scan results.

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.BLUETOOTH_SCAN"
                     android:usesPermissionFlags="neverForLocation"/>
</manifest>
```

Keep the permission in `android.permissions`. A module may request it with
or without this flag. If a library sets the flag, the app must set it too.

To rejoin a subscription after iOS reclaims the process, give the same
Swift module all three grants. Add `requires app.launch` to the module
above and `"app.launch"` to the app's `grants`. Use one of the module's
operations in the app so the builder links it. The
[launch hook](#run-a-module-at-launch-on-ios) gives the first window the
instance that ran before any window opened. Core Bluetooth restores the
subscription. The module owns the manager and saves incoming data.

Check [Apple's relaunch rules](https://developer.apple.com/documentation/technotes/tn3115-bluetooth-state-restoration-app-relaunch-rules)
for the target OS and accessory setup. A pending subscription needs a
matching event. After a restart, unlock the phone once before testing.
The grants alone cannot guarantee a wake. This example covers system
termination under memory pressure and excludes a user force-quit.
To build it, [restore one accessory and read a buffered batch](#restore-one-accessory-and-read-a-buffered-batch-on-ios).

Changing a selected purpose requires a new native release. An update that only
changes an optional text is accepted, but the installed app keeps its old one.

If an SDK asks for another `Info.plist` key,
[set it in `app.json`](https://github.com/expo/exact/blob/main/docs/site/pages/platforms/ios.md#set-a-key-that-an-sdk-asks-for).

Run `exact check ios` to see which keys in `apple.permissions` the selected
providers leave out of `Info.plist`. Use `--strict` to fail the check on a
warning.

On Apple, use `self.context.present(call)` to receive the presenter and
a single-use reply. Use `withSDKResult` for a dedicated callback channel.
Return cleanup code that unregisters the callback or dismisses the view.

`ExactAudioHold` is available only on iOS. In a Swift provider that imports
`ExactModules`, guard its use when sharing code with other Apple platforms.

```swift
#if os(iOS)
let hold = try ExactAudioHold(.voicePrompt)
#endif
```

Keep one hold per player or utterance. Use `.voicePrompt` for a spoken
prompt and `.ambient` for autoplay that follows the silent switch. Stop the player
before calling `hold.end()` in cancellation and completion callbacks. Capture
that player's hold in each callback so a late reply cannot end the next one.
Dropping the last reference also ends the hold.

Equal policies share the session. A conflicting policy, including an active
media recording, throws `ModuleCallError.busy`. Skip autoplay in that case.
The last release notifies other apps and restores the previous category,
mode and options. If another player has changed these settings directly,
the release leaves them alone.

On iOS, an Attach button inside a Contract sheet can use the same
`try await self.context.present(context) { presenter, reply in … }` as a
button on the main page. Present the picker from `presenter` and dismiss
only the picker before sending the reply. The pending state can disable
the button or replace its row with a progress indicator. The same action
can also make the button's screen `inert`, for example to open a recorder
over it. The picker stays with the nearest container from the press that
is still mounted. Give each draft its own mounted container so replacing
the draft dismisses the picker and discards its reply.

The same action can also open or close a `dialog`, an alert, a popover or
a menu. The call waits for that first. The picker then appears in front
of a dialog that the action opened and leaves with that dialog, not with
the container of the button. After a dialog closes, the picker appears over
the screen behind it. A second call during the wait fails with `busy`, as
does a wait longer than two seconds.

If a modal route closes before presentation, another page or sheet covers
the button's page or the sheet is in transition, `failure(result)` reports
the code `busy` for a send named `result`. The action must not push a page
or open a modal route in the same turn. Start the call from a button in
the page, a native bar, a dialog, an alert or a menu.

For browser authentication, declare `requires auth.redirect` and register
a dedicated callback scheme in `host.ios.urlSchemes` or
`host.macos.urlSchemes`. Use
`self.context.authenticate(call, start: url, callback: redirect)`.
The selected provider reserves those schemes for outstanding requests.
If a Mac app uses this grant and omits `host.macos.urlSchemes`, its
custom protocol handlers serve as callbacks for compatibility.

To find out why `authenticate` rejected a response, catch
`ModuleCallError.declaredRefusal(let reason)` in your Swift provider.
If the host gets no URL it can read, the reason is
`Missing authorization response`. For a URL that fails validation,
the host returns a fixed code without the URL or any parameter values.

- `CallbackFragment` means the URL contains a fragment, even if the
  service put `state` there. Exact expects `state` in the query.
- `StateMismatch` means the query has a missing or incorrect `state`.
  `DuplicateState` means it has more than one `state` parameter.
- After removing the query, the host requires the exact callback URL.
  A difference of one trailing slash gives `CallbackTrailingSlashMismatch`.
  Other address differences give `CallbackMismatch`.

On Android, `context.present(intent)` returns an `ExactActivityResult`
with a result code and optional data. If the screen with the pressed button
goes away, the call ends and its activity finishes. Use `context.onStop` to
release observers. For a widget with a separate drawing surface, declare
`separateSurface = true` on the factory. See the
[scanner trial](../android/hybrid/tests/fixtures/scanner/DEVICE.md)
for the tested placements and the retry behavior.

A web `present` operation receives the calling document and an abort signal
in its second argument. Use the document's window for UI. Each live root
owns its pending presentation. A second presentation while the first is
outstanding returns a busy error.

On Linux, a `present` operation in `Presentations` returns `Editor` for a
modal GTK dialog, `WriteText` for `clipboard.write` or `RequestCamera` for
`media.camera` (re-exported from `super::api`). After camera access is
granted, the module's view calls `events.camera(mode, receive)` to stream
frames or scan barcodes. A second presentation while one is pending returns
a busy error.

### Restore one accessory and read a buffered batch on iOS

Give the heart rate module in [Ask for access](#ask-for-access) its two
Bluetooth grants and `app.launch`. Add this to its provider alongside the
generated operation methods. In a foreground operation, after opt-in and
Bluetooth authorization, call `try enable(peripheral.identifier)` for a known
accessory. Keep the restoration identifier stable across builds. The manager
delivers callbacks on the main queue. Reattach the peripheral delegate
immediately in `willRestoreState` and wait for `.poweredOn` before issuing
commands.

Replace the example service and characteristic UUIDs with the accessory's.
Here the accessory holds one batch at a time. It signals on `FF01` and
returns the batch in a single read of `FF02`. The first eight bytes are a
unique batch ID. A signal that arrives before discovery completes stays
pending until the module can read the batch. Use a file protection class
that permits access while locked after the first unlock only if the
app's data policy allows it.

```swift
import CoreBluetooth
import ExactAppModules
import Foundation

final class StrapModule: ExactModule {
  private var receiver: Receiver?

  static let selection = URL.applicationSupportDirectory.appending(path: "strap.selection")

  func enable(_ id: UUID) throws {
    try FileManager.default.createDirectory(
      at: URL.applicationSupportDirectory,
      withIntermediateDirectories: true)
    try Data(id.uuidString.utf8).write(
      to: Self.selection,
      options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    startIfEnabled()
  }

  func launch() { startIfEnabled() }

  private func startIfEnabled() {
    guard receiver == nil, let id = try? String(contentsOf: Self.selection, encoding: .utf8),
      let selected = UUID(uuidString: id),
      CBManager.authorization == .allowedAlways
    else { return }
    receiver = Receiver(selected)
  }

  override func destroy() { receiver = nil }
}

@MainActor
private final class Receiver: NSObject, @preconcurrency CBCentralManagerDelegate,
  @preconcurrency CBPeripheralDelegate
{
  private var central: CBCentralManager!
  private var strap: CBPeripheral?
  private var pending = false
  private let ready = CBUUID(string: "FF01")
  private let batch = CBUUID(string: "FF02")

  private let selected: UUID
  private let service = CBUUID(string: "FF00")

  init(_ selected: UUID) {
    self.selected = selected
    super.init()
    central = CBCentralManager(
      delegate: self, queue: nil,
      options: [CBCentralManagerOptionRestoreIdentifierKey: "strap.batches"])
  }

  func centralManager(_ central: CBCentralManager, willRestoreState state: [String: Any]) {
    let devices = state[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral]
    strap = devices?.first { $0.identifier == selected }
    strap?.delegate = self
  }

  func centralManagerDidUpdateState(_ central: CBCentralManager) {
    guard central.state == .poweredOn else { return }
    if strap == nil {
      strap = central.retrievePeripherals(withIdentifiers: [selected]).first
      strap?.delegate = self
    }
    guard let strap else { return }
    if strap.state == .disconnected { central.connect(strap) }
    if strap.state == .connected { resume(strap) }
  }

  func centralManager(_ central: CBCentralManager, didConnect device: CBPeripheral) {
    if device === strap { resume(device) }
  }

  private func resume(_ device: CBPeripheral) {
    if let found = device.services?.first(where: { $0.uuid == service }) {
      if !subscribe(device, found) { device.discoverCharacteristics([ready, batch], for: found) }
    } else {
      device.discoverServices([service])
    }
  }

  func peripheral(_ device: CBPeripheral, didDiscoverServices error: Error?) {
    if error == nil, let found = device.services?.first(where: { $0.uuid == service }) {
      device.discoverCharacteristics([ready, batch], for: found)
    }
  }

  func peripheral(
    _ device: CBPeripheral, didDiscoverCharacteristicsFor found: CBService,
    error: Error?
  ) {
    if error == nil { _ = subscribe(device, found) }
  }

  private func subscribe(_ device: CBPeripheral, _ found: CBService) -> Bool {
    guard let values = found.characteristics, values.contains(where: { $0.uuid == batch }),
      let signal = values.first(where: { $0.uuid == ready })
    else { return false }
    if !signal.isNotifying { device.setNotifyValue(true, for: signal) }
    readPending(device, found)
    return true
  }

  private func readPending(_ device: CBPeripheral, _ found: CBService) {
    guard pending, central.state == .poweredOn,
      let data = found.characteristics?.first(where: { $0.uuid == batch })
    else { return }
    pending = false
    device.readValue(for: data)
  }

  func peripheral(
    _ device: CBPeripheral, didUpdateValueFor value: CBCharacteristic,
    error: Error?
  ) {
    guard device === strap, error == nil, let found = value.service, found.uuid == service
    else { return }
    if value.uuid == ready {
      pending = true
      readPending(device, found)
    } else if value.uuid == batch, let bytes = value.value, bytes.count > 8 {
      let id = bytes.prefix(8).map { String(format: "%02x", $0) }.joined()
      let file = URL.applicationSupportDirectory.appending(path: "strap-\(id)")
      do {
        try bytes.write(
          to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
      } catch {
        NSLog("Could not store strap batch: %@", error.localizedDescription)
      }
    }
  }
}
```

Have the page operation list the `strap-` files in Application Support
and key rows by batch ID. A repeated read replaces the same file. Keep
the receiver on the module when the window opens. Creating another
manager there would compete for the same restoration identifier.
If the accessory requires an acknowledgment, send it only after the
write succeeds. Handle failed reads and missed signals by querying the
accessory for outstanding batches on reconnect. On opt-out, unsubscribe,
cancel the connection, release the receiver and remove `strap.selection`.

To check on a physical iPhone, confirm the subscription, disconnect the
debugger and lock the phone. Confirm a system memory termination in the
device logs before triggering a batch. Record the process launch,
restoration callback, successful write and first window with timestamps
without logging the payload. Verify that the write precedes the first
window, that opening the app shows one row and that a second signal
causes one read and adds one row.

### Present an AppKit or SwiftUI sheet from a provider

On macOS 26 or later, import `prepareTranslation` from `"@exact/translation"`
and call `send setup = prepareTranslation(source="ja", target="fr")` from a
press. Declare `mutation setup as shape string`. The [reader example](packages/translation/tests/reader/app.contract)
checks the language pair first.

For a provider of your own, use the window that `context.present` passes
to the closure. The [translation provider](packages/translation/swift/Prepare.swift)
hosts its SwiftUI view in a panel. For an AppKit view controller, pass that
controller directly to `NSPanel(contentViewController:)`.

```swift
let _: Void = try await context.present(call) { window, reply in
  let owner = Preparation(reply)
  let view = Setup(pair: pair, owner: owner)
  let sheet = NSPanel(contentViewController: NSHostingController(rootView: view))
  sheet.styleMask = [.titled]
  owner.dismiss = { [weak sheet, weak window] done in
    if let sheet { window?.endSheet(sheet) }
    done()
  }
  window.beginSheet(sheet) { _ in owner.finish(.failure(CancellationError())) }
  return { owner.finish(.failure(CancellationError())) }
}
```

The panel keeps the view and its `translationTask` alive. The task calls
`try await session.prepareTranslation()` and passes success or failure
to `owner.finish`. The Cancel button and the cleanup closure returned to
`present` use the same owner. It takes the reply once, clears it before
ending the sheet and ignores late completions. Switching windows leaves
the sheet in place. Closing the requesting window revokes the call.

### Cover the page with a transparent Android view

Android draws a native view behind the page and clears the page above it,
so text and images under the view's transparent parts disappear. For a
view above the whole page, such as confetti or a splash that opens to show
the page, mark the instance with `ExactNativeInstance.WindowOverlay`:

```kotlin
class Confetti(context: Context, events: ExactNativeEvents) :
    ExactNativeInstance(events), ExactNativeInstance.WindowOverlay {
    override val view = ConfettiView(context)
    override fun setProps(props: Map<String, String>) {}
}
```

Put the view last on the page. It also draws above text fields, videos and
anything that comes after it. A `dialog` or sheet has its own window and
stays above it. Add `pointer-events="none"` so that taps reach the page.

### Bring a call transport to iOS

If your Swift provider handles calls while the app is running, declare
both requirements in its `module.contract`. For example, a calling app
can expose a button to start a call.

```text
module:
  requires media.microphone
  requires device.calls
  present start() -> bool
```

Approve both capabilities in `app.json`. Put the microphone explanation
in `apple.permissions`. Use the bare grant names in both files.

```json
{
  "packages": ["local/transport"],
  "grants": ["media.microphone", "device.calls"],
  "apple": {
    "permissions": {
      "NSMicrophoneUsageDescription": "Let the other caller hear you."
    }
  }
}
```

Use the provider in the app and run `exact check ios`. Rebuild the binary.
Exact adds `audio` and `voip` to
[`UIBackgroundModes`](https://developer.apple.com/documentation/bundleresources/information-property-list/uibackgroundmodes).
Leave both out of `host.ios.backgroundModes`. The transport already supplies
both modes. Microphone access alone adds neither.

Keep call handling in one provider. It owns microphone authorization, audio
and call teardown. If you use an `audio` element, omit `audio_session` from
`app.json` so the call transport controls the session.
UIKit video, the `@exact/media` recorder and a separate
provider that requires both `speech.recognize` and `media.microphone` can
replace the call's audio session. Exact refuses to link them alongside the
transport. This includes the installed `local/speech` provider.

To ring a stopped app, add [`@exact/calls`](packages/calls/README.md).
It uses `app.launch` and `device.calls-push` to register with PushKit before
the first window opens. Keep `device.calls` on the transport. Follow the
[call events example](packages/calls/README.md) to run a transport operation
on Answer or Decline while the phone is locked. Call the Swift module
directly from a Contract action. It must work without a window or a user
gesture. The app’s TypeScript, Rust queries and Contract HTTP requests
need a scene. Apps with local or account collections and Canvas apps
queue events until the first scene opens. Request microphone access
beforehand.

To follow CallKit audio activation, import `ExactCalls` and `AVFAudio` in
the transport's iOS source and conform its `ExactModule` subclass to
`ExactCallAudio`. Implement `func callAudio(_ session: AVAudioSession,
active: Bool)` on the main actor. Forward the session and flag to the
media engine. CallKit controls activation, so leave `setActive` to it.

### Continue audio playback on iOS

If a Swift module plays an alarm that should keep sounding after the
screen locks, request background audio in `app.json`.

```json
{
  "app": { "name": "AlarmDemo", "id": "com.example.alarmdemo" },
  "packages": ["local/alarm"],
  "host": { "ios": { "backgroundModes": ["audio"] } }
}
```

Call the module from the app so the builder links the player. Listing
the package alone leaves it unlinked. Leave out `link` when using the
installed module SDK.

Build a standalone app. The builder writes `audio` once in
`UIBackgroundModes`. Check the selection with `exact module inspect ios`.
Adding the mode requires a new binary. For the App Store, use
`ios-archive` to import an externally signed archive.
The built-in `audio` and `video` elements can also use this setting. They
need an [`audio_session`](BUILTINS.md#keep-listening-in-the-background).

The module owns the player and audio session. For playback, set the
[`AVAudioSession` category to `.playback`](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/playback),
activate the session when playback starts and handle interruptions.
The mode doesn't schedule an alarm or launch the app. Verify playback
through screen lock on a physical iPhone. The simulator can keep playing
even without the mode.

### Record a route on iOS

For foreground location, declare `requires geolocation` in `module.contract`,
approve `geolocation` in the app's `grants` and supply a nonblank
`apple.permissions.NSLocationWhenInUseUsageDescription`. Call
`requestWhenInUseAuthorization()` and handle denial in the provider.

For a recording that the user starts in the foreground and that goes on while
the phone is locked, follow the
[TrackProbe example](../apple/tool/tests/fixtures/track-probe/). Declare both
requirements in the recording provider.

```text
module:
  requires geolocation
  requires geolocation.background-updates
  present start() -> string
  present stop() -> string
  stream samples: string loss-tolerant(32)
```

Approve both names in `app.json` and explain what happens after lock.

```json
{
  "grants": ["geolocation", "geolocation.background-updates"],
  "apple": {
    "permissions": {
      "NSLocationWhenInUseUsageDescription": "Record your route while the screen is locked, until you press Stop."
    }
  }
}
```

The builder adds `location` to `UIBackgroundModes` when it links the
recorder. Leave it out of `host.ios.backgroundModes`. Remove the extra
grant when removing the last recorder. A map can keep using `geolocation`.
Adding recording or changing the purpose requires a new binary.

Use a `present` operation for Start. Check the live foreground session with
`self.context.present(call)` and recheck authorization before starting
updates. Never start on a scheduled wake. After termination, resume only
a recording that the user started, from
[`launch()`](#run-a-module-at-launch-on-ios).
Always authorization is refused. Stop updates on Stop, permission
revocation and `destroy()`.

Hold a [`CLBackgroundActivitySession`](https://developer.apple.com/documentation/corelocation/clbackgroundactivitysession)
and read [`CLLocationUpdate.liveUpdates`](https://developer.apple.com/documentation/corelocation/cllocationupdate)
while recording, as TrackProbe does. iOS then starts the app again if it ends
the process during a recording. It does not for `startUpdatingLocation()`.
Both types need `"minimumOS": "17.0"` under `host.ios`.

Two things were tested, each on a different device:

- **Recording while locked, on a physical iPhone.** In a report of 22 December
  2026, an iPhone 17 with iOS 27.2.1 recorded for 14 minutes while locked, with
  `startUpdatingLocation()` and a simulated route. In a second recording, with
  `liveUpdates`, the app was killed and iOS started it again 3 to 4 seconds
  later. That build had no `launch()`, so nothing was recorded until the user
  opened the app.
- **Resuming from `launch()`, on a simulator only.** With iOS 27.3, TrackProbe
  went on recording in the background after it was killed. This has not been
  tried on a locked iPhone.

Before you rely on either, test your recorder on a phone with real movement,
for as long as your users record.

The mode applies to the whole app. Only the approved recorder should
enable it. With `startUpdatingLocation()`, guard the assignment even when
reusing the same Swift source in a foreground build. [Core Location terminates the app](https://developer.apple.com/documentation/corelocation/cllocationmanager/allowsbackgroundlocationupdates)
if the flag is true without the mode. `exact check ios` checks declarations
and cannot detect every Swift assignment.

```swift
let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String]
manager.allowsBackgroundLocationUpdates = modes?.contains("location") == true
```

Use a bounded `lossless(n)` stream or buffer in the provider when every
sample matters. Use `loss-tolerant(n)` if dropping samples is acceptable.
A `latest-value` stream delivers at most one value for each frame of the
display, and at most ten a second while there are no frames, as when the screen
is locked.

### Run a module at launch on iOS

A module can rejoin work that outlived the process, such as a recording,
before a window opens. Declare `requires app.launch` in `module.contract`,
approve `app.launch` in the app's `grants` and add `launch()` to the module.
Write the module in Swift, and use one of its operations, streams or views in
the app, because an unused module is not linked.

```swift
final class RecorderModule: ExactModule {
  func launch() {
    guard UserDefaults.standard.bool(forKey: Track.recording) else { return }
    if track.manager.authorizationStatus == .authorizedWhenInUse {
      track.record()
    } else {
      track.stop()
    }
  }
}
```

The app calls `launch()` once for each process, on the main actor, from
[`application(_:willFinishLaunchingWithOptions:)`](https://developer.apple.com/documentation/uikit/uiapplicationdelegate/application(_:willfinishlaunchingwithoptions:)).
That includes a launch in the background, where no window may follow. The
first window takes over the same instance, so its calls and streams reach what
`launch()` started. Closing that window calls `destroy()`. A later window makes
a new instance without a call to `launch()`.

Return quickly, because the app's first frame waits for `launch()`. Don't ask
for a permission there: no window can show the prompt. A module that requires
the grant and has no `launch()` does not compile. Adding the grant requires a
new binary.

On macOS, a Swift module can use the same grant and `launch()` method to
start a crash reporter before the first window opens. The method runs once
per process, after any launch parts listed in the manifest. The first window
uses that instance. Other windows get their own instances without another
call to `launch()`. Wait for a page call before using the window.
A shared app manifest can keep the grant for iOS or Android. The Mac app
links the hook only when it uses a module that requires the grant.

Android has the same hook, [described below](#run-a-module-at-launch-on-android).
`exact check` refuses a module that requires the grant on other hosts.

Run `exact build ios --sdk simulator --plan --json` to check the module SDK.
A pack with `module_launch` can link the callback. If the pack lacks the hook
or the app also declares background tasks, build from an Exact checkout
without a host pack. [Sign a device build](#sign-externally) separately.

### Run a module at launch on Android

A crash reporter has to start before a page can fail. Declare
`requires app.launch` in `module.contract`, approve `app.launch` in the app's
`grants` and add a `launch` function to the module's Kotlin package:

```kotlin
package exact.local.reporter

import android.app.Application
import android.content.Context

fun launch(app: Application) {
    val next = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, failure ->
        val saved = app.getSharedPreferences("reporter", Context.MODE_PRIVATE)
        saved.edit().putString("last", failure.toString()).commit()
        next?.uncaughtException(thread, failure)
    }
}
```

The app calls it once for each process, on the main thread, from
[`Application.onCreate`](https://developer.android.com/reference/android/app/Application#onCreate())
and before any activity. An activity that Android creates again does not call
it again. Android also starts the process for a service or a push message, where
no page may follow. If several modules require the grant, each one starts.

Return quickly, because the first page waits. Write the module in Kotlin, and
use one of its operations, streams or views in the app, because an unused module
is not linked. Without the grant, `exact check android` refuses the app. A
module that requires it and has no `launch(app)` does not compile.

### Read new health samples while the app is closed

iOS can start the app when HealthKit has new samples. Set a
[HealthKit observer](https://developer.apple.com/documentation/healthkit/executing-observer-queries)
in `launch()`, and declare these grants in `module.contract`:

```contract
module:
  requires app.launch
  requires device.health-read
  requires device.health-background
  present allow() -> bool
  async samples() -> string
  async show(text: string) -> bool
  read shown(kept: bool) -> string
```

```json
{
  "packages": ["local/sleep"],
  "grants": ["app.launch", "device.health-read", "device.health-background"],
  "background_tasks": [{ "id": "nights", "kind": "module", "handler": "keepNights" }],
  "apple": {
    "permissions": { "NSHealthShareUsageDescription": "Shows how long you slept." }
  }
}
```

`device.health-background` signs the
[background delivery entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.healthkit.background-delivery).
It needs `device.health-read` and is for iOS only. For the App ID, turn on
HealthKit with Background Delivery, then regenerate the provisioning profile.
Give the reason as a whole sentence: HealthKit ends the app at the request when
it is very short, such as `Shows sleep.`

```swift
final class SleepModule: ExactModule {
  private let health = HKHealthStore()
  private let sleep = HKCategoryType(.sleepAnalysis)
  private var observer: HKObserverQuery?

  func launch() { observe() }

  func allow(context: CallContext, args: LocalSleep_AllowArgs) async throws -> Bool {
    try await health.requestAuthorization(toShare: [], read: [sleep])
    observe()
    return true
  }

  private func observe() {
    if let observer { health.stop(observer) }
    let (health, sleep, context) = (health, sleep, context)
    let query = HKObserverQuery(sampleType: sleep, predicate: nil) { _, answer, error in
      // HealthKit takes the answer on any thread.
      nonisolated(unsafe) let answer = answer
      Task { @MainActor in
        // HealthKit stops waking an app that leaves its deliveries unanswered.
        defer { answer() }
        guard error == nil, let kept = try? await read(sleep, from: health) else { return }
        UserDefaults.standard.set(kept, forKey: "samples")
        _ = await context.runBackgroundTask("nights")
      }
    }
    health.execute(query)
    health.enableBackgroundDelivery(for: sleep, frequency: .immediate) { _, _ in }
    observer = query
  }
}
```

HealthKit cannot be read while the phone is locked. So call the completion
handler, here `answer`, for a failed read too. Leave the observer running in
`destroy()`: the app can lose its window and still get samples.
A person can turn background delivery off for the app in
Settings > General > Background App Refresh.

`runBackgroundTask` runs a handler of `app.ts` that `background_tasks` lists
with `"kind": "module"`, also while no window is open:

```ts
import { samples, show } from "local/sleep";

type Sample = { start: number; end: number };

export async function keepNights(): Promise<boolean> {
  const nights = JSON.parse(await samples()) as Sample[];
  const seconds = nights.reduce((sum, night) => sum + night.end - night.start, 0);
  const hours = (seconds / 3600).toFixed(1);
  return await show({ text: `${hours} hours asleep` });
}
```

[SleepProbe](../apple/tool/tests/fixtures/sleep-probe/) is the whole app. Its
`read` returns the samples of the last day as JSON.
Show “Access requested” when `allow()` returns because HealthKit skips
the prompt if the person has already granted or denied access to sleep data.

- Declare the handler in Contract as an iOS background task, as
  `contract/reference/APP-JSON.md` describes under "Background tasks on
  iOS". For example, `resource kept = keepNights() as shape bool`. That
  line also runs it when the app opens.
- `runBackgroundTask` returns `true` when the handler completed its task.
  If the handler returns `false` or a string other than `"done"`, Exact does
  not retry and `runBackgroundTask` returns `false` so the module can run the
  task again. One handler runs at a time and a second call waits. After 30
  seconds, or when iOS ends the app's time, pending calls are cancelled and
  the result is `false`.
- The handler has no access to the app's state. It can await the `async`
  operations of `local/*` packages, but not `fetch`. They run on a new instance
  of the module, so keep what both need outside it, such as in `UserDefaults`,
  or in an App Group for a widget.
- Only the module object whose `launch()` ran can run a task. The build
  refuses the task when no module requires `app.launch`, and refuses all
  background tasks in an app with `delivery.json`.

## Open a link in the app

Declare an app route in `app.json` for a custom link that can start the
app or open a screen in an existing session.

```json
{
  "protocol_handlers": [
    { "protocol": "orders-demo", "url": "/open?source=%s" }
  ]
}
```

Declare the `/open` route in Contract. Read the original link with
`searchParam(top(nav), "source")` when that route is active. That call
declares the query parameter. You can also declare it on the route, as in
`open "/open" ?source: string = ""`. A query parameter preserves slashes,
the inner query and the fragment. A path parameter refuses decoded
slashes. Treat the link as external input. Validate its contents before
starting a new operation.

For iOS, macOS and Android, `exact check <host>` and `exact build <host>`
(also with `--plan`) resolve an example link against the app's routes.
The command fails if no route other than `notfound` matches, `%s` fills a
path parameter, the query parameter is undeclared or its type cannot hold
the link. Handlers for `http` and `https`, and those with
`distribution_only: true`, skip this check.

Keep authentication callbacks on distinct schemes. A link cannot resume
an operation from a previous process. The receiving activity, scene or
window owns the navigation.

For **Spotlight results** in a standalone iOS or macOS app without
collections (and on iOS, without Canvas drawers in `data/`, `surfaces`
or `worlds`), let one Swift provider map the selected item to a route.
Add `requires app.spotlight` to its `module.contract` and include
`"app.spotlight"` in the app's `grants`. Only one module in the app can
require this grant.

Other hosts refuse a module that requires `app.spotlight`. In an app
that also runs there, call it under
`if page.platform == "ios" || page.platform == "macos":` with `page`
from [`exactPage()`](BUILTINS.md).

Use the module in Contract, for example by calling an operation that
indexes an article. On iOS and macOS, `exact check` refuses the grant
if the app does not use the module. Then implement the following method
on the module class, here for an app with routes `/` and `/article/:id`.

```swift
static func spotlightRoute(for identifier: String) -> String {
  identifier == "a:7/notes?x=%20#café" ? "/article/7" : "/"
}
```

Each selection supplies the original `CSSearchableItem.uniqueIdentifier`,
even when it launches the app. The method runs on the main actor and can
run before a module instance exists. Return a local path promptly. Check
the current account and send a missing or inaccessible item to the
library. If that needs a database read, return a route that does the
lookup in a resource. The app maintains its own index.

## Rebuild after a native edit

Use the same development build command and output directory. The builder
can reuse the host for a Swift or Kotlin edit or a change to the provider
list when the app still needs the same host features. A new service, SDK,
compiler or target can require a fresh build. The build still links and
packages the current app. Launch the new artifact to exercise the change.

This applies to eligible standalone Apple development builds and the
Android host classes. Apple release builds and some host combinations
retain the full build.

The [Stocktake example](../apps/stocktake/README.md) uses one shared Swift
provider per module and two Android modules with the same external library.
Change a file in `apple/` to rebuild both Apple targets. Put resources,
frameworks and package dependencies under the appropriate platform directory.

## Check an update

Listing a package makes it available. An import used at runtime selects
it. To include a package for a later update, list its full ID in
`app.json` under `link` as well. Every public member of a selected package
enters its target's linked surface. Every grant must already be approved.

On iOS, you can remove the last runtime import and keep the local packages
in your project. The development build can use the prebuilt template again
if nothing else requires a native link. Remove any unused `link` entries
and native settings. Keep only declared package directories and the optional
`Package.resolved` file in `modules/`.

For a native update, obtain `ExactModules.json` from the original signed
artifact. Keep that file as the release baseline. From the updated app
directory, run these commands, substituting the target of that artifact.

```sh
exact module inspect ios --receipt candidate.json
exact push --check --recovery ExactModules.json --candidate candidate.json
```

The first command creates a new file. The second checks compatibility
locally. It does not upload the app or authenticate the source of either
file. A different app, target, public contract, implementation or new
grant requires a new native release. So does adding a protocol handler
or an `infoPlist` key, or changing one. An update can drop a package or
start using a public sibling that was already linked.

For web, publish the complete site together and keep earlier hashed assets
available to open pages. Roll back the whole publication together.
