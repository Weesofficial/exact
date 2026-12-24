<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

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

Use lowercase words separated by hyphens for the slug.
Keep the directory under the app root. Provider files must be regular files.

Then read the part you need:

- [Install a device module](#install-a-device-module): the ready-made camera, scanner, storage and other modules.
- [Port a label scanner](#port-a-label-scanner): read text in a photo on the device.
- [Keep files between launches](#keep-files-between-launches): durable, cached and account files.
- [Send a batch to Supabase on Android](#send-a-batch-to-supabase-on-android).
- [Tell a refresh from a relaunch](#tell-a-refresh-from-a-relaunch): read a process identifier.
- [Choose the public interface](#choose-the-public-interface): members, records and 64-bit integers.
- [Cancel a thumbnail read when its key changes](#cancel-a-thumbnail-read-when-its-key-changes): stop work that a row no longer needs.
- [Implement the same member on each host](#implement-the-same-member-on-each-host): the entry file, libraries and resources for each host.
- [Pin Swift dependencies](#pin-swift-dependencies): one lock for every module's Swift packages.
- [Reuse a Swift package result](#reuse-a-swift-package-result): convert a package's type to the module's.
- [Build for a phone](#build-for-a-phone): preview builds and development signing.
- [Build a widget](#build-a-widget): a native view with props and events.
- [Ask for access](#ask-for-access): grants, permission prompts and location.
- [Open a link in the app](#open-a-link-in-the-app): declare a route for a custom link.
- [Rebuild after a native edit](#rebuild-after-a-native-edit): what a build can reuse.
- [Check an update](#check-an-update): which packages an update can select.

## Install a device module

Run `exact module install camera` from the app directory. Replace `camera`
with another name from the table for each feature you need. The command
writes the provider under `modules/` and adds its `local/` import to
`packages`. Commit the files with your app. Installation leaves permission
decisions to you. Put each grant in `grants` and give each Apple purpose
key a sentence in `apple.permissions` explaining how the app uses the data.

| Name | Hosts | Grants | Apple purpose keys |
| --- | --- | --- | --- |
| `camera` | iOS, macOS, web | `media.camera` | `NSCameraUsageDescription` |
| `contacts` | iOS, macOS | `contacts.read` | `NSContactsUsageDescription` |
| [`maps`](#draw-routes-and-areas-on-the-web) | web | None | None |
| `reminders` | iOS 17+, macOS 14+ | `reminders.write` | `NSRemindersFullAccessUsageDescription` |
| `scanner` | iOS, macOS | None for image bytes | None |
| `speech` | iOS, macOS | `speech.recognize`, `media.microphone` | `NSSpeechRecognitionUsageDescription`, `NSMicrophoneUsageDescription` |
| [`speech-synthesis`](#highlight-the-spoken-text) | iOS, macOS, Android, web | None | None |
| [`storage`](#keep-files-between-launches) | iOS, macOS, Android | `storage.files` | None |

Import the members you use, for example
`use { requestCamera, camera-preview } from "local/camera"`.
Start permission requests from a button press. Show a fallback when the
call fails or the user declines.

- Mount `camera-preview(width="100%", height=160, unavailable=onError)`
  after `requestCamera()` returns true. The error action takes a string.
  Removing the view stops the live feed. On the web use HTTPS or localhost.
- `findContacts(query="Lin")` returns up to 50 matching `AddressEntry`
  values with an identifier, name, first phone number and first email.
  An absent phone number or address is an empty string.
- `addReminder(title="Read", timeZone="America/Los_Angeles", year=2028, month=2, day=29, hour=16, minute=30)`
  saves an alarm on the default list and returns its identifier. Use a
  named time zone. A local time skipped by a clock change fails.
- `startListening(locale="en-US")` needs on-device recognition for that
  locale. If it returns true, use `stopListening()` to release the microphone
  and read the latest transcript. The last phrase can still be partial.

Run `exact check ios` or the corresponding host check, then rebuild the
app. Exercise the prompt and denial paths on a device with the hardware
you plan to use.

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

The [metro example](schema/src/local/install/maps/metro.contract) toggles
a route over a search area. Pass `polygons=[area]` with a `MapPolygon`
that adds `fillColor` to the line fields. Supply at least two distinct
points for a line or three for a polygon. The map closes the polygon.
Use positive widths in CSS pixels and `#rrggbb` or `#rrggbbaa` colors.
Higher `zIndex` paints later. Ties follow list order, polygons first.
Each list needs unique, nonempty IDs. Keep the ID to edit an item and
remove it from the list to hide it. Markers stay above both layers.

## Highlight the spoken text

Run `exact module install speech-synthesis`. Start speech from a button
and pass the language of the text as a BCP 47 tag. A new call replaces
the current utterance, even while the voice loads. The `speech` module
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

`speak` returns a fresh `id`. The latest sample gives that ID in
`word.utterance`. Use `word.charIndex` and `word.charLength` to paint a
highlight over the original string without moving the selection. Both
count UTF-16 code units. In `🍵を飲む`, start 2 and length 1 select `を`.

Clear the highlight when the length is zero. Stop, completion and errors
clear the ID too. The voice chooses the boundaries. Some browsers and
Android engines speak without reporting a usable range. On the web,
canceling this module’s active utterance clears the window’s speech
queue. Calling `cancelSpeech()` while the module is idle leaves the
queue alone.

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

## Send a batch to Supabase on Android

The [Android example](../android/hybrid/tests/fixtures/supabase/README.md)
uses an app-owned `local/supabase` module. A function in `app.ts` calls
`pushNotes({ login, bodies })`. The module restores the anonymous session,
refreshes it if needed and saves the new credentials before the insert.
Only a login identifier crosses into app code. A `secret.keep` grant alone
doesn't give a TypeScript function a store.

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

A declaration describes all the members the provider must implement.
Keep helper functions private. Import a shared record with
`use Reading from "local/meter"` in another declaration. Both packages
must be listed. An import used only for its type brings in no provider.

- Use `async` for a single result. A Contract action can send the call
  to a mutation. For a snapshot read on screen entry, declare a published value.
- Use `present` in place of `async` for foreground UI. Initiate the call
  from a user action. Handle busy, denied and cancelled results.
- Read a published value or a stream as a Contract resource, for example
  `resource last = samples() when shown as shape string else empty()`.
  Closing the gate retires the request. Stop the producer on cancellation.
  An adapter for a push API must bound its own buffering and honor the
  declared delivery policy. Choose `latest-value`, `lossless(n)` or
  `loss-tolerant(n)`. Use a lossless source when every sample matters.
- A view has typed props, events with zero or one payload, and commands.
  Give each command target a stable, unique `id`. Call
  `meter-view.focus(target="first")` from an action after mounting
  `meter-view id="first" label="Meter" height=60`. The view owns cleanup.
  Commands targeting a hidden or retired instance can fail.

TypeScript can await an operation from an async function in `app.ts`.
For example, add `import { describe as describeMeter } from "local/meter"`
and call `await describeMeter({ label: "A" })`.

The module exports each operation under its declared name. Since
`import` is a keyword, give it a local alias with
`import { import as importWord } from "local/meter"` and call
`await importWord({ label: "A" })`.

Use `Uint8Array` for bytes. Keep subscriptions, published values and
view bindings in Contract.

On iOS and macOS, a Swift operation can throw `ModuleCallError.busy` or
`ModuleCallError.invalidArgument`. In an app session, check the rejected
error's `code` in TypeScript or `Failure.code` in Contract for `busy` or
`invalidArgument`. For example, offer a retry for `busy`. The resource,
field and detail stay private. Other Swift errors have no TypeScript code
and use `error` in Contract. An iOS background handler receives the same
TypeScript codes. When a provider throws, both callers receive the
message `native provider declined the request`.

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

On iOS and macOS, store the client in an instance property of your Swift
module. See the
[iOS counter example](https://exact.expo.dev/docs/learn/typescript#keep-a-client-for-one-ios-session).

On Android, make your client class implement `AutoCloseable`. For a class
named `Reader`, call `context.service(Reader::class.java) { Reader() }` in
each operation or stream that needs it. Calls and streams share one instance
per class in that session. Leave the client open when a call returns or a
stream ends. Exact calls `close()` once when the session ends.

### Keep different kinds of IDs distinct

Use `Id<T>` in `module.contract` when two strings identify different kinds of objects.

```text
type Moved = { card: Id<Card>, deck: Id<Deck> }
module:
  async move(card: Id<Card>, destination: Id<Deck>) -> Moved
```

In Contract, use `parseId<Card>("01")` to create a card ID. In Swift, use
`ExactId_Card(rawValue: "01")` and read its `rawValue` to get the original string.
Both compilers reject a card ID passed as the destination. JSON, Kotlin,
Rust and TypeScript keep the string `"01"`. Local modules require string IDs.

For a view prop, you can declare a default in `module.contract` with
`prop card: Id<Card> = "01"`. Omit the prop to use that ID or pass a typed
value such as `card=parseId<Card>("02")` to override it.

### Keep 64-bit IDs and revisions exact

An `int` in `module.contract` is an `Int64` in Swift and a `number` in
Contract and TypeScript. The safe range is **−9007199254740991 through
9007199254740991**, inclusive. On iOS and macOS, an operation rejects
the whole result if any `int` falls outside that range, even inside a
record or list. In `app.ts`, the promise rejects before the caller sees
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
| Web | Export operations from one `web/index.mjs`, `index.js` or `index.ts`. Each receives an options object and a context with an abort signal. Export `implementation(context)` for per-session state. | Use statically resolvable imports within the app. The publisher bundles lazy imports into the same content-addressed module. A second output such as an extracted CSS file requires separate packaging. |
| iOS and macOS | Put shared Swift in `apple/`, and platform-specific files in `ios/` or `macos/`. Give each selected file a distinct name. Import `ExactAppModules`, subclass `ExactModule` and implement the generated method signature. An operation, stream or published value named after a Swift keyword keeps its name, written in backticks, as in `` func `import`(context: CallContext, args: LocalMeter_ImportArgs) async throws -> String ``. The generator also puts backticks around Swift keywords used to name arguments, record types and fields, view properties or view commands, as in `` public let `default`: String ``. Wire keys and argument validation errors use the declared names without backticks. | Put a Swift package under `SDK/<Product>/Package.swift` in the platform directory. Use the product name for its directory. [Pin Swift dependencies](#pin-swift-dependencies) in `modules/Package.resolved`. Use `Resources/*.bundle` and `Frameworks/<sdk>/*.framework` for native inputs. |
| Android | Put Kotlin sources under `android/` in the generated package. Implement a suspending function with `ExactModuleContext` first, followed by the declared arguments in order. | Place JARs and AARs alongside the Kotlin provider. Give resource libraries distinct namespaces. A byte-identical shared archive is packaged once. |
| Linux | Put the provider in one `linux/lib.rs`. Any other file or directory in `linux/` is refused. Import the generated `super::api` module. For `async` operations, implement `Operations` on a `pub struct Provider` that implements `Default`. For `present` operations, implement `Presentations` on a `pub struct Presenter`. For a view, implement the view's `Implementation` on a `pub struct` named after the view in PascalCase, such as `ItemEntry`. Its `widget` method returns a `gtk::Widget`. | The provider builds against the `exact-linux` crate alone, and any other compiler input is refused. Keep it self-contained in `lib.rs`. Use GTK from `exact_linux::desktop::views::gtk`. Operation arguments and view props must be required `bool`, `number`, `string` or `Id<T>` values, and view events take no payload or one of those types. A result can also be `unit` or a record of such fields. A Linux module can require at most one capability: `clipboard.write` or `media.camera`. With a capability, it needs at least one operation, and every operation must be `present` and return `bool` (`media.camera` also allows `string` or `Id<T>` and needs a view). A view command must use `once` and take only required `bool`, `number`, `string` or `Id<T>` arguments, none named `target`. Streams and published values are refused. An app that uses Linux modules cannot also use an `app.ts` worker, a Rust query worker or custom protocol handlers. |

For a Swift package that returns records, see [Reuse a Swift package
result](#reuse-a-swift-package-result).

For a dynamic Apple framework, select the platform directory
`iphoneos`, `iphonesimulator` or `macosx` inside `Frameworks/`. Supply the
matching architecture, deployment target, bundle identifier, executable
and `FMWK` package type. Give the binary an install name such as
`@rpath/Reader.framework/Reader`. A versioned macOS framework can use
`@rpath/Reader.framework/Versions/A/Reader` with the normal relative
aliases. Include each non-system framework dependency separately on
the same platform. Keep nested executable code out of the bundle.
The simulator and macOS builders sign the embedded code before the app.
A device build needs a provisioning profile and a signature before installation.

An Android AAR can supply compiled classes, resources and permissions
you approve in `app.json` under `android.permissions`. The builder compiles
resources with `aapt2`. Check resource names for conflicts across packages.
Files in `res/raw` can also have no extension or end in `.binarypb`.

The builder collects nonempty `third_party_licenses.txt` files from AARs
in the app’s `ExactNotices.txt` asset. Each distinct text appears once,
under the name of the first archive that supplies it. To display the
licenses, read the asset with Android’s `AssetManager.open` method.
The builder omits the asset when no library supplies license text.

An AAR cannot raise the app's minimum Android API. The default is 29.
If your library needs Android 11 and you can drop support for Android 10,
set `host.android.minSdkVersion` to the integer `30` in `app.json`.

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
world require exactly 33. The app targets API 36 even if an AAR names a
different target. Omit `android:targetSdkVersion` from your module’s own
manifest fragment. Without NDK metadata, `exact check` checks the declared
minimum against the API bounds alone.
On Windows, restage the host pack after changing the minimum.
If a library needs a higher API than the app supports, select a compatible
version of the library or raise the app minimum and rebuild.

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

A library query can name a package or an intent with one literal action.
Inside `<application>`, copy a literal `<meta-data>` name and value or a
private `<activity>` with a fully qualified class name, explicit
`android:exported="false"` and no children. An activity can also specify
`android:configChanges`, `android:launchMode` and `android:theme`.
Only requested declarations enter the app. A module’s own manifest
cannot approve a library or add components. Its only allowed query is
the `android.intent.action.TTS_SERVICE` intent.

A removal must match one declaration. Copies of the same AAR count once.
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
module manifests and adjacent AARs. Neither runs Gradle. A full build also
checks the libraries Gradle produces and resolves any remaining removals.
Choose libraries without exported components, providers, native shared
objects, embedded assets, consumer shrinker rules or Prefab files.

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
in the SDK. Use the host Kotlin standard library. All build profiles use
the same locked release selections. Align the versions and checksums
of shared libraries. If two JARs define a class, keep one copy or share
the same JAR byte for byte, as the Stocktake camera and labels providers do.

## Pin Swift dependencies

If two modules depend on remote Swift packages, resolve them together.
Running `swift package resolve` inside one SDK sees only its dependencies.
SwiftPM ignores that SDK's lock when building the app. Exact builds the
selected products together for each target. Both iOS and macOS read
`modules/Package.resolved` with automatic resolution disabled.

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

Put the `Lexicon` package in `modules/words/ios/SDK/Lexicon/` for iOS
and `modules/words/macos/SDK/Lexicon/` for macOS. [Pin its dependencies](#pin-swift-dependencies)
in `modules/Package.resolved`. For C imports such as `GRDBSQLite`, select
an Xcode whose `xcrun swift build --help` lists `swiftbuild` under
`--build-system`. Exact reads the module maps and header paths from
Swift Build’s `manifest.pif` and passes them to Swift.
Use the same provider in `modules/words/apple/Words.swift` on both hosts.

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
Set each target's `minimumOS` to `"26.0"`. Build the example's `WordKit`
for each target, add `"local/words"` to `packages` and start the account
before creating the providers. Keep the dependencies' own deployment
targets. For example, building `PerceptionCore` 2.0.12 at iOS 26 can
fail on its obsolete `Bindable` declaration. Build the SQLiteData
dependencies for iOS 16 and link them into `WordKit` at iOS 26.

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

Put the initializer alongside the provider. Swift checks each property
access, so renaming `spelling` in the library breaks the build here.

```swift
extension WordReply {
  init(_ row: Lexicon.WordSummary) {
    self.init(id: row.id, spelling: row.spelling, reading: row.reading)
  }
}

func page(_ rows: [Lexicon.WordSummary]) -> LeftResult {
  let items = rows.map(WordReply.init)
  return LeftResult(items: items)
}
```

This skips the intermediate JSON conversion. The generated encoder sends
`null` for an absent reading and leaves private columns in the library.
For an `Int64` ID declared as `id: int`, it rejects values outside
±9,007,199,254,740,991.

If a package schema adds an **omittable** `tag`, the same call to
`LeftResult(items: items)` rebuilds with `tag` set to `nil`. The initializer
symbol changes to `init(items:tag:)`. A precompiled caller still needs the
old symbol. In a local `module.contract`, `tag: string?` is a required field
with a nullable value. Pass `tag: nil` explicitly there.

### Keep SQLiteData dependencies inside a static framework

If a dependency needs an earlier deployment target than the app,
build the query and conversion together in a static framework. For
example, with SQLiteData 1.13.0 and Swift 6.4, building for macOS 13
avoids an availability error in `PerceptionCore` while the app targets
macOS 14.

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

## Build for a phone

Start with the toolchain pinned by the app. Use Xcode on a Mac for iOS
modules or the Android SDK, NDK, Kotlin and JDK 17 for Android. The first
build fetches the matching platform part. Later builds reuse verified files.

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

For iOS development builds, `exact build ios` cannot link a local module
if the app also uses gestures, layout pans, `image` elements or custom
fonts. This includes `.ttf` and `.otf` files under `assets/fonts`. Listing
a module in `packages` alone does not link it.

Run `exact build ios --plan --json` for a device or add `--sdk simulator`
for the Simulator. If both `stampable` and `module_link` are false, check
`native_reasons` for blockers. To use these features together,
[build a standalone Simulator app from a clone of Exact](https://exact.expo.dev/docs/platforms/ios#run-the-app-in-the-simulator)
with `exact-apple-tool`.

With a source toolchain, set `ANDROID_HOME` to the installed Android SDK
and select JDK 17. Run `exact build android --release --out dist`.
The builder compiles the native host and verifies `dist/app.apk`.
This APK uses a local test key. Use it on test devices. The Play profile
and unsigned output are unavailable through this command. Use `--plan`
to inspect the host selection without producing an APK.

For streams, return an async iterator on web or an `AsyncStream` on Apple.
The Kotlin function takes a final suspending `emit` callback and returns
its terminal value. Keep work scoped to the supplied context. Never route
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

Use the original profile file, up to 2 MiB. Exact accepts the standard
Apple XML plist declaration and binary plists. It refuses symbolic links,
internal DTD subsets and entity declarations. These checks catch mismatches
early. Exact decodes the profile without verifying its CMS signature.
The iPhone verifies the profile at installation and can reject a build
that passed the local checks.

Exact signs the frameworks first and the app last. It verifies the code
signatures and reads back the signing certificate, entitlements and
embedded profile before publishing the app in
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
Sign the listed frameworks in order, each without a profile or entitlements.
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

For a command, implement `command(name, args)` on web,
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

`exact check` checks the declaration and its callers. Build each target to
compile its provider. Exercise the widget in the built app to check mounting,
event payloads, commands and cleanup. If a hostless walk reaches a call it cannot
answer, `exact verify` reports `verify.incomplete`. Test that call on its target.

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
Explicit width and height work across hosts. On Android, a widget can
call `events.intrinsicSize(width, height)` with positive dimensions in dp
when its preferred size changes. The host ignores stale mount updates.
Test navigation away and back, two widgets
at once, focus, button overlays and denied permission on every target.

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

  override func destroy() {
    page.events = nil
    page.navigationDelegate = nil
    page.stopLoading()
  }
}

private final class NotePage: WKWebView, WKNavigationDelegate {
  weak var events: ExactNativeEvents?
  private var navigation: WKNavigation?
  private var ready = false
  private var lastWidth: CGFloat = 0
  private var request = 0

  func show(_ html: String, events: ExactNativeEvents) {
    self.events = events
    request += 1
    ready = false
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

## Ask for access

Add a line such as `requires media.camera` inside the module section.
Authorize the same capability in the app's `grants`. A declaration and a
platform prompt serve different purposes. The person using the device
can still deny access.

On iOS, macOS and Android, check, module inspection and build preflight
refuse `requires notifications.push` in a selected app-owned module.
Registration events for these modules are deferred to 1.0. For one iOS
registration result, remove the requirement, keep the app grant and call
`subscribePush()` from [`@exact/notifications`](PACKAGES.md#exactnotifications).

Local reminders need no push grant. On iOS and macOS, use `scheduleLocal`
with `notifications.deliver` or request authorization directly from
`UNUserNotificationCenter` in your provider. On Android, declare
`android.permission.POST_NOTIFICATIONS` in the module's
`android/AndroidManifest.xml`, approve it in the app's `android.permissions`
and request it from a foreground `present` operation.

For camera capture, supply a localized, nonblank purpose in
`apple.permissions.NSCameraUsageDescription`. On Android, declare
`android.permission.CAMERA` as a literal `uses-permission` in the package's
`android/AndroidManifest.xml` and approve it in `android.permissions`.
Ask for access from the foreground request. For example, call
`try await self.context.request(.camera, for: call)` in Swift or
`context.requestPermission("android.permission.CAMERA")` in Kotlin.

On Apple, `media.microphone` needs a nonblank purpose in
`apple.permissions.NSMicrophoneUsageDescription`, and `photos.library`
needs one in `apple.permissions.NSPhotoLibraryUsageDescription`.

For Sign in with Apple on iOS and macOS, declare `requires signin.apple`
in the provider's `module.contract` and add `"signin.apple"` to `grants`
in `app.json`. When the app links that provider, Exact requests the
[Sign in with Apple entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.applesignin)
with the value `["Default"]`. Enable the capability for the app ID. When
signing for an iOS device, use a provisioning profile that includes it.

On macOS, Exact cannot embed the provisioning profile this provider
needs. It refuses ad hoc signing, any `--sign-identity` and `exact dev macos`.
Run `exact build macos --unsigned`, adding `--release` for a release.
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

For these local iOS providers, use the bare grant in both `module.contract`
and `app.json`. Put the purpose text in `apple.permissions`.

| Grant | Purpose key |
|---|---|
| `device.photos-add` | `NSPhotoLibraryAddUsageDescription` |
| `device.health-read` | `NSHealthShareUsageDescription` |
| `device.health-write` | `NSHealthUpdateUsageDescription` |

Use `device.photos-add` alone to save photos without requesting library
read access. For HealthKit, the builder writes the selected descriptions
to `Info.plist`. The app also needs the
[HealthKit entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.healthkit),
which the builder does not generate.

Changing a selected purpose requires a new native release.

Run `exact check ios` to see which keys in `apple.permissions` the selected
providers leave out of `Info.plist`. Use `--strict` to fail the check on a
warning.

On Apple, use `self.context.present(call)` to receive the presenter and
a single-use reply. Use `withSDKResult` for a dedicated callback channel.
Return cleanup code that unregisters the callback or dismisses the view.

On iOS, an Attach button inside a Contract sheet can use the same
`try await self.context.present(context) { presenter, reply in … }` as a
button on the main page. Present the picker from `presenter` and dismiss
only the picker before sending the reply. The pending state can disable
the button or replace its row with a progress indicator. The picker
stays with the nearest container from the press that is still mounted.
Give each draft its own mounted container so replacing the draft
dismisses the picker and discards its reply.

If the sheet closes before presentation, the page is covered or the
sheet is in transition, `failure(result)` reports the code `busy` for
a send named `result`. Start the call from a regular button. Native
alert actions do not grant user activation.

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
with a result code and optional data. Use `context.onStop` to release
observers. For a widget with a separate drawing surface, declare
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
need an [`audio_session`](BUILTINS.md#keep-listening-in-the-background-on-ios).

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

**Recording while locked is unverified on a physical iPhone.** To test a
recording that the user starts in the foreground, follow the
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
updates. Never start on a scheduled wake or resume after termination.
Always authorization is refused. Stop updates on Stop, permission
revocation and `destroy()`.

The mode applies to the whole app. Only the approved recorder should
enable it. Guard the assignment even when reusing the same Swift source
in a foreground build. [Core Location terminates the app](https://developer.apple.com/documentation/corelocation/cllocationmanager/allowsbackgroundlocationupdates)
if the flag is true without the mode. `exact check ios` checks declarations
and cannot detect every Swift assignment.

```swift
let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String]
manager.allowsBackgroundLocationUpdates = modes?.contains("location") == true
```

Use a bounded `lossless(n)` stream or buffer in the provider when every
sample matters. Use `loss-tolerant(n)` if dropping samples is acceptable.
A `latest-value` stream flushes on `CADisplayLink`, which pauses while the
screen is locked.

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
`searchParam(top(nav), "source")` when that route is active. A query
parameter preserves slashes, the inner query and the fragment. A path
parameter refuses decoded slashes. Treat the link as external input.
Validate its contents before starting a new operation.

Keep authentication callbacks on distinct schemes. A link cannot resume
an operation from a previous process. The receiving activity, scene or
window owns the navigation.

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
or changing its destination. An update can drop a package or
start using a public sibling that was already linked.

For web, publish the complete site together and keep earlier hashed assets
available to open pages. Roll back the whole publication together.
