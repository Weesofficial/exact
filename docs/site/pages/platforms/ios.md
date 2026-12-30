# Develop and build for iOS

Exact builds a native UIKit app for iPhone and iPad. `exact dev ios` runs it in the iOS Simulator while you edit, and `exact build ios` writes an app bundle.

A slider can set [a run-time dial](../forma.md#let-a-person-change-a-dial) with `setDial("hue", value)`. Add `persist` to the dial in `app.forma` to open in the saved colours. If the design's `AccentColor` follows the dial, the controls open in the saved colour too, while the app icon, widgets, Live Activities and notifications have the accent at the dial's default. Use fixed colours for the other tokens of a widget or a Live Activity.

## Install the tools

On a Mac with Apple silicon, follow [Install Exact](../start.md#install-exact), then install Xcode with an iOS Simulator runtime. Add the Rust target for the Simulator from the clone so it matches the pinned Rust version.

```sh
rustup target add aarch64-apple-ios-sim
```

`exact setup` reports `ios ready` when it finds the iOS SDK in the selected developer directory. If it reports `ios unavailable` and Xcode is installed, [select Xcode](macos.md#install-the-tools). `exact dev ios` needs the same selection.

`exact setup` does not check the Simulator runtime. Run `xcrun simctl list devices available` to see which simulators you can use.

## Run the app in the Simulator

```sh
exact dev ios
```

The first run can take several minutes to prepare the Simulator host. The terminal names each step that takes more than a few seconds, and then says how long it took. `exact dev ios` then boots a Simulator, installs the app and opens it. Saving a file that the iOS app does not use, such as a script or a file in a module's `macos/` folder, leaves the app running. A change in a module's shared `apple/` folder opens it again, even inside `#if os(macOS)`.

To open one named example on the prebuilt Simulator host, run `exact dev ios --preview "Long title"`. Use the exact name of a `preview` in `app.contract` or one of its imports. Omitted callbacks do nothing. A save that needs a new view tree reopens the selected preview automatically. If an edit breaks the sample or renames it, the last working sample stays open until the selected name builds again.

For example, this app has a row and a preview of it with a longer title.

```contract
component App:
  view:
    Row(title="Lunch")

component Row(title: string):
  view:
    column padding=16:
      text title

preview "Long title"(width=320, height=400, scheme="dark", text-scale=1.5):
  Row(title="Long title")
```

The outline marks a 320 × 400 point viewport. Change `width` to `600` and save. If the example is wider than the screen, Exact lays it out at 600 points and scales it down to fit. Edit `scheme` or `text-scale` to see the same row change in place. A scale of 1.5 sets the root font to 24 points. Omit an option to follow the Simulator. The settings apply only to the preview window.

Use `reduced-motion=true` to test a reduced motion media query. To check a countdown with a fixed `now`, run `contract previews app.contract --verify --json`. The Simulator uses its live clock.

The preview leaves out the app root’s background tasks. A sample that makes no app calls can open even if `app.ts` imports `exact:secrets`.

To call a Swift provider, [seed a Swift preview](#seed-a-swift-preview). A preview that needs a standalone build, such as one with `text-wrap="balance"`, cannot run here. For example, in `apps/shop`, try `exact dev ios --preview "Skeleton · Reduced Motion"`. Both `ProductCard` examples use balanced text. A split view needs a CLI built from an Exact checkout.

In a single-window Contract app on the prebuilt Simulator host without a canvas or `app.ts`, save a change to `text "Hello world"` or to the words a condition displays. In this example, change `review` to `rating` in both branches, save, then tap One.

```contract
component Reviews:
  state count = 2
  action one:
    count = 1
  view:
    column:
      text (count == 1 ? "1 review" : `${count} reviews`)
      button "One" press=one
```

The label changes from “2 reviews” to “2 ratings” when you save. Tapping One shows “1 rating.” Your selected tab, scroll position and field contents stay in the running session.

Changing the condition, an action or the view tree needs a rebuild. You may also need to rebuild if the text doubles as a state value or if the edit moves code the session still uses. The terminal tells you why and the current screen stays open. Press `r` to relaunch or run `exact dev ios` again. Without a terminal, as in a script or an agent’s background job, `exact dev ios` opens the app again by itself, on the page that was open. Apps with multiple windows, `app.ts`, a canvas or a separate native link still relaunch on changes. For saves on a development iPhone, use [the device build](#build-the-app). `--lan` shares the web preview.

The app it installs has its own bundle ID, `org.exact.skeleton.<app.id>.development.dev-interactive`. The line that starts with `exact dev (iOS): running` shows it. Use that ID, not the one in `app.json`, for commands such as `xcrun simctl terminate` and for tools that drive the Simulator. An app that Exact [links whole](#link-the-whole-app-from-a-checkout) keeps the ID in `app.json`, and replaces an app that `exact build ios` installed with it.

For a plain Swift provider in an [app-owned module](../../../@main/modules/AUTHORING.md) or a [standard package](../../../@main/modules/PACKAGES.md), keep `exact dev ios` running. Changing a Contract label, an event handler or `app.ts` reuses the linked executable. Changing the Swift source links a new one.

If you built the CLI from an Exact checkout, the first run also builds the module SDK from that checkout, which takes several minutes and needs Git. It compiles the app’s own Swift and `app.ts` first, so a mistake there ends the run before that work. Later runs reuse the module SDK until Exact’s source files, its revision, Xcode, Rust, the CLI or a build environment variable changes. Your app’s files and uncommitted changes in `docs` or `llp` leave it as it is. Exact keeps one module SDK per checkout, in the folder `.cache/exact3/ios-development/modules` of your home folder, until the checkout is gone. All checkouts share the development hosts in `.cache/exact3/ios-development`. When Exact builds a new one, it removes those that no run has used for 14 days.

While it runs, press `I` to pick another Simulator, `l` to show the app's logs, `w` to build and open the web app and `q` to quit. The Simulator you pick is saved in `.exact/simulator` in the app's directory.

`exact dev ios` uses the iPhone Simulator that is booted, or starts one if none is. If several are booted, it uses the only one that has the app, or else the saved one. If neither decides, it shows a list to pick from in a terminal; elsewhere it stops before it builds anything and lists the Simulators. Name one with `--sim <udid|name>`, which is also saved.

Use `exact dev ios --once` to check that the app builds for the development host. It selects a Simulator and builds a temporary iOS app without booting the Simulator, installing the app or building the web preview. It keeps no app, so one under `.exact/dev-ios` is from an earlier run, unless Exact [linked the whole app](#link-the-whole-app-from-a-checkout) and names its path. To install the new one, leave out `--once`. With `--sim <udid>`, Exact saves the selection only if the build succeeds.

The app sends its own requests, so its HTTP data sources and `app.ts` work as they do in a built app. To use a server on your Mac, give its loopback address, such as `http://127.0.0.1:3000`. iOS blocks plain HTTP to other computers by default, so use HTTPS for those, or [ask them from `app.ts`](../typescript.md#talk-to-a-device-on-the-local-network). An app with an `app.ts` needs the [TypeScript tools](../start.md#typescript-tools).

The prebuilt development host cannot do everything a built app can. For most of the features below, `exact dev ios` with a CLI built from an Exact checkout [links the whole app](#link-the-whole-app-from-a-checkout). With an installed toolchain it stops with `dev.refused`.

- An HTTP data source or `app.ts` in an app that draws a canvas. An app linked whole runs the `app.ts`, but no iOS build sends requests from such an app yet.
- Swift files outside a declared module.
- A module of the app that requires `fs.read` or `fs.write`.
- A [`gesture`](../motion.md#gestures), a drag handle or a reorder list in an app that uses no Swift or Rust provider.
- [Declared sounds](../contract-grammar.md#theme-font-sound-and-other-resources) in an app that uses a Swift or Rust provider, including one from a standard package.
- `scheduleLocal` with [`tapUrl`](../../../@main/modules/PACKAGES.md#exactnotifications), which opens a page of the app from a reminder.
- [`notificationclick`](../../../@main/modules/PACKAGES.md#hear-a-reminder-tap), which runs an action when a person taps a reminder that has no `tapUrl`.
- `keychainGroups`, `appGroups`, `mailClient` or `associatedDomains` under `host.ios` in an app that uses no Swift or Rust provider. The error names the build to run instead.
- An `app.ts` that imports [`exact:secrets`](../typescript.md#keep-a-secret).
- `wakelock`, `scroll-start="end"` or [`keep-mounted`](../interactions.md#long-and-grouped-lists) on a virtualized list, collections, declared game worlds or `surfaces`.
- An [`iframe`](../contract-grammar.md#open-a-document-where-the-person-left-it) with a document of the app. `exact check ios` refuses it in an app that uses a collection, draws a canvas or declares a game world.
- The [`resize`, `intersect` and `truncationchange` events](../contract-grammar.md#scrolling-and-layout) of an element. For the size of the window alone, read `exactViewport()`. To load more rows, use `reachend` on a virtualized list. `exact check ios` also refuses these events in an app that uses a collection, draws a canvas or declares a game world.
- Text styles that need the standalone text renderer, such as `text-wrap="balance"` and `shape-outside`. `exact check ios` warns about each one and gives its line, and `--strict` leaves the warnings out because a standalone app draws them. `overflow-wrap="anywhere"` works on a `text` that is not inside another `text`.

### Seed a Swift preview

For a preview that calls a Swift provider, give it a setup function. Each launcher installs a separate copy on the Simulator. Before the provider starts, Exact runs the function in a separate Simulator process with a new folder.

For example, add `"packages": ["local/words"]` to `app.json`. Use the same provider to read and archive words in both previews.

```contract modules/words/module.contract
module:
  read read() -> string
  async archive() -> bool
```

```contract app.contract
use { read, archive } from "local/words"

component App:
  view:
    Words()

component Words:
  resource value = read() as shape string
  mutation saved as shape bool then reload
  action archiveFirst:
    send saved = archive()
  action reload:
    refresh value
  view:
    column padding=24 gap=12:
      text value
      button "Archive first word" press=archiveFirst

preview "Three words"(setup="words/threeWords"):
  Words()

preview "Empty"(setup="words/empty"):
  Words()
```

Put each function in the module's `previews/` folder. These functions also work [on macOS](macos.md#run-the-app).

A preview with `setup` opens at the Simulator's own size, appearance and text size, whatever its options say. On macOS it follows them.

```swift modules/words/previews/threeWords.swift
import Foundation

func threeWords(_ folder: URL) throws {
  try "one,two,three".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
```

```swift modules/words/previews/empty.swift
import Foundation

func empty(_ folder: URL) throws {
  try "".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
```

In the provider, choose the folder before opening the file. Only providers that use this URL switch stores. For SQLite, create the database in the folder and open the same file in the provider. The two processes cannot share an in-memory database.

```swift modules/words/ios/Words.swift
import ExactAppModules
import struct ExactModules.CallContext
import Foundation

final class WordsModule: ExactModule {
  private var file: URL {
    let folder = context.developmentDataDirectory ?? URL.documentsDirectory
    return folder.appendingPathComponent("words")
  }

  private func words() throws -> [Substring] {
    guard FileManager.default.fileExists(atPath: file.path) else { return [] }
    return try String(contentsOf: file, encoding: .utf8).split(separator: ",")
  }

  func read(context: CallContext, args: LocalWords_ReadArgs) async throws -> String {
    let list = try words()
    return "\(list.count) words  \(list.joined(separator: ", "))"
  }

  func archive(context: CallContext, args: LocalWords_ArchiveArgs) async throws -> Bool {
    let list = try words()
    guard !list.isEmpty else { return false }
    try list.dropFirst().joined(separator: ",").write(to: file, atomically: true, encoding: .utf8)
    return true
  }
}
```

Run `exact dev ios --preview "Three words"` and `exact dev ios --preview "Empty"` in separate terminals on the same Simulator. Archive a word in the first preview and save a layout edit. The first preview keeps two words. Press `r` in its terminal to run setup again and bring back all three. The other preview stays empty. If setup throws, the terminal names the setup and its Contract line, and the previous preview keeps its files. Quit with `q` to discard that preview and its folder. App builds omit the setup files.

### Link the whole app from a checkout

Install the CLI from an Exact checkout, and `exact dev ios` runs an app that needs a feature above without another command. It says why the prebuilt host cannot run the app. The first build compiles Exact for your app into `.exact/dev-ios/standalone` in the app folder and can take several minutes. Later builds keep the linked executable when you change only `.contract` or `.ts` files, so a new label or a changed function in `app.ts` shows after a few seconds. Exact links the app again, and names the reason in the terminal, after you:

- use a feature in the Contract file that the executable does not hold yet, such as the first image
- change a Swift file, `app.json` or an asset
- change the Exact checkout, Xcode, Rust or the CLI

For a GPU canvas declared in `surfaces`, iOS shows the view behind transparent pixels, as on macOS. Pass `[0.0; 4]` as the clear color to `gpu.pass` to show the page wherever you leave the canvas empty. Use premultiplied colors for translucent pixels. A clear color with alpha `1.0` covers the page.

For an app with a Swift provider and `surfaces` or `worlds`, Exact checks the Rust drawing on each save. A change to the compiled drawing triggers a new link. The Simulator runs only development builds, so measure drawing speed on a device with `exact build ios --sdk device --release`.

Exact links at every build for other apps with a canvas and for apps with a control, a share target, a watch app, `delivery.json`, a Swift package, a Rust module, a Metal shader or Swift files outside a declared module. An app with a collection, or one that draws a canvas and sends requests, still stops with `dev.refused`.

### Build a standalone Simulator app

Use this build for Swift files in `modules/apple/` and the other features above when you want the app itself, without `exact dev ios`. Install the [TypeScript tools](../start.md#typescript-tools) first if the app uses `app.ts`.

If your [Rust data crate](../rust-data.md) draws a 2D canvas, register its name and argument count in `canvas_surfaces` and implement `draw_2d`. From the app directory, run `exact build ios --sdk simulator --plan` to check that Exact can link the app locally. Run it again without `--plan` to check the registrations and build the app. Omit `--host-pack` because a prebuilt host has no copy of your drawer.

From the root of a fresh clone, prebuild the Simulator catalogue of Rust libraries. The first run can take several minutes. Cargo can download missing packages when it resolves the catalogue’s locked dependencies. For offline work, run `cargo fetch --locked` from the clone while online.

```sh
cargo run --locked -p exact-apple-tool -- prebuild simulator
```

Then build your app from the same directory. You can reuse the catalogue across apps and edits as long as the Exact libraries and your build environment stay the same.

```sh
cargo run --locked -p exact-apple-tool -- build simulator --app ../my-app/app.contract development
```

If `apple.environment` reports a missing catalogue or a stale stamp, rerun the prebuild before building again. If the prebuild itself reports the same error, move `target/skelios/published/simulator/<hash>` aside and retry both commands. Use the hash after `inputs` in the message.

## App settings

`app.json` sets the app's identity and its iOS settings.

| Key | Sets | Default |
| --- | --- | --- |
| `app.id` | The identity in the compiled plan | Required |
| `host.ios.bundleId` | The bundle identifier for builds and signing | `app.id` |
| `short_name`, then `name` | The name under the icon | The app's name |
| `icons` | The app's icon | A blank icon |
| `app.version` | The version | `1.0.0` |
| `host.ios.buildNumber`, then `app.buildNumber` | The build number | `1` |
| `host.ios.minimumOS` | The oldest iOS version the app supports | The minimum of the build. Set `"17.0"` or later: only an app that is linked whole from a checkout [can go down to `"16.0"`](../../../@main/contract/reference/APP-JSON.md#identity-and-install) |
| `host.ios.deviceFamily` | Array of `iphone`, `ipad` or both (for example `["iphone"]`) | `["iphone", "ipad"]` |

For the icon, put an opaque PNG of 1024 × 1024 pixels in the app and list it with that size. Without `sizes`, an app that Exact links whole keeps the blank icon.

```json
{ "icons": [{ "src": "assets/icon.png", "sizes": "1024x1024" }] }
```

[macOS](macos.md#build-the-app) and [Android](android.md) take their icon from the same list. The prebuilt host of `exact dev ios` shows a blank icon, so look at yours in an app from `exact build ios`. For the App Store, see [`icons`](../../../@main/contract/reference/APP-JSON.md#identity-and-install).

The build writes `Info.plist` and the entitlements from these settings and from the [packages](../../../@main/modules/AUTHORING.md#ask-for-access) the app uses. It refuses a raw `host.ios.entitlements` dictionary with `build.stamp-refused`, although `exact check ios` accepts it. A provider that needs iCloud asks for it with a [grant](../../../@main/modules/AUTHORING.md#ask-for-access), `device.cloudkit` or `device.icloud-documents`. To see what the build will write, run `exact build ios --plan --json` and read `privacy_manifest`, `entitlements` and `info_plist` (the keys you set yourself) in the `result`.

To play your own haptic patterns, bind cues to AHAP files under `apple.haptics`, as in [Core Haptics patterns on iOS](../ios-haptics.md). The [host settings](../../../@main/contract/reference/APP-JSON.md#hosts-and-release) reference lists the keys that `host` takes for each platform.

### Set a key that an SDK asks for

Put an `Info.plist` key that Exact has no setting for in `host.ios.infoPlist`. This one lets StoreKit return finished consumable purchases:

```json
{
  "host": {
    "ios": {
      "infoPlist": { "SKIncludeConsumableInAppPurchaseHistory": true }
    }
  }
}
```

A value can be a string, boolean, number, array or object. The build refuses a key that a setting or a [grant](../../../@main/modules/AUTHORING.md#ask-for-access) of Exact decides, and names it. For example, `NSAppTransportSecurity` belongs in `host.ios.appTransportSecurity`, and a camera text needs `device.camera`. A permission text that no grant covers goes here, such as `NSAppleMusicUsageDescription` for the music library.

The keys are part of the app, so a changed key needs a new build. An update can't bring it to an installed app. On macOS, use `host.macos.infoPlist`.

## Menu of the app's icon

A long press on the app's icon opens a menu. Write `-exact-menu="icon"` on a button or a link to list it there:

```contract
routes nav:
  home "/"
  review "/review"

component App:
  state decks = 0
  derive due = 12 - decks
  action follow(url: string):
    nav = go(nav, url)
  action addDeck:
    decks = decks + 1
  view:
    main navigationKey=`${top(nav).id}` navigate=follow padding=16:
      if top(nav).name == "home":
        link href="/review" -exact-menu="icon":
          image "symbol:sf/clock"
          text "Review"
          text `${due} due`
        button -exact-menu="icon" press=addDeck:
          text "New Deck"
        text `Decks: ${decks}`
      else:
        text "Reviewing"
```

- The first text is the title of the row, or the `aria-label` when there is one. The second text is its subtitle, and the SF Symbol its icon.
- iOS shows four rows, in the order of the page. They change with the page and stay when the app ends.
- A link opens its address. A button runs its action. If the button's page is covered, or the app has to start, the app opens that page first.
- After a new start, the title finds the button again. Put a count that changes in the second text.
- A `disabled` button is not listed.
- A collection can supply rows. When you choose one after a restart, its button waits for the saved page to load.

On macOS the rows are in the menu of the Dock, where a `disabled` button stays listed but cannot be chosen.

For rows that appear before first launch, list destinations in `app.json`. Each opens its `url` through the root’s `navigate=` handler. If you open a shortcut while signed out of an account collection, signing in opens the start page. Choose the shortcut again to reach its destination.

```json
{
  "shortcuts": [{ "name": "Review", "url": "/review", "apple": { "symbol": "clock" } }]
}
```

Explicit `UIApplicationShortcutItems` in `host.ios.infoPlist` come first. If an item already carries the same `url` in `UIApplicationShortcutItemUserInfo`, it keeps its title and icon and appears once.

## Privacy manifest and permission text

The privacy manifest, `PrivacyInfo.xcprivacy`, lists the data an app collects and why it calls certain system APIs. The build determines where the file comes from.

| Build | Privacy manifest |
| --- | --- |
| `exact build ios` with a prebuilt host or the module SDK | Written for you. It declares no tracking and no collected data. It includes the host’s required reasons even when the app has no grants. |
| A whole app linked from source by `exact build ios` or `exact-apple-tool` | None |
| [An App Store package](../../../@main/toolchain/guides/store.md#prepare-on-a-mac) | With `mobile_worker.py ios`, supply the file with `--privacy`. With `ios-archive`, include it in the signed archive. |

The build ignores a `PrivacyInfo.xcprivacy` beside `app.json`, and `app.json` has no key for it. For the App Store, list what your app and its Swift packages collect. The build does not read their manifests.

When you supply the file, add a dictionary to `NSPrivacyAccessedAPITypes` for each category your build uses. Set `NSPrivacyAccessedAPIType` to the category and include the matching code in the `NSPrivacyAccessedAPITypeReasons` array.

| Runtime use | Category | Reason |
| --- | --- | --- |
| The image loader reads `systemUptime` to time decodes and retries. | `NSPrivacyAccessedAPICategorySystemBootTime` | `35F9.1` |
| The disk image cache reads modification dates in the app container. The build also includes this reason for `persist` state or `setLocale`. | `NSPrivacyAccessedAPICategoryFileTimestamp` | `C617.1` |
| The watch link stores app-private settings in `UserDefaults.standard`. | `NSPrivacyAccessedAPICategoryUserDefaults` | `CA92.1` |

Check [Apple’s approved reasons](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitypereasons) for any other uses by your app or its packages.

The sentence iOS shows when an app asks for the camera or another protected feature goes in `apple.permissions` in `app.json`. The build adds it only when a package in the app uses that feature, and warns about any other. A `device.*` grant in `app.ts` does not add one on iOS. [Ask for access](../../../@main/modules/AUTHORING.md#ask-for-access) shows a complete example.

## Build the app

Run `exact build ios --sdk simulator --plan --json` to see how Exact can build the app. If `stampable` is true, `exact build ios` can stamp the app onto a prebuilt iOS host. If `module_link` is true, Exact can link it with the module SDK. If both are false, `native_reasons` lists what the host lacks. A plan with `state` set to `"prepared"` calls for a build from source and omits `module_link`.

To stamp an app with Exact from a clone, build the host from the clone and pass it with `--host-pack`. The host matches the clone's commit, so build it again after you update the clone. Run this command in the clone to put the Simulator host beside your app's directory.

```sh
cargo run --locked --release -p exact-apple-tool -- pack-dev-sim ../ios-host-simulator
```

Once the host is ready, switch to the app's directory. Stamp the app onto the host and install it in a running Simulator.

```sh
exact build ios --sdk simulator --host-pack ../ios-host-simulator
xcrun simctl install booted .exact/build/ios/simulator/MyApp.app
xcrun simctl launch booted com.example.myapp
```

Replace `MyApp.app` with the bundle name the build prints and `com.example.myapp` with the bundle identifier (`host.ios.bundleId` or, by default, `app.id`). The prebuilt Simulator host (`dev-sim`) sends requests for HTTP data sources through `URLSession`, as `exact dev ios` does.

For a device preview archive (`.ipa`), pack the device host in the clone on a Mac with Xcode.

```sh
rustup target add aarch64-apple-ios
cargo run --locked --release -p exact-apple-tool -- pack-dev-device ../ios-host-device
```

Then build in the app directory you [created from Hello](../start.md#create-an-app), on the Mac or on x86-64 Linux. For Linux, copy `ios-host-device` there and install Exact from the same commit. One host serves every app that can be stamped, and this step needs no Xcode.

```sh
exact build ios --profile app-drop --unsigned --host-pack ../ios-host-device
```

This writes the stamped device bundle and `<AppName>.ipa` to `.exact/build/ios/device/`. The archive is unsigned: a phone installs it only after a signer, such as AppDrop, signs it with a provisioning profile. No store accepts it, because it is a development build. `--profile app-drop` targets devices (`--sdk device`, the default) and is refused with `--sdk simulator`. Run `exact build ios --profile app-drop --plan --json` to check preview support and inspect blockers without building.

An app that links local Swift or Rust modules or registers a custom URL scheme needs Apple's SDK for each build. Build it on a Mac with Xcode, which can be a hosted one. When the plan reports `module_link` as `true`, Linux refuses the build with `build.host-unavailable`.

To [sign a development build for your iPhone](../../../@main/modules/AUTHORING.md#sign-a-development-build-for-your-iphone), replace `--profile app-drop --unsigned` with `--sign-identity <fingerprint> --provisioning-profile <path>`. The signed copy goes to `.exact/build/ios/device-signed/`. Keep `--unsigned` for an external signer.

To send saves to a development iPhone, pair it with Xcode, enable Developer Mode and put the Mac and the unlocked phone on the same network. From `apps/hello`, set the variables below to your phone's UDID, certificate fingerprint, profile path and the bundle ID covered by that profile. Run this on the Mac.

```sh
exact dev ios --phone --device "$UDID" --sign-identity "$FINGERPRINT" \
  --provisioning-profile "$PROFILE" --bundle-id "$BUNDLE_ID"
```

Allow Local Network access on the phone. When the terminal reports that the app has paired, change `Hello world` in `app.contract` and save. In `apps/product-tabs`, open Reviews and change `210` to `211` in the review label. The phone connects back to the Mac and retries if disconnected. If the Mac has several networks, set `EXACT_IOS_DEV_ADDRESS` to its IPv4 address on the phone's network before starting.

Use a single-window Contract app that runs on the prebuilt device host. The same text edits work as in the Simulator. For a change that needs a rebuild, press `r` to install a fresh build or restart the command. The other keys of `exact dev` do nothing here, except `?` and `q`. Only `--phone` includes the save connection. We have tested it on loopback in the Simulator. Verification on a signed iPhone is pending.

The device and Simulator templates support HTTP data sources, links, menus, dialogs, native tab bars, gestures, layout pans, built-in haptic cues, UIKit glass and blur materials, SVG, images and custom fonts. An app without modules can use `copyText` with the `clipboard.write` grant directly on the template. On a Mac with Xcode, the module SDK can run `app.ts` alone or alongside a module. It also supports a local Swift module’s `launch()` callback, custom URL schemes and Simulator associated domains. Older packs may lack these features.

An app needs no host pack, and a development build refuses one, when its `app.json` has any of these:

- An `auth` block. See [Keep records per account](../sign-in.md#keep-records-per-account).
- [`event_streams`](../../../@main/web/DATA.md#follow-a-declared-stream).
- At least one entry in [`widgets`](../../../@main/contract/reference/APP-JSON.md#iphone-widgets) or [`live_activities`](../../../@main/modules/BUILTINS.md#show-a-live-activity).
- A Swift module or package provider alongside `surfaces` or `worlds`.
- A [`host.ios.widgetBundle`](../../../@main/contract/reference/APP-JSON.md#your-own-widgetkit-extension).
- [`host.ios.extensions`](../../../@main/contract/reference/APP-JSON.md#compiled-ios-extensions), such as a keyboard.
- [`share_target`](../../../@main/contract/reference/APP-JSON.md#receiving-a-share-on-ios), [`watch`](../../../@main/contract/reference/APP-JSON.md#an-apple-watch-app) or [`controls`](../../../@main/contract/reference/APP-JSON.md#recording-control-on-ios).
- [`dataActor`](../typescript.md#share-typescript-state-across-calls) with at least one source.
- [`frame_health`](../../../@main/contract/reference/APP-JSON.md#count-late-ui-updates-on-ios) with `mode` set to `"core"`.
- The [`app.launch`](../../../@main/modules/AUTHORING.md#run-a-module-at-launch-on-ios) grant together with `background_tasks`.
- The [`app.spotlight`](../../../@main/modules/AUTHORING.md#open-a-link-in-the-app) grant.

On a Mac with Xcode and [Exact from a clone](../start.md#install-exact), `exact build ios` links apps with the settings above from source. For these apps the default is `--sdk simulator`. For a device, use `--sdk device --unsigned` for external signing. Unless the app embeds a watch app, you can also [sign the build locally](../../../@main/modules/AUTHORING.md#sign-a-development-build-for-your-iphone). Pass `--provisioning-profile` once for the app and once for each extension. An app whose `app.ts` imports [`exact:secrets`](../typescript.md#keep-a-secret) builds the same way and gets its private Keychain group.

For other apps, the default is a device. If the prebuilt host and the module SDK both lack a feature the app uses, such as `audio` or [declared sounds](../contract-grammar.md#theme-font-sound-and-other-resources), the checkout can still link the app from source. Use `exact build ios --sdk simulator` or either device command above. Leave out `--host-pack` and `--profile app-drop`. The fallback link keeps the device default. Use `exact build ios --unsigned` for external signing or `exact build ios --sign-identity ID --provisioning-profile FILE` to sign locally on macOS.

With a host pack or `--profile app-drop`, `audio`, an `app.ts` without the module SDK, Swift files outside a module, collections, canvas worlds, `surfaces`, `wakelock` or `delivery.json` can still require a native build. `exact check ios` accepts what an app linked whole can do. To learn early what a host pack cannot hold, name the pack: `exact check ios --host-pack ../ios-host-device`. When stamping is refused, `exact build ios` stops with `build.stamp-refused`, names the blockers and gives the command that links the app whole. For the Simulator that is `exact build ios --sdk simulator` without a host pack, with a CLI built from the clone. For a device it is [`mobile_worker.py ios-payload`](../../../@main/toolchain/guides/store.md#prepare-on-a-mac), which writes an unsigned `.ipa` for a signer such as AppDrop. For an app with its own module, `exact check ios` warns when `exact dev ios` cannot run it, names the reasons and gives the command that [links the whole app](#link-the-whole-app-from-a-checkout).

In `exact dev ios` and stamped apps, a [split](../navigation.md#show-a-list-beside-its-detail) shows both panes on a wide iPad. When the window narrows below `minWidth`, the open message stays on screen and `splitCollapsed` becomes true. With an installed toolchain, `exact dev ios` reinstalls and relaunches a split app when a save changes the app. If an older pack lacks the split presenter, run `exact update` in the app directory or rebuild the pack from a checkout with the command above for your target.

On iPad, a stamped app can open a second scene when a button or a link handler calls `openWindow`. On devices that support only one scene, the route opens in the current window. The stamped scene opens the route with its parent pages on the stack. Saving a `persist` value in one scene leaves the other scene’s display unchanged.

To open the route as the only page and share saved values across scenes, build a standalone `core` app from the root of the clone.

```sh
cargo run --locked -p exact-apple-tool -- build simulator --app ../my-app/app.contract core
```

To package the app for phones, the App Store or EAS Submit, follow [Export a mobile package](../../../@main/toolchain/guides/store.md#prepare-on-a-mac).

## Export a prepared file

`exact check ios` and `exact check macos` both refuse `saveFile("export", "app:/data/prepared.zip", "Vocabulary.zip")`, which requests a copy of an existing file, and `showSaveFilePicker`, which asks only for a destination. iOS also refuses the [text form of `saveFile`](macos.md#export-a-text-file) available on macOS and Windows. The iOS [file input](../controls.md#which-control-each-host-draws) imports files.

For **Save As**, let an [app-owned module](../../../@main/modules/AUTHORING.md#choose-the-public-interface) keep the prepared ZIP and present the picker. Run `exact module new deck` in the app directory and replace `modules/deck/module.contract` with this declaration.

```contract modules/deck/module.contract
module:
  present exportDeck(suggestedName: string) -> bool
```

Implement `exportDeck` in `modules/deck/ios/Deck.swift` and [build a standalone app](#build-the-app) to include your Swift code. To suggest `Vocabulary.zip`, prepare the file under that name or stage a copy with that name. Pass its local URL to `UIDocumentPickerViewController(forExporting: [url], asCopy: true)`.

Present the picker with [`self.context.present`](../../../@main/modules/AUTHORING.md#build-a-widget) and return its `Bool` result. Keep the delegate alive until the picker replies.

- When [the delegate receives the exported copy’s URL](https://developer.apple.com/documentation/uikit/uidocumentpickerdelegate/documentpicker%28_%3Adidpickdocumentsat%3A%29), call `reply.send(true)`. Only then can you release the prepared file.
- In `documentPickerWasCancelled`, call `reply.send(false)` and keep the ZIP for another try.
- If the provider catches a write error, throw it or call `reply.fail(error)`. Keep the ZIP. UIKit has no separate delegate callback for write errors it handles in the picker.

Use the same `app.contract` on iOS and [macOS](macos.md#export-a-prepared-file). Before the first press, `copied` is `none`. A reply of `false` means the user cancelled. A thrown error sets `failed(copied)`. Both leave the button available for another try.

```contract app.contract
use exportDeck from "local/deck"

component App:
  mutation copied as shape bool
  action save:
    send copied = exportDeck(suggestedName="Vocabulary.zip")
  view:
    column padding=24 gap=12:
      button "Export" press=save disabled=(pending(copied) || (copied ?? false)) testId="export"
      if pending(copied):
        text "Saving…"
      elif failed(copied):
        text "Export failed. Try again."
      elif copied ?? false:
        text "Saved"
      elif copied != none:
        text "Cancelled. Try again."
```

## Preview a document

Quick Look shows a PDF, a picture, a text or an Office document over the page. For a file under `app:/data/`, `app:/cache/` or `app:/tmp/`, call [`showFile`](../../../@main/modules/BUILTINS.md#show-a-file). Add a read grant for its folder, such as `"fs.read app:/data"`, to the `grants` of `app.json`. The file can be up to 16 MiB:

```contract
component App:
  action open:
    showFile("app:/data/plan.pdf", title="Plan.pdf")
  view:
    button "Open the plan" press=open
```

`exact check ios` refuses `showFile` in an app with a collection, a Canvas drawer, `surfaces` or `worlds`. Offer a web link there.

If Swift keeps the files, or the app has to know when the preview closes, use a module of your app. Take `app.json`, `module.contract`, `app.contract` and `Documents.swift` from [Preview a document on macOS](macos.md#preview-a-document) and add this provider. Tap a row to select it, then press **Preview**. The reply `true` comes when the person closes the preview, and an ID without a file sets `failed(opened)`.

```swift modules/preview/ios/Preview.swift
import ExactAppModules
import ExactModules
import QuickLook

final class PreviewModule: ExactModule {
  func preview(context: CallContext, args: LocalPreview_PreviewArgs) async throws -> Bool {
    let file = try documentFile(args.id)
    return try await self.context.present(context) { presenter, reply in
      let document = PreviewedDocument(file) { reply.send(true) }
      let controller = QLPreviewController()
      controller.dataSource = document
      controller.delegate = document
      presenter.present(controller, animated: true)
      // The controller does not retain its data source. The call keeps this closure until it ends.
      return { document.close(controller) }
    }
  }

  func togglePreview(
    context: CallContext, args: LocalPreview_TogglePreviewArgs
  ) async throws -> Bool { false }

  func followPreview(
    context: CallContext, args: LocalPreview_FollowPreviewArgs
  ) async throws -> Bool { false }
}

private final class PreviewedDocument: NSObject, QLPreviewControllerDataSource,
  @MainActor QLPreviewControllerDelegate
{
  private let file: URL
  private let dismissed: () -> Void

  init(_ file: URL, dismissed: @escaping () -> Void) {
    self.file = file
    self.dismissed = dismissed
  }

  func close(_ controller: QLPreviewController) { controller.dismiss(animated: true) }

  func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }

  func previewController(
    _ controller: QLPreviewController, previewItemAt index: Int
  ) -> QLPreviewItem { file as NSURL }

  func previewControllerDidDismiss(_ controller: QLPreviewController) { dismissed() }
}
```

The last two operations belong to the panel of macOS. A module implements all that it declares, so here they answer `false`.

[Build a standalone app](#build-the-app) to include your Swift code.

## Foldable layouts

For foldable and dual-screen layouts, read `devicePosture`, `horizontalViewportSegments` and `verticalViewportSegments` from `exactViewport()` and size panes with `env(viewport-segment-* x y)` lengths. iOS reports a fold on iOS 27.1 and later, in an app built with Xcode 27.1 or later. UIKit can also [arrange two panes for you](../styles.md#let-ios-arrange-two-panes). The [Duo Lab example](https://github.com/expo/exact/tree/main/apps/duo-lab) exercises side-by-side and stacked pane arrangements on iOS, Android and the web.
