# Develop and build for iOS

Exact builds a native UIKit app for iPhone and iPad. `exact dev ios` runs it in the iOS Simulator while you edit, and `exact build ios` writes an app bundle.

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

The first run can take several minutes to prepare the Simulator host. `exact dev ios` then boots a Simulator, installs the app and opens it, and relaunches it after each saved change. It also serves the web build at a local address, as `exact dev` does.

For a plain Swift provider in an [app-owned module](../../../@main/modules/AUTHORING.md), keep `exact dev ios` running. Changing a Contract label or event handler reuses the linked executable. Changing the Swift source links a new one. If you built the CLI from source, each invocation needs Git and the Exact checkout to prepare the module SDK.

While it runs, press `I` to pick another Simulator, `l` to show the app's logs, `w` to open the web build and `q` to quit. The Simulator you pick is saved in `.exact/simulator` in the app's directory.

Use `exact dev ios --once` to check that the app builds for the development host. It selects a Simulator and builds a temporary iOS app without booting the Simulator, installing the app or building the web preview. With `--sim <udid>`, Exact saves the selection only if the build succeeds.

The app sends its own requests, so its HTTP data sources and `app.ts` work as they do in a built app. To use a server on your Mac, give its loopback address, such as `http://127.0.0.1:3000`. iOS blocks plain HTTP to other computers by default, so use HTTPS for those. An app with an `app.ts` needs the [TypeScript tools](../start.md#typescript-tools).

The development host cannot do everything a built app can. `exact dev ios` stops with `dev.refused` for features the interactive Simulator host does not link, such as:

- An HTTP data source or `app.ts` in an app that draws a canvas. A standalone build runs the `app.ts`, but no iOS build sends requests from such an app yet.
- An HTTP data source or `app.ts` in an app that has its own Swift module. A standalone build runs both.
- Swift files outside a declared module.
- Gestures, `wakelock`, `scroll-start="end"`, collections or declared game worlds.

### Build a standalone Simulator app

Use this build for Swift files in `modules/apple/` and the other features above. Install the [TypeScript tools](../start.md#typescript-tools) first if the app uses `app.ts`.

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
| `app.version` | The version | `1.0.0` |
| `host.ios.buildNumber`, then `app.buildNumber` | The build number | `1` |
| `host.ios.minimumOS` | The oldest iOS version the app supports | `"16.0"` for linked apps, the [host's minimum](../../../@main/contract/reference/APP-JSON.md#identity-and-install) for stamped apps |
| `host.ios.deviceFamily` | Array of `iphone`, `ipad` or both (for example `["iphone"]`) | `["iphone", "ipad"]` |

The build writes `Info.plist` and the entitlements from these settings and from the [packages](../../../@main/modules/AUTHORING.md#ask-for-access) the app uses. It refuses raw `host.ios.infoPlist` and `host.ios.entitlements` dictionaries with `build.stamp-refused`, although `exact check ios` accepts them. To see what it will write, run `exact build ios --plan --json` and read `privacy_manifest` and `entitlements` in the `result`.

To play your own haptic patterns, bind cues to AHAP files under `apple.haptics`, as in [Core Haptics patterns on iOS](../ios-haptics.md). The [host settings](../../../@main/contract/reference/APP-JSON.md#hosts-and-release) reference lists the keys that `host` takes for each platform.

## Privacy manifest and permission text

The privacy manifest, `PrivacyInfo.xcprivacy`, lists the data an app collects and why it calls certain system APIs. The build determines where the file comes from.

| Build | Privacy manifest |
| --- | --- |
| `exact build ios` | Written for you. It declares no tracking and no collected data. An app with `persist` state also declares the file timestamp API, with reason `C617.1`. |
| `exact-apple-tool` from a clone | None |
| [An App Store package](../../../@main/toolchain/guides/store.md#prepare-on-a-mac) | With `mobile_worker.py ios`, supply the file with `--privacy`. With `ios-archive`, include it in the signed archive. |

The build ignores a `PrivacyInfo.xcprivacy` beside `app.json`, and `app.json` has no key for it. For the App Store, write the file yourself: list what your app and its Swift packages collect, because the build does not read their manifests.

The sentence iOS shows when an app asks for the camera or another protected feature goes in `apple.permissions` in `app.json`. The build adds it only when a package in the app uses that feature, and warns about any other. A `device.*` grant in `app.ts` does not add one on iOS. [Ask for access](../../../@main/modules/AUTHORING.md#ask-for-access) shows a complete example.

## Build the app

`exact build ios` stamps the app onto a prebuilt iOS host. When you install Exact from a clone, build that host from the clone and pass it with `--host-pack`. The host matches the clone's commit, so build it again after you update the clone. Run this command in the clone to put the Simulator host beside your app's directory.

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

For a device preview archive (`.ipa`), start in the clone on a Mac with Xcode. Pack the device host, then switch to the app directory you [created from Hello](../start.md#create-an-app).

```sh
rustup target add aarch64-apple-ios
cargo run --locked --release -p exact-apple-tool -- pack-dev-device ../ios-host-device
cd ../my-app
exact build ios --profile app-drop --unsigned --host-pack ../ios-host-device
```

This writes the stamped device bundle and `<AppName>.ipa` to `.exact/build/ios/device/`. `--profile app-drop` targets devices (`--sdk device`, the default) and is refused with `--sdk simulator`. Run `exact build ios --profile app-drop --plan --json` to check preview support and inspect blockers without building.

To [sign a development build for your iPhone](../../../@main/modules/AUTHORING.md#sign-a-development-build-for-your-iphone), replace `--profile app-drop --unsigned` with `--sign-identity <fingerprint> --provisioning-profile <path>`. The signed copy goes to `.exact/build/ios/device-signed/`. Physical iPhone verification is pending. Keep `--unsigned` for an external signer.

The device and Simulator templates support gestures, layout pans, built-in haptic cues, UIKit glass and blur materials, SVG, images and custom fonts. Older packs may lack these features.

If your app combines a module such as the clipboard writer with gestures, layout pans, materials, images or custom fonts, build it from source. This includes fonts bundled under `assets/fonts`. An `app.ts`, custom Swift files, collections, canvas worlds, `wakelock`, `copyText` or `delivery.json` can still require a native build. When stamping is refused, `exact build ios` stops with `build.stamp-refused` and names the blockers. Run `exact build ios --plan --json` to inspect them in advance.

A stamped app keeps one scene on iPad. When a button calls `openWindow`, the route opens in the current window. A route with [`split`](../navigation.md#show-a-list-beside-its-detail) also shows one screen at a time, in this app and in `exact dev ios`. To try a second scene or a split in the iPad Simulator, build a standalone `core` app from the root of the clone.

```sh
cargo run --locked -p exact-apple-tool -- build simulator --app ../my-app/app.contract core
```

To package the app for phones, the App Store or EAS Submit, follow [Export a mobile package](../../../@main/toolchain/guides/store.md#prepare-on-a-mac).

## Export a prepared file

`exact check ios` and `exact check macos` both refuse `saveFile("export", "app:/data/prepared.zip", "Vocabulary.zip")`, which requests a copy of an existing file, and `showSaveFilePicker`, which asks only for a destination. iOS also refuses the [text form of `saveFile` available on macOS](macos.md#export-a-text-file). The iOS [file input](../controls.md#which-control-each-host-draws) imports files.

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

## Foldable layouts

For foldable and dual-screen layouts, read `devicePosture`, `horizontalViewportSegments` and `verticalViewportSegments` from `exactViewport()` and size panes with `env(viewport-segment-* x y)` lengths. The [Duo Lab example](https://github.com/expo/exact/tree/main/apps/duo-lab) exercises side-by-side and stacked pane arrangements on iOS, Android and the web.
