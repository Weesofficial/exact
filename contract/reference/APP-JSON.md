<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# App manifest and grants reference

Put `app.json` beside `app.contract`. It describes the app's identity, packages and platform settings. The only required top-level key is `app`, with `id` and `name`. Run `exact check` to catch unknown keys and other errors against `tools/browser/app.schema.json`.

The schema covers more than any one host supports. Run `exact check ios` or `exact check web`, for example, to verify the packages, grants and settings for that host.

- List [module capabilities](#module-capabilities) such as `clipboard.write` in the `grants` array in `app.json`.
- Declare [grant lines](#grant-lines) such as `clock` in the data module when a host requires them.

```json
{
  "app": { "id": "com.example.sample", "name": "Sample" },
  "host": {
    "ios": { "bundleId": "com.example.sample-ios" },
    "android": { "applicationId": "com.example.sample_android" }
  },
  "name": "Sample",
  "start_url": "/",
  "icons": [{ "src": "assets/icon-1024.png", "purpose": "any maskable" }],
  "grants": ["clipboard.write"]
}
```

Rebuild each target after changing the manifest or grants. Run `exact build ios --unsigned` for an iOS device or `exact --static-web build . --out dist` for a static site.

## Identity and install

Keep `app.id` stable. It identifies the app in the compiled plan. On the web it names the storage keys of `persist` states and gives `web_settings` its default namespace. On iOS and macOS the app's preferences keep `persist` values under it. On Linux and Windows it names the directory that holds saved `persist` values, and `exact check linux` and `exact check windows` refuse a `persist` state without it. Changing it on any of these hosts forgets the saved values. If your store listings use different identifiers, set either or both of the following keys in the same `app.json`.

- `host.ios.bundleId` sets the bundle identifier for iOS builds and signing. It defaults to `app.id`. Use at least two nonempty parts separated by dots, with ASCII letters, digits or hyphens in each part.
- `host.android.applicationId` sets the package name for APKs and Play. It defaults to `app.id` with each hyphen replaced by an underscore. An explicit value needs at least two dot-separated parts. Start each with an ASCII letter and use only ASCII letters, digits and underscores.

Check both identifiers before updating an existing app. Android keeps persisted state in the installed package's private preferences. iOS keeps it in the app's preferences and includes `app.id` in the key when it differs from the bundle identifier. The iOS account Keychain service uses the bundle identifier. Changing identifiers does not migrate saved state or credentials.

Set `host.ios.minimumOS` to the oldest iOS version the app supports. Use a string with one to three numbers separated by dots, such as `"17.0"`. Every iOS build accepts `"17.0"` or later. Without the key, each build uses its own default:

| iOS build | Default if you omit the key | Lowest version you can set |
|---|---|---|
| Standalone, including an app with `dataActor` | `"16.0"` | `"16.0"` |
| Stamped onto a prebuilt host | The host's minimum | The host's minimum |
| Linked with Xcode using a host pack, for example to include local Swift or Rust modules | `"16.0"` | The host's minimum |

The current host packs require iOS 17.0 on a device and iOS 16.0 in the Simulator. Without host metadata, `exact build ios --plan` assumes iOS 17.0 for both targets. To check against a local Simulator pack, run `exact build ios --plan --sdk simulator --host-pack <dir>`.

`exact check ios` refuses a version below `"16.0"`, and warns about one below `"17.0"`, which only a standalone app can use. With `--profile app-drop` it refuses both, as the build does. For glass buttons that use `-exact-control-size` and native measurements, `exact check ios` also requires `"26.0"` or later.

Set `host.android.minSdkVersion` to the oldest Android API level the app supports. Use an integer from 29 through 36 supported by the installed NDK. Write `30` without a decimal point. The default is 29. With an embedded world or app surfaces choose 30 through 36. The default for either is 33. A lower choice reaches older devices with Vulkan 1.1 under the [limits below API 33](../../game/GUIDE.md#android-below-api-33). Without NDK metadata, `exact check` enforces the declared bounds alone. Every selected AAR must support the app's minimum.

Set `host.android.targetSdkVersion` to `37` to opt into [Android 17 behavior](https://developer.android.com/about/versions/17/behavior-changes-17) without raising the minimum. The default is `36`. Keep `36` if the app uses `@exact/local-network`. The package cannot yet request local network access.

A direct Android APK defaults to `["arm64-v8a"]`. For a 32-bit Arm device, install the Rust target with `rustup target add armv7-linux-androideabi` and set `host.android.abis` to `["armeabi-v7a"]`. Check the device with `adb shell getprop ro.product.cpu.abilist`. List both ABIs to share one APK. An embedded game then has an app library and a game library for each ABI and one copy of the shaders and assets. A development build uses the connected device’s preferred ABI when available. To override the list for one build, run `exact build android --abis armeabi-v7a,arm64-v8a`.

ARMv7 requires a source checkout on macOS or Linux. Use it for Contract apps, Rust data apps and [embedded game worlds](../../game/GUIDE.md#android-below-api-33). The pinned TypeScript engine, Rust module providers and prebuilt native modules require `arm64-v8a`.

To offer a direct APK on Android TV, set `host.android.television` to `{ "banner": "assets/tv-banner.png" }`. The [banner](https://developer.android.com/training/tv/get-started/create#banner) is a PNG of 320 by 180 pixels. The TV's home screen shows it without a title, so draw the app's name in it. The APK then lists the app on a TV and needs no touchscreen. Make every action reachable with a remote. A Play build refuses this setting.

To receive [Wear OS data changes](https://developer.android.com/training/wearables/data/events) while the phone app is closed, set `host.android.wearableListenerService` to `{ "name": "com.example.charge.Watch", "path": "/sync" }`. Add `com.google.android.gms:play-services-wearable:19.0.0` to a linked module’s Android SDK. In that module, extend `dev.exact.wear.WearDataService` and override `onDataChanged`. Exact declares the service and checks that Google Play services sent each call. The path matches exactly. Leave the service out of both manifests.

To [let Android Auto browse audio](../../modules/AUTHORING.md#let-android-auto-browse-audio), set `host.android.mediaBrowserService` to `{ "name": "com.example.charge.Radio" }`. The class in a linked module extends `dev.exact.media.CatalogService`. The Kotlin compiler checks this during the build. It supplies a media session and the children of each catalog entry. Leave the service out of both manifests.

To show screens on Android Auto, set `host.android.carAppService` to `{ "name": "com.example.charge.ChargeCarService", "category": "POI", "minCarApiLevel": 1 }`. `name` is a Kotlin class in one of the app's modules that [draws the screens with the Car App Library](../../modules/AUTHORING.md#show-screens-on-android-auto). `category` is `POI`, `NAVIGATION`, `WEATHER`, `IOT` or `MEDIA`. Use `POI` for charging and parking. `minCarApiLevel` is the lowest [Car App API level](https://developer.android.com/training/cars/apps#car-api-level) that the screens need, from 1 to 8.

`host.android.notificationChannels` lists the channels on which [`scheduleLocal`](../../modules/PACKAGES.md#exactnotifications) and a [live activity](../../modules/BUILTINS.md#show-a-live-activity-on-android) can post. Each has an `id` and the `name` that Settings shows. `importance` is `min`, `low`, `default` or `high`. `sound` names a `.wav`, `.ogg` or `.mp3` file under `assets/` that plays at `default` and `high`.

`host.android.notificationIcon` is the small icon of the app's notifications: a `.png` or `.webp` picture, best at 96 by 96 pixels, or a [vector drawable](https://developer.android.com/develop/ui/views/graphics/vector-drawable-resources) in `.xml`, under `assets/`. Android draws its opaque parts in one color, so use a white shape on a transparent background. Without it, they show a bell.

For a direct Android APK, set `app.version` to the display version, such as `"1.2.3"`. Set `host.android.buildNumber` to the Android version code, such as `"23"`. The code must be a decimal string from `"1"` through `"2100000000"` without leading zeros. If you omit it, the builder uses `app.buildNumber` under the same rules.

In CI, `EXACT_VERSION` overrides the name and `EXACT_BUILD_NUMBER` overrides the code independently. A name alone selects code 1. A code alone leaves the name unset. If you supply neither, the APK omits both attributes. `exact check android` and `exact build android --plan` check the resolved values, including CI overrides. Play uses the version and code approved for the release.

To publish a web app manifest with a static site, set `start_url` to a path such as `/` and list at least one icon in `icons`. The build includes `id`, `name`, `short_name`, `display`, `start_url`, `theme_color`, `background_color`, `launch_handler.client_mode`, `share_target` and `icons` when supplied.

Use the optional `host.web.head` array for extra tags. Omitting it has the same effect as supplying an empty array.

| Key | Value | What it does |
|---|---|---|
| `$schema` | path or URL | An editor uses this for completions and checks. An app under `apps/` can use `../../tools/browser/app.schema.json`. |
| `app` | object, required | Set `id` to a reverse-DNS identifier you own, such as `com.example.myapp`. Each part must start with a letter. Set `name` to the native display name. Apple builds default to `"1.0.0"` for `version` and `"1"` for `buildNumber`. See [Android APK defaults](#identity-and-install). `origin` names the web sign-in origin. On the web, it is also the public site origin, required when a [`head` image](../../web/AUTHORING.md#add-pages) names a file in `assets/`. On iOS, a [route with `handoff=true`](../../docs/site/pages/contract-grammar.md#routes) needs it set to an HTTPS origin without a path. `command` names an Exact 2 CLI shim. |
| `name` | string | The full name in the web manifest and the default web page title. |
| `short_name` | string | The name where space is short, such as a home screen or a dock tile. |
| `id` | string | The web manifest's `id`; usually the same as `app.id`. |
| `description` | string | What the app does, in a sentence, for an install prompt or a store listing. |
| `start_url` | string | The first path of an installed web app or a fresh routed iOS window. |
| `display` | `fullscreen`, `standalone`, `minimal-ui` or `browser` | How an installed web app is framed. `standalone` gives it its own window without browser chrome. |
| `display_override` | list of display modes | Preferred display modes in order, such as `window-controls-overlay` for content beside the window controls. |
| `orientation` | Screen Orientation value, such as `portrait` | The default orientation. iPhone and Android lock to it; iPad keeps every orientation, as its multitasking requires. |
| `lang` | BCP 47 tag | Sets the page's initial `<html lang>` and, in an app without string tables, [the language an iOS or macOS bundle declares](#languages-of-an-apple-app). On the web it defaults to the base `strings` table's language, or `en` without tables. A live page with a `setLocale` picker starts in the base table’s language even when `lang` is set. While another table is active, the page uses its language. The active table determines `dir`, even when `lang` overrides the base tag. On macOS the default is `en`. Exact titles its standard macOS menus in Japanese for `ja` and tags such as `ja-JP`, and in English for other languages. |
| `assets` | list of paths | Files and folders under `assets/` that the app's own modules read and Contract does not name, such as `["assets/words"]`. The web, iOS, macOS and Android builds package them, whatever their type. `exact check` refuses a path that does not exist. For files that only one platform reads, use `host.web.assets`, `host.ios.assets`, `host.macos.assets` or `host.android.assets`: the other apps leave them out and build without them. See [how a module reads them](../../modules/AUTHORING.md#package-the-files-that-a-module-reads). |
| `icons` | list of `{ src, sizes, type, purpose }` | Put icons under `assets/`. Static web accepts PNG, SVG, ICO and WebP and uses the first icon as the favicon. macOS and local Android builds use the largest PNG. macOS prefers one for `any` and Android one for `maskable`. `exact build windows --release` uses the largest square PNG and prefers one for `any`. When the list has entries but no such PNG, the checks for these systems warn that the app has the system's default icon. `exact check`, `exact build` and `exact dev web` refuse a damaged PNG that the build would publish or package. For iOS, list an opaque PNG with `"sizes": "1024x1024"`: a build that links the app takes no other. For an iOS distribution build, supply an Icon Composer project in `host.ios.icon` or a square `maskable` or `any` icon of at least 1024 px. |
| `alternate_icons` | list of `{ name, icons }` | Icons for iOS and Android beside the app's own. For example, `[{"name":"Alt","icons":[{"src":"assets/alt.png","sizes":"1024x1024"}]}]`. On iOS and Android, a person can choose one with [`@exact/app-icon`](../../modules/PACKAGES.md#exactapp-icon), and each needs a PNG. Android takes the largest, one with the `maskable` purpose first. For the primary icon and each alternate, iOS picks the first opaque 1024 × 1024 PNG without the `monochrome` purpose. The store archive worker takes the primary icon from `--icon`. Use ASCII letters and digits, starting with a letter. Names must be unique ignoring case. `AppIcon` is reserved. For iOS, build on macOS with Xcode. For Android, build on macOS or Linux. |
| `background_color` | `#RGB`, `#RRGGBB` or `#RRGGBBAA` | The first frame's background: the web page, the iOS launch screen and the Android launch window. Unset, each platform uses its own. On iOS it colors the light launch screen. Set `color_scheme_dark.background_color` for the dark one, which is black without it. An app with `userInterfaceStyle` set to `dark` always opens on its dark launch screen, and `background_color` colors that screen if you set no dark color. iOS draws a translucent color over black. Building the color needs Xcode; `exact build ios` without it leaves the launch screen white or black. |
| `theme_color` | color | The web manifest's theme color, which a browser uses for its toolbar and an installed app's title bar. |
| `color_scheme_dark` | object | Replacements in a dark scheme: `background_color`, `theme_color` and `icons`. |
| `userInterfaceStyle` | `automatic`, `light` or `dark` | The appearance from launch. `automatic` (default) follows the device; `light` or `dark` fixes it on iOS, tvOS, macOS and the web. Android, Linux and Windows follow the device. |
| `renderer` | `platform` or `uniform` | Who draws the app: `platform` (default) is each platform's own drawing, and `uniform` is [Exact's own drawing](#draw-the-app-with-exacts-renderer) on iOS, macOS, Android, Linux and Windows. The web refuses it in every app. |
| `categories` | list of categories, such as `productivity` or `puzzle-games` | What the app is, for a store or catalog. The first one Apple has sets the Apple bundle's category, and a game category turns Game Mode on. |
| `privacy_policy` | https URL | The URL of the privacy policy for the app's store listings. |

### Draw the app with Exact's renderer

Set `"renderer": "uniform"` to let Exact draw the app's boxes, text, pictures and buttons in place of the platform. Text fields stay the platform's. A button without a look of its own gets Exact's one look, except in an alert dialog, and text without a font of its own is set in [Exact's fonts](../../fonts/README.md): headings and button labels in Extra, code in Exchequer Mono, and the rest in Explain Sans.

On Android devices with certain graphics drivers, including Huawei's, Exact automatically uses Android's drawing code. Leave `"renderer": "uniform"` in place. On Android 10 and 11, this fallback uses the system font for text without a font of its own.

`exact check` refuses `"uniform"` for the web in every app. An app with a canvas, a game or a collection is refused on iOS, Android and Linux (`exact check ios` and `exact check android` do not report those build refusals), and on Linux an app with live activities, a query in Rust, signed updates or motion is refused too. `exact check windows` refuses a canvas and a box with `translate`, `rotate`, `scale` or `transform` in an app with this setting, besides [what the Windows host refuses in every app](../../docs/site/pages/platforms/windows.md#check-an-app-for-windows).

In an app with this setting, `exact check ios`, `exact check macos` and the Android build refuse an `image` that has a [`placeholder` or `fadeDuration`](../../docs/site/pages/styles.md#show-something-while-a-picture-loads) (`exact check android` does not report that build refusal). Both attributes work on iOS, macOS and Android with the default renderer.

Leave the key out, or write `"platform"`, for an app that is refused because of this setting. Do the same for an app that needs something that the renderer leaves out:

- **On iOS, macOS and Android:** a box with a `backgroundMaterial`, a radial gradient, more than one gradient, a dashed or dotted border, or a border whose sides differ in color (and on iOS and macOS, a conic or repeating linear gradient). Markdown text with links that `data-markdown-links="true"` turns on and an `image` with `-exact-safe-area-extend` are left out too. So is an `svg` that repeats shapes with `for`, or that sets an `opacity` on a group of several shapes or on a shape with both a fill and a stroke.
- **On iOS and Android:** anything with a `filter` blur. Android accepts one only on an `image`, and macOS refuses `filter`.
- **On macOS and Android:** a symbol, and an `image` with `-exact-tint-color`.
- **On Android 10 and 11:** text in a font that the app brings.
- **On Linux and Windows:** a box with a border whose sides differ in color, and an `image` with `-exact-tint-color`, unless it shows a symbol. An `svg` is left out too if it repeats shapes with `for`, or sets an `opacity` on a group of several shapes or on a shape with both a fill and a stroke. On Linux, so are a box with a `backgroundMaterial` and Markdown text with links that `data-markdown-links="true"` turns on.

The app's log names each of these after `The uniform renderer leaves this out:`. The log does not name these, which are missing too:

- **On Android:** what `:hover` sets.
- **On Linux:** a `scale` that `:hover`, `:focus-visible` or `:active` sets.
- **On iOS, macOS and Linux:** the course of a `transition` of a colour or an opacity that they set. These change at once.
- **On iOS and Android:** the shadow of a `text-shadow`, and on iOS that of a `drop-shadow()`. The text or the box itself is drawn.
- **On Android:** a checkbox, a switch, a slider, a progress bar or spinner, a `select`, and `date`, `time` and `datetime-local` inputs.
- **On Linux:** an `image`'s `placeholder` stand-in.
- **On Windows:** text in a font that the app brings, which is drawn in Segoe UI instead.

## System integration

How the app appears outside its own window: the system's menus, share sheets, links, widgets and purchases.

| Key | Value | What it does |
|---|---|---|
| `shortcuts` | list of `{ name, url, short_name, description, icons }` | Menu items for the app icon on iOS and the web. On iOS, set `apple.symbol` to an SF Symbol name for the icon. Each opens its `url` at the navigation root. Set `navigate=` on the root component's outermost node. |
| `protocol_handlers` | list of `{ protocol, url }` | URL schemes the app opens. A native host delivers the whole incoming URL at the `%s` of `url`, an absolute app path such as `/open?u=%s`. On macOS, the app can [choose the window](#protocol-links-on-macos). `distribution_only: true` registers a handler in Apple bundles only for an archive or `--distribution` build (and skips registering it on local module routes). |
| `file_handlers` | list of `{ action, accept, name }` | The file types an installed web app can open and the action for each. A standalone Mac app can [register read-only types](#macos-document-type). |
| `share_target` | `{ action, params, method, enctype, handle, claim }` | Set `action` to the receiving route. On the web, publish a [web app manifest](#identity-and-install) and give at least one of `params.title`, `params.text` and `params.url` a distinct query parameter name. The browser sends these fields by GET. Static sites cannot receive files. A [standalone iOS app](#receiving-a-share-on-ios) receives them too. |
| `launch_handler` | `{ client_mode }` | Where a launch or an opened document lands: `navigate-existing` (default) delivers it to the front window, `navigate-new` opens a window per document, and `focus-existing` brings the front window forward. |
| `open_url` | `{ schemes }` | URL schemes `openURL` may hand to the system beyond `http`, `https`, `mailto` and `tel`, such as an editor's `vscode`. An undeclared scheme stays refused. |
| `intents` | `{ entities, tools }` | Describes Contract tools for Apple App Intents, Android AppFunctions and WebMCP. A web page offers its tools to the browser's assistant, and a standalone iOS app runs tools that [meet its requirements](#tool-metadata-on-ios) as App Intents, which the prebuilt iOS host cannot do. |
| `controls` | one entry with `kind`, `title`, `symbol`, `tool` and `authentication` | A [recording button](#recording-control-on-ios) and its Live Activity for a standalone iOS 18 or later development app. |
| `widgets` | list of widget entries | [Home Screen and Lock Screen widgets](#iphone-widgets) of a standalone iOS app, and [home screen widgets on Android](#android-widgets): each a `kind`, the `component` that draws it, its `props`, `refresh`, `families` and `preview`. Add a `configuration` to let a person [choose what each widget shows](#choices-in-edit-widget). |
| `quiet_push_when_shown` | boolean, default `false` | In a standalone iOS or Android app with routes and `subscribePush()`, keep a [push](../../modules/PACKAGES.md#register-for-push) quiet when its path and query match the active window. |
| `notification_actions` | object of `{ url, headers, buttons, unconfirmed }` by category | [Buttons on a push](../../modules/PACKAGES.md#answer-a-push-from-its-buttons) in a standalone iOS or Android app with routes and `subscribePush()`. A press sends one POST to `url` with the app closed. |
| `live_activities` | list of Live Activity entries | [Live Activities](../../modules/BUILTINS.md#show-a-live-activity) each have a `kind`, the `component` that draws it, its `state` and `preview`, with `push` for updates by push, `press` for [its buttons on iOS](../../modules/BUILTINS.md#put-a-button-in-an-activity-on-ios), `android` for [the parts of its Android notification](../../modules/BUILTINS.md#show-a-live-activity-on-android), and [starts by push on iOS](../../modules/BUILTINS.md#start-an-activity-by-push-on-ios). |
| `watch` | `{ source, component, independent?, bundleIdSuffix?, sync? }` | The [Apple Watch app](#an-apple-watch-app) that `exact build ios` puts in the iPhone app. |
| `purchases` | `{ catalog }` | In-app purchases: `catalog` is a JSON file of products, relative to `app.json`, whose ids are the products set up in App Store Connect and Play Console. |
| `audio_session` | `ambient`, `playback` or `playback-mix` | In a standalone iOS app, an `audio` element applies the setting on audible Play unless a recording is under way. Without the key it leaves the session alone. Omit the key when a `device.calls` provider owns the session. `ambient` (the default for short sounds) mixes with other apps and obeys the silent switch, `playback` ignores the switch, interrupts other audio and routes long-form audio through AirPlay on iOS, and `playback-mix` ignores the switch and mixes with other audio. On Android and in a standalone iOS app, `playback` also lets an `audio` element, or a `video` whose policy asks for it, [keep playing in the background](../../modules/BUILTINS.md#keep-listening-in-the-background). iOS also needs `"audio"` in `host.ios.backgroundModes`, and accepts `playback-mix` for this too. On the web, both values let an audible `audio` play on while its page is hidden, where it otherwise pauses. |
| `background_tasks` | list of `{ id, kind, handler, constraints }` | Background tasks. `kind` is `refresh` or `processing` for a task that the system schedules, and `module` for one that [the app's own iOS module](../../modules/AUTHORING.md#read-new-health-samples-while-the-app-is-closed) runs, which takes no `constraints`. `handler` names an app source that takes no arguments. `constraints` sets network requirements (`any`, `connected`, `unmetered`) and power flags (`ios.requiresExternalPower`, `android.charging`). iOS derives `UIBackgroundModes` and `BGTaskSchedulerPermittedIdentifiers` from this list and registers the tasks before the first scene connects. See [`@exact/background`](../../modules/PACKAGES.md#exactbackground). |

### Protocol links on macOS

A link that starts the app opens in its first window. While the app runs, `window=` on the line of the link's route picks the window:

- `current` (default): the front window, or a new one if none is open.
- `reuse` or `single`: the frontmost [matching window](../../docs/site/pages/windows.md#which-window-comes-forward), or a new one if none matches.
- `new`: a new window.

Windows that are hidden or minimized come after the visible ones.

This applies to an app that can open more than one window: it calls `openWindow`, has a link that opens a window, or sets `window=` to `reuse`, `single` or `new` on a route. Any other app, and any app with a collection, opens the link in its first window.

### Web links on Android

`host.android.appLinks` lists the web addresses that open the installed app. On iOS, use `host.ios.associatedDomains`.

```json
"host": {
  "android": {
    "appLinks": [
      { "host": "www.example.com", "pathPrefixes": ["/items/"], "paths": ["/about"] }
    ]
  }
}
```

A prefix starts and ends with a slash. `/items/` covers `/items/42` but not `/items` or `/items-old`. An entry without `pathPrefixes` and `paths` covers every address of its host. A library's activity, such as one that ends a sign-in, cannot handle the same host. The app opens at the path and query of the link, so declare a route for each path. When no route takes the address, a closed app opens at `/` and a running app stays where it is.

A link opens the app when its host confirms the app. Serve this file at `https://www.example.com/.well-known/assetlinks.json`, without a redirect:

```json
[
  {
    "relation": ["delegate_permission/common.handle_all_urls"],
    "target": {
      "namespace": "android_app",
      "package_name": "com.example.myapp",
      "sha256_cert_fingerprints": ["<SHA-256 of the certificate that signs the app>"]
    }
  }
]
```

Google Play signs an app with a key of its own. Copy the fingerprint of that key from the Play Console. Without the file, a link opens the browser, or Android 11 and earlier ask which app to use.

To try the links before the site serves the file, confirm the host by hand on Android 12 or later:

```sh
adb shell pm set-app-links --package com.example.myapp 2 www.example.com
```

### Recording control on iOS

Set `host.ios.minimumOS` to `"18.0"` or later and include `"audio"` in `host.ios.backgroundModes`. Give the button a stable kind, a title and an SF Symbol. The intent requests no unlock. iOS shows no microphone prompt for a control, so a press before the person has allowed the microphone starts a Live Activity that says to open the app, and the app asks. If the person refused before, the app offers to open Settings.

```json
"controls": [
  { "kind": "record", "title": "Record an idea", "symbol": "mic.fill", "tool": "startAudioRecording", "authentication": "always" }
]
```

Use `startAudioRecording()` and `stopAudioRecording()` from `@exact/media` in a single-window app with the `media.microphone` grant and `apple.permissions.NSMicrophoneUsageDescription`. Build from source with `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned`. The builder supplies the button, intent and timer. Omit `widgets` and `live_activities`. Use `stopAudioRecording()` to collect the clip before another press.

For a device, [sign the development build](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone) with a profile for the app and another for `<bundle-id>.widgets`. Use `host.ios.bundleId` when set, otherwise `app.id`. From the app directory on a Mac with Xcode, set `IDENTITY` to the development certificate fingerprint and run

```sh
exact build ios --sdk device --sign-identity "$IDENTITY" \
  --provisioning-profile app.mobileprovision \
  --provisioning-profile widgets.mobileprovision
```

Install the app from `.exact/build/ios/device-signed/`. With `--unsigned`, sign `PlugIns/ExactWidgets.appex` first with `widgets-entitlements.plist`, then sign the app with `entitlements.plist`. The signing inputs for both bundles are in `product.json`.

### iPhone widgets

Each entry of `widgets` puts a component on the Home Screen or the Lock Screen of an iPhone with iOS 17 or later. The widget gallery shows it with the values of `preview`. A widget that a person has placed shows the values that `refresh` names.

```json
"widgets": [
  {
    "kind": "next-train",
    "title": "Next train",
    "description": "The next departure from your station.",
    "families": ["systemSmall", "accessoryRectangular"],
    "component": "NextTrain",
    "props": "NextTrainProps",
    "refresh": "nextTrains",
    "preview": { "station": "Palo Alto", "leaves": 1798761600000 }
  }
]
```

```text
type NextTrainProps = { station: string, leaves: number }
type NextTrainEntry = { date: number, props: NextTrainProps }

component App:
  state station = "Palo Alto"
  state leaves = 1798761600000
  derive nextTrains = [NextTrainEntry(date=0, props=NextTrainProps(station=station, leaves=leaves))]
  view:
    text station

component NextTrain:
  props:
    station: string
    leaves: number
  view:
    column gap=4 background-color="light-dark(#ffffff, #101010)":
      text station font-weight=600 line-clamp=1
      time datetime=leaves format="countdown" font-size=22
```

The component can use `column`, `row`, `view`, `text`, `time`, `image`, `progress` and `link`, `if` and `for`, colors for light and dark, one solid border on all sides, rounded corners, and the system's font families. A `text` has one style, so put words of another style beside it in a `row`. A `time` with a `format` that ticks keeps counting while the app is closed. An `image` shows a file of `assets/`, other than SVG, or a `symbol:`, and needs a `width` and a `height`. A `progress` needs a `value`. A `link` opens a route of the app, such as `link href="/trains"` or `link href=path("train", id)`. Write the address on the `link` itself: the widget's values can hold the ID, but not the address. If the route has a `when` guard, the app checks it when the link opens. A small or Lock Screen widget takes one link, and a tap anywhere opens it. The background of the outer element fills the widget to its edge. `exact check ios` names the line of anything the widget cannot draw.

`refresh` names a `derive`, `state` or `resource` of the root component. Its type is `{ date: number, props: NextTrainProps }[]`. The widget shows each entry from its `date`, in Unix milliseconds, until the date of the next one, [also while the app is closed](#keep-a-widget-right-while-the-app-is-closed). To compute the entries in TypeScript, name a resource that a function of `app.ts` answers: `resource nextTrains = upcoming(station) as shape NextTrainEntry[]`.

The app saves the value when it leaves the front, and after each change in the background. It saves nothing until every resource that the value reads has answered, so without a network the widget keeps its last values. An empty list clears the widget. A value holds at most 100 entries and 256 KiB. On iOS, an app with a local collection or canvas drawers can save values this way. Keep collection reads in the app and pass the result as props. An account collection cannot publish widget values.

A [signed update](../../toolchain/guides/app.md) can change the values of a widget, and not the widget itself, because iOS keeps the widgets of the installed binary. The installed app and `exact push --check` refuse an update in which a widget differs, and name its `kind`. A widget differs when its entry in `app.json`, what its component draws, or a resource that the `refresh` value reads is another one, or when it is new or gone. Ship a new binary for it. A picture that an update replaces under the same name stays the old one in the widget.

Build from source with `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned`. For a device, [sign the development build](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone) by passing `--provisioning-profile` once for the app and once for `<bundle-id>.widgets`. Both profiles need the App Group `group.<bundle-id>.widgets`, which holds the values. With `--unsigned`, sign `PlugIns/ExactWidgets.appex` first with `widgets-entitlements.plist`, then sign the app with `entitlements.plist`. `exact check` names the hosts that show no widgets.

#### Mac widgets

Use the [Next train declaration and component](#iphone-widgets) unchanged for the desktop and Notification Center. Run `exact check macos` and build from source with `exact build macos`. Exact generates the WidgetKit extension from Contract. The Mac offers `systemSmall`, `systemMedium`, `systemLarge` and `systemExtraLarge`. It skips a kind that has only accessory families. A `link` opens the app through the reserved `exact3` scheme.

When `refresh` names a root value, the app saves changes while it runs, including changes to the rows of a choice. The default ad hoc build refuses widgets with saved values or rows because it cannot authorize their App Group. WidgetKit can keep showing the dated entries after the app quits. To share them, include a team-prefixed group such as `ABCDE12345.com.example.trains.widgets` in `host.macos.appGroups` and build with `--release --sign-identity <identity>` for that team. The extension gets only `<team>.<bundle-id>.widgets`. Without a team prefix, use `--release --unsigned` and profiles authorizing `group.<bundle-id>.widgets` for both bundles. Sign `Contents/Frameworks/ExactWidgetReload.dylib`, then the [extension and app](#your-own-widgetkit-extension).

For a Mac widget that computes a new timeline while the app is closed, omit the root value and export the function named by `refresh` from `app.ts`. Both `now` and `date` are Unix milliseconds. For example, a train every ten minutes can use the same `NextTrain` component.

```ts
export function nextTrains(now: number) {
  const interval = 600000
  const first = (Math.floor(now / interval) + 1) * interval
  return Array.from({ length: 12 }, (_, i) => ({
    date: first + (i - 1) * interval,
    props: { station: "Palo Alto", leaves: first + i * interval }
  }))
}
```

The build checks a grant-free function at time zero. A standalone timeline with no entity choices needs no App Group. Omit `host.macos.widgetBundle`, which replaces them, and host packs, account collections and `delivery.json` when using Contract widgets on the Mac.

For a signed-in refresh while the app is closed, set `"requiresSecrets": true` on each widget that calls `app.ts`. They share the same module. Declare only `secret.keep` names without a presence policy and `net.fetch` grants for explicit public HTTPS origins. Read the token with `exact:secrets` and send the request with `exact:http`. The extension cannot write secrets. The build checks the exports without running the request.

Build with `exact build macos --release --unsigned`. Both provisioning profiles must allow the app's Keychain group. In both entitlement files, replace `$(AppIdentifierPrefix)` with the common App ID prefix including its final dot. Embed the matching profile in each bundle as `Contents/embedded.provisionprofile`. Sign any reload library first, then the extension and app. The extension's network server entitlement lets the HTTP sender listen on loopback for one connection per request.

#### Android widgets

The same entries give an app widgets on the home screen of Android 12 and later, and `exact build android` adds them. `systemSmall` takes 2 × 2 cells, `systemMedium` 4 × 2, and `systemLarge` and `systemExtraLarge` 4 × 4. An entry with several of these families is one widget, which starts at the smallest and which a person can resize. The component lays out again for each size. Android does not offer an entry with only `accessory` families, and `exact check android` says so.

From Android 15 on, the launcher's list of widgets shows each one as the app draws it, with the values of `preview`. The app draws them when it first comes to the front after an installation, an update or a restart of the device, and until then the list shows the title. After a change of the text size it draws them again the next time that it comes to the front. Before Android 15 it always shows the title. An app can also [offer a widget](../../modules/PACKAGES.md#offer-a-widget-of-the-app) from one of its buttons.

`refresh` follows the rules above. A placed widget shows the app's name until the app has saved its first values. A widget that is narrower than 200 dp opens its first `link` from anywhere, and in a wider one each `link` opens its own route.

Android draws all that an iPhone does except a `relative` time and italics on a time that ticks. It also draws `background-image` with linear and radial gradients, `dashed` and `dotted` borders, `opacity`, and `-exact-tint-color` on a picture. `exact check android` names the line of anything else, such as a `conic-gradient`. A system colour role has the colours of an app without the person's wallpaper palette.

The system limits the pixels of the pictures in one update. Android counts every box with a gradient, a border, corners with different radii, an `image` or a `progress`, for each size of the widget, and twice where light and dark differ. A widget with more pixels than the limit draws these boxes less sharply. Its texts stay sharp. If anything around the texts of a widget sets `font-style="italic"`, write `font-style="normal"` on each `time` that ticks, also on one outside the italic part.

A widget keeps the values of the person who used the app last. When a person signs out, make the `refresh` value an empty list or the values for someone who is signed out.

A `kind` has at most 100 letters. Keep it the same in later versions, because Android removes a placed widget whose `kind` is gone. An app with `delivery.json`, an installed toolchain and a build on Windows give an APK without widgets. `exact check android` warns of the first two. The check and each of these builds refuse an app that reads `placedWidgets`.

#### Keep a widget right while the app is closed

On iOS and Android the system draws an entry of `widgets` from the list that the app saved last, and runs no code of the app for it. So let `refresh` give what will be true later too, with one entry for each time at which the widget changes. This app saves the trains of the next 24 hours, with the types and the `NextTrain` component of the [iPhone example](#iphone-widgets).

```text app.contract
type Clock = { epochAtZero: number }

component App:
  state elapsed = 0
  resource clock = exactTime() as shape Clock
  derive hour = floor((clock.epochAtZero + elapsed) / 3600000) * 3600000
  resource nextTrains = upcoming(hour) when clock.epochAtZero > 0 as shape NextTrainEntry[]
  action tick:
    elapsed = performanceNow()
  task ticker mount:
    every(60000, tick)
  view:
    text "Palo Alto"
```

```ts app.ts
const quarter = 900000

export function upcoming(hour: number) {
  return Array.from({ length: 96 }, (_, i) => ({
    date: hour + i * quarter,
    props: { station: "Palo Alto", leaves: hour + (i + 1) * quarter }
  }))
}
```

The list starts again at each full hour while the app runs. After its last entry the widget keeps showing that entry, so end the list with one that stays true, such as "Open the app for new times". Android changes the widget with an [inexact alarm](https://developer.android.com/develop/background-work/services/alarms#inexact) that does not wake the device, so a change can come some minutes late.

A widget that needs new data while the app is closed, such as a score, depends on the platform:

- **iOS:** use [your own WidgetKit extension](#your-own-widgetkit-extension). Its `TimelineProvider` can [request the data itself](https://developer.apple.com/documentation/widgetkit/making-network-requests-in-a-widget-extension). Or a [background task](docs/recipes/background-work.md) can await a Swift module that writes to the App Group of the extension and reloads the widget. The task opens no window, so it cannot save the `refresh` value of an entry of `widgets`.
- **Android:** not possible yet. `@exact/background` is for iOS only. A module can run its own `JobService`, but it has no function that saves the values of a widget, and it cannot declare a widget of its own. The files in which Exact keeps the values can change in any version, so do not write them.
- **Mac:** export the `refresh` function from `app.ts`, as in [Mac widgets](#mac-widgets).

#### Choices in Edit Widget

Add a `configuration` to the widget entry to let people choose what each copy of the widget shows. Each parameter adds one row to Edit Widget. The menu shows the titles and the component reads the values.

Android shows a screen of the app instead, with one list after the other. It opens when a person adds the widget, and again from the widget's edit or settings button in the launcher. A list of rows, or of more than eight values, has a search field. Leaving the screen before the last choice adds no widget and changes nothing. If every parameter is a menu, Android can add the widget with the defaults and without the screen. The screen uses `background_color` and `theme_color` of `app.json`, and those of `color_scheme_dark` in dark mode.

```json
"configuration": {
  "title": "Departures",
  "parameters": [
    { "name": "detail", "type": "enum", "title": "Show", "default": "time",
      "values": [{ "value": "time", "title": "Departure time" }, { "value": "countdown", "title": "Time left" }] }
  ]
}
```

In the component, inject `snapshot_configuration`. Give the shape one field per parameter, named exactly as in `app.json`. Each field takes `string` or an enum with exactly the declared values. For example, replace the `NextTrain` component above with this one.

```text
type Departures = { detail: enum<"time", "countdown"> }

component NextTrain:
  inject:
    snapshot_configuration: Departures
  props:
    station: string
    leaves: number
  view:
    column gap=4:
      text station font-weight=600 line-clamp=1
      if snapshot_configuration.detail == "time":
        time datetime=leaves format="time-short" font-size=22
      else:
        time datetime=leaves format="countdown" font-size=22
```

The gallery and a newly placed widget use the `default`, or the first value if you omit it. Every copy of a widget kind shares the same `refresh` data. Include everything the component needs for all choices in the props.

Changing the menu requires a new binary. Keep `kind`, `name` and `value` stable when you reorder options or change their titles. If a saved value is missing, the component gets the current default.

#### Rows of the app in Edit Widget

A parameter with the type `entity` offers rows that the app computes, such as the cities of a weather app. Describe each kind of row in `intents.entities`:

```json
{
  "intents": {
    "entities": {
      "country": { "title": "Country", "rows": "countryRows" },
      "city": { "title": "City", "rows": "cityRows", "within": "country", "search": false }
    }
  },
  "widgets": [
    {
      "kind": "forecast",
      "families": ["systemSmall"],
      "component": "Forecast",
      "props": "ForecastProps",
      "refresh": "forecasts",
      "preview": { "cities": [] },
      "configuration": {
        "title": "Forecast",
        "parameters": [
          { "name": "country", "type": "entity", "title": "Country", "entity": "country" },
          { "name": "city", "type": "entity", "title": "City", "entity": "city" }
        ]
      }
    }
  ]
}
```

- `title` names one row.
- Widget rows use the kind name as a filename. Give each kind a unique name even when ignoring case.
- `rows` names a `derive`, `state` or `resource` of the root component with the type `{ id: string, title: string, description: string?, within: string? }[]`. `description` and `within` may be left out. The sheet lists the rows in this order, and its search looks in `title` and `description`.
- `within` names another kind. A widget that offers both lists only the rows whose `within` is the `id` of the chosen row of that kind. A row without a `within` is always listed, and so are all rows until the person chooses. Put the parameter of the other kind first.

The component reads the `id` of the chosen row as `string?`, which is `none` until the person chooses:

```text
type Row = { id: string, title: string, within: string? }
type City = { id: string, country: string, name: string, degrees: number }
type ForecastProps = { cities: City[] }
type ForecastEntry = { date: number, props: ForecastProps }
type Choices = { country: string?, city: string? }

component App:
  state cities: City[100] = [City(id="oslo", country="no", name="Oslo", degrees=4), City(id="rome", country="it", name="Rome", degrees=14)]
  derive countryRows = [Row(id="it", title="Italy", within=none), Row(id="no", title="Norway", within=none)]
  derive cityRows = cities.map(c => Row(id=c.id, title=c.name, within=some(c.country)))
  derive forecasts = [ForecastEntry(date=0, props=ForecastProps(cities=cities))]
  view:
    text "Weather"

component Forecast:
  inject:
    snapshot_configuration: Choices
  props:
    cities: City[]
  derive chosen = cities.find(c => some(c.id) == snapshot_configuration.city)
  view:
    column gap=4:
      match chosen:
        some(city):
          text city.name font-weight=600 line-clamp=1
          text `${city.degrees}°` font-size=28
        none:
          text (snapshot_configuration.city == none ? "Choose a city in Edit Widget" : "Open the app to load this city")
```

The app saves up to 256 KiB per list in the App Group. The sheet is empty until the app has left the front once. It leaves out a row with an empty or NUL-containing `id`, or with the `id` of an earlier row. `"search": false` keeps the rows out of Spotlight. This is the default and the only supported setting.

iOS keeps the choice. A chosen row that the list no longer has keeps its `id`, so that signing out or a failed request does not undo the choice, and the sheet then shows the `title` of its kind. A chosen row whose `within` no longer matches the other choice reads as `none`. Its dependent choices also read as `none`. For example, if a country moves out of the chosen region, both the country and its city read as `none`.

Android keeps the choice too. While the list lacks a chosen row, the widget shows `preview`, and the component reads `none` for that choice. In this case write a text such as "Open the app to choose a city" rather than the values of `preview`. The widget shows the row again when the app lists it again. Until the app has saved a list for the first time, the screen of choices asks the person to open the app.

#### Which widgets a person placed

In an Android app, or a standalone iOS 17 or later app without a collection, canvas drawers or its own [`widgetBundle`](#your-own-widgetkit-extension), read `placedWidgets` to refresh only the choices in use. For a widget of kind `forecast` with a menu named `unit`, the app can list the size and unit of each placement.

```text
type Placement = { family: string, unit: string }
type Placed = { readAt: number?, placements: Placement[] }

component App:
  resource placed = placedWidgets(kind="forecast") as shape Placed
  view:
    text placed.placements.map(p => p.family + " " + p.unit).join(", ")
```

- Give `kind` as a literal naming a widget with a `configuration`. Use one resource per kind.
- `family` is the WidgetKit size name, such as `systemSmall`. Keep this name free when naming parameters. A menu field carries its saved `value` as a string. An entity field is a `string?` carrying its row id or `none`, just as in `snapshot_configuration`. You can omit fields you do not read.
- Use an unbounded list (`Placement[]`) with one record per distinct combination of size and choices. Two small widgets with the same choices share a record.
- `readAt` is the Unix time in milliseconds when the app first read the current set of placements. Repeated reads of the same set leave it unchanged. Before the first read it is `none` and the list is empty.

The app asks iOS at launch and whenever the app becomes active. After an edit or removal, WidgetKit can keep the old choices for a minute or longer. An edit can leave both sets of choices in the list. Use the list to plan refreshes and keep saved data until you know it is safe to discard. Other hosts refuse `placedWidgets`.

On Android 12 and later the app reads the list each time it comes to the front, and a removed widget is gone from the next read. `family` is `systemSmall`, `systemMedium` or `systemLarge`, whichever is nearest to the size that the person gave the widget. A choice whose row is gone reads as `none`.

In `exact test`, the following step answers every kind, so include the fields each resource reads.

```text
answer source "placedWidgets" with {"readAt": 1798761600000, "placements": [{"family": "systemSmall", "unit": "c"}]}
```

### Compiled iOS extensions

To include a keyboard written in Swift, compile the extension for each SDK and point `host.ios.extensions` at the products relative to `app.json`.

```json
{
  "app": { "name": "Editor", "id": "org.example.editor" },
  "host": {
    "ios": {
      "extensions": [
        { "simulator": "build/sim/Keyboard.appex", "device": "build/ios/Keyboard.appex" }
      ]
    }
  }
}
```

Give the keyboard a unique bundle ID such as `org.example.editor.keyboard`. Keep its dictionary in `Keyboard.appex` and set `NSExtension.NSExtensionPointIdentifier` to `com.apple.keyboard-service` in its `Info.plist`. Use regular files and folders throughout the product. The keyboard runs independently of the app and needs no Exact session.

Run `exact build ios --sdk simulator` from source on a Mac. Exact checks the selected executable's arm64 platform, copies the product to `PlugIns/Keyboard.appex` and signs the copy before signing the app. Compiled extensions require the direct profile. Prebuilt hosts and App Store builds cannot embed them.

For a [development build on your phone](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone), supply an unsigned device product without an embedded profile. Pass one profile per bundle. For example, if the editor also has a WidgetKit extension, run this from the app directory.

```sh
exact build ios --sdk device --profile direct \
  --sign-identity "$IDENTITY" --device "$UDID" \
  --provisioning-profile app.mobileprovision \
  --provisioning-profile widgets.mobileprovision \
  --provisioning-profile keyboard.mobileprovision
```

Omit the widget profile for the keyboard alone. Exact uses the keyboard’s `CFBundleIdentifier` to select its profile and signs the copy with its application identifier, team identifier and `get-task-allow`. If the keyboard needs additional entitlements, run `exact build ios --sdk device --unsigned` and sign the extensions yourself before signing the app. Add `--release` for an unsigned release. Rebuild the app to ship changes to the keyboard or its dictionary.

### Your own WidgetKit extension

To keep an existing SwiftUI [`WidgetBundle`](https://developer.apple.com/documentation/swiftui/widgetbundle), point `host.ios.widgetBundle` at its source folder relative to `app.json`. The [Shelf example](../../apple/tool/tests/fixtures/widget-bundle) uses these settings for two widget kinds.

```json
{
  "host": {
    "ios": {
      "minimumOS": "17.0",
      "widgetBundle": { "folder": "ios/Widgets", "product": "ShelfKit" },
      "appGroups": ["group.org.example.shelf"]
    }
  }
}
```

For Swift files and resources alone, use `"widgetBundle": "ios/Widgets"`. To share a Swift library, name one product whose package is in the `apple/SDK/` or `ios/SDK/` folder of a provider the app uses. Shelf puts [ShelfKit](../../apple/tool/tests/fixtures/widget-bundle/modules/shelf/ios/SDK/ShelfKit) in `modules/shelf/ios/SDK/ShelfKit/`. Its folder and library product have the same name.

Both targets `import ShelfKit` to use the same Codable type and App Group store. Exact builds that product and its dependencies separately with extension API restrictions. Neither the product nor its dependencies can use a Swift package binary target. The extension cannot import the app's Exact modules.

The folder supplies one `@main` entry point. Exact compiles the Swift files together in Swift 5 mode and uses the app's minimum iOS version. Set `minimumOS` to at least `"17.0"` to use `containerBackground` without an availability check. Exact builds one widget extension, so omit `live_activities` and `controls` when you supply the bundle. An app can have both the bundle and `widgets`: the bundle replaces `widgets` on iOS, and the Mac and Android still show them.

Exact compiles asset catalogs and copies plain resources to the extension root, preserving the contents of `.lproj` and `.bundle` folders. Keep resource names unique. Exact generates `Info.plist` and entitlements from `app.json` and skips the project's copies. Keep the widget source folder free of symbolic links, Swift packages, string catalogs, Metal, C, Objective-C and storyboards.

On macOS, set `host.macos.widgetBundle` to the source folder, for example `"Widgets"`. It replaces `widgets` on the Mac only. Put shared Swift types in that folder with the views. The product form above is specific to iOS. Use `host.macos.appGroups` for the groups shared by the app and extension. A link such as `.widgetURL(URL(string: "exact3:///books/dune"))` opens `/books/dune` even when the app has stopped. Leave the `exact3` scheme out of `protocol_handlers` and authentication callbacks. Build without a host pack. Development also uses a dedicated app.

Run `exact build macos` without a host pack. For a group starting with `group.`, use `--release --unsigned` and embed a matching profile in each bundle. Sign `Contents/PlugIns/ExactWidgets.appex` first with its `Contents/Resources/ExactWidgets.entitlements`, then sign the app with the plist beside it.

Share data through an App Group. Shelf's [Swift module](../../apple/tool/tests/fixtures/widget-bundle/modules/shelf/ios/Shelf.swift) writes a snapshot to the group's container, then asks WidgetKit to reload just the book widget.

```swift
WidgetCenter.shared.reloadTimelines(ofKind: "last-book")
```

The widget opens the book with `.widgetURL(URL(string: "exact3:///books/dune"))` even when the app is closed. The second widget uses its own `TimelineProvider` to schedule a change at 4 a.m.

Build from source with `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned`. For a device, [sign the development build](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone) with separate profiles for the app and `<bundle-id>.widgets`. Enable the shared App Group in both profiles. With `--unsigned`, sign `PlugIns/ExactWidgets.appex` with its profile and `widgets-entitlements.plist` before signing the app. To change the extension, ship a new binary. A [signed update](../../toolchain/guides/app.md) leaves the installed extension in place.

### Receiving a share on iOS

Declare the receiving route and the names of its query parameters in `app.json`. Leave out the parts that the app does not need, and give each of the others a name of its own.

```json
"share_target": { "action": "/inbox", "params": { "url": "url", "title": "title", "text": "text" } }
```

Read a value with `searchParam(top(nav), "url")` on `/inbox`. A part that the sender did not give arrives as `""`.

- **`url`** takes one page or link that starts with `http` or `https`. The extension refuses a link with a user name or password in it. For a page that is shared from Safari it is the address in the page's `<link rel="canonical">`, or the page's own address when it names none.
- **`title`** is the title of the Safari page, or the title that the sending app puts on the shared item. The `title=` of `share(…)` is no such title: iOS gives it to Mail as the subject, and to no extension. The title is cut at 4,096 UTF-16 units. A link that the reader holds down in a Safari page arrives without a title, because the page's title is not the link's.
- **`text`** takes one inline text item. It keeps the text of an attributed string and ignores formatting. Share text directly, without a file attachment.

The app appears in the share sheet for text when it names `text`, and for pages and links when it names `url` or `title`. An app that names `text` and not `url` gets the address in `text`. By default the extension saves the share, up to 65,536 UTF-8 bytes in all, and returns to the sender.

The inbox holds up to 32 shares. On each foreground entry the app opens the oldest valid share once the receiving view is ready. By default (`"claim": "delivered"`), it removes the item after the route opens. If opening fails, the app tries the same item on the next foreground entry. If you need to finish saving an item before removing it, opt into acknowledgement.

```json
"share_target": { "action": "/inbox", "params": { "url": "article" }, "claim": "acknowledged" }
```

`exact check web` and web builds refuse `"claim": "acknowledged"`, because the browser opens the route without an inbox. If the same `app.json` also builds for the web, leave `claim` out. The iOS app then uses the default, `"delivered"`, and removes each share after its route opens.

Read `searchParam(top(nav), "shareId")` on the receiving route. Exact reserves this name for the UUID of the share. Pass it and the article to an app-owned Swift provider.

```contract
action importArticle:
  send saved = save(id=searchParam(top(nav), "shareId"), url=searchParam(top(nav), "article"))
```

Use the ID as a unique key. Acknowledge after the transaction commits, including when the row was already saved.

```swift
func save(context call: CallContext, args: LocalReader_SaveArgs) async throws -> Bool {
  try await articles.saveOnce(id: args.id, url: args.url)
  return try await context.acknowledgeShare(args.id, for: call)
}
```

Only the open share in this session can be acknowledged. The call returns `true` after removal, returns `false` for an ID that has no matching pending claim, and throws if the call has expired or removal fails. Until acknowledgement, the item stays first in the inbox. The app can return to the foreground without interrupting an edit. If it exits, the next launch receives the same ID. Sharing the same article again gives it a new ID. Omit `handle` when using this mode. An app with an account collection cannot use it.

To review several shares in one visit, let the provider open the next one when the app asks for it.

```swift
func next(context call: CallContext, args _: LocalReader_NextArgs) async throws -> Bool {
  try await context.openNextShare(for: call)
}
```

`openNextShare` returns `true` only when this call opens the oldest waiting share. It returns `false` when the inbox is empty. After an acknowledgement, the next foreground entry can also open a share. If another request or a foreground entry opens it first, the call throws `ModuleCallError.busy` until that share is acknowledged. Acknowledge a share the user discards too, because later shares wait behind it.

The call also throws `busy` if a waiting share cannot open, for example while another app is in front. A live call from a headless background task gets `busy` because the task has no receiving view. A call that expires before a share opens throws `ModuleCallError.cancelled` and leaves the share in the inbox.

Each share arrives as a navigation to the route. To show it in place of the one before, give the root `navigate=` an action that calls `replace` on this route, and mark the parameter as `identity` so that each share starts a fresh screen.

```contract
routes nav:
  home "/" Home
  inbox "/inbox" ?article: string = "" & shareId: string = "" identity Inbox

component App:
  action follow(url: string):
    nav = top(nav).name == "inbox" && url.startsWith("/inbox?") ? replace(nav, url) : go(nav, url)
  view:
    main navigate=follow:
      outlet
```

If the user needs to sign in, save the share in persistent app state when the route opens. An app with [records per account](../../docs/site/pages/sign-in.md#keep-records-per-account) keeps that state apart for each login, so what a signed-out person saved is not there after the sign-in. A person who signs in while the share's route is open gets that route again, with the same share. A cancelled sign-in, or one from another route, does not bring the share back.

Use a single-window app without `surfaces`, `worlds` or Canvas drawers in `data/`. Its collections, if any, must have `partition account keep-sealed`. Build from source with `exact build ios --sdk simulator`. For a device, [sign the development build](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone) with two profiles. Enable the same App Group `group.<bundle-id>.share` on the app and the `<bundle-id>.share` extension. Use `host.ios.bundleId` when set, otherwise `app.id`. With `--unsigned`, sign the extension first using `share-entitlements.plist`, then the app using `entitlements.plist`. Release plans report the required archive or catalogue link. Omit `share_target` for Android, macOS, Linux and Windows builds.

### Handling text inside the iOS share sheet

To validate text before it reaches the inbox, map only `params.text` and add `"handle": "submitShared"` beside `action`. Export that function from `share.ts` beside `app.contract`. The field name comes from `params.text`. For example, with `"params": {"text": "score"}`, use the following handler.

```ts
import type { ShareReply } from "./app.contract";

export function submitShared({ score }: { score: string }): ShareReply {
  if (!/^Puzzle \d+:[0-5]\d(?: |$)/.test(score)) {
    return { outcome: "refused", message: "That isn't a puzzle result." };
  }
  return { outcome: "open", message: null };
}
```

- `refused` shows the validation error and saves nothing.
- `done` shows a checkmark and the result and saves nothing.
- `open` saves one draft for `action` and closes the sheet.

Use one nonempty line up to 1,024 UTF-8 bytes for `done` or `refused`. A throw, an invalid reply or a 10-second timeout takes the same path as `open`. If saving fails, the sheet reports the error.

The handler can import a parser shared with `app.ts` and read public settings as `import.meta.env.NAME`. List the names in `app.json` under `env`. Only use values that can ship in the binary.

Run `exact check ios` with the [TypeScript tools](../../docs/site/pages/start.md#typescript-tools) installed. Only the extension loads this module. It runs the code shipped with the binary. For sign-in, return `open` and finish in the app. Omit `handle` on other hosts.

#### Posting the text from the sheet

The handler can also post the share and show the server's answer, so that the reader stays in the sending app. Declare the server and the secret in `share.ts` and return `send` with one request. The extension posts it and calls the function again with the answer.

```ts
import type { ShareAnswer, ShareReply } from "./app.contract";

export const grants = `net.fetch https://league.example
secret.keep session`;

export function submitShared(share: { score: string }, answer: ShareAnswer | null): ShareReply {
  if (answer) {
    if (answer.status !== 200) return { outcome: "open", message: null };
    const { rank, of } = JSON.parse(answer.body);
    return { outcome: "done", message: `Ranked ${rank} of ${of}` };
  }
  const time = /^Puzzle (\d+):([0-5]\d)(?: |$)/.exec(share.score);
  if (!time) return { outcome: "refused", message: "That isn't a puzzle result." };
  return {
    outcome: "send",
    request: {
      url: "https://league.example/scores",
      headers: [
        { name: "authorization", value: "Bearer {secret:session}" },
        { name: "content-type", value: "application/json" },
      ],
      body: JSON.stringify({ seconds: Number(time[1]) * 60 + Number(time[2]) }),
    },
  };
}
```

- **Grants.** Name each origin in full with `net.fetch`, and each secret with `secret.keep` and no [user presence](#require-user-presence). `share.ts` takes no other grants.
- **Secrets.** `{secret:session}` in a header value stands for the kept secret. The extension fills it in from the app's Keychain, and the function never sees it. With the app's own [`auth`](#oauth-clients), name `auth.secret`, such as `secret.keep auth.access_token` and `Bearer {secret:auth.access_token}`. The extension then sends the token of the person who is signed in. A login [to two APIs](../../docs/site/pages/sign-in.md#sign-in-to-two-apis-on-apple-hosts) sends each API its own token. A secret that a local Swift module keeps is a generic password with the service `<bundle-id>/exact.secrets` and the secret's name as its account. On a device, the provisioning profile of `<bundle-id>.share` must allow the keychain groups in `share-entitlements.plist`.
- **The request** is a `POST` that carries no stored cookies. The request and the answer hold at most 64 KiB each. A redirect is not followed, so its 3xx status is the answer. Without a `content-type` header the body is sent as plain text.
- **One request per share.** A second `send` counts as `open`.

The share goes to the inbox as with `open` when the secret is missing, nobody is signed in, the token has expired, the server cannot be reached or the answer does not arrive within the 10 seconds. The server may still have accepted a request whose answer was lost, so accept the same share twice. The extension cannot refresh an expired token. Return `open` for a 401 and refresh it in the app.

### Background tasks on iOS

On iOS, background tasks require a standalone app. Handlers run only bundled bytecode, so the build refuses tasks in an app with `delivery.json`. Declare each handler in Contract with a return type of `unit`, `bool` or `string` and export it from `app.ts`. Return `null`, `true` or `"done"`, respectively, to complete the task. For a task of kind `refresh` or `processing`, returning `false` or any other string requests a retry.

A task of kind `refresh` or `processing` runs after the app calls [`registerSync` or `requestSync`](../../modules/PACKAGES.md#exactbackground) with its `id`. Until then nothing is scheduled.

Exact does not retry a task of kind `module`. Instead, `runBackgroundTask` returns `false` to [the module that ran it](../../modules/AUTHORING.md#read-new-health-samples-while-the-app-is-closed), which can run the task again.

A background handler can call `fetch` from `exact:http` under the app's `net.fetch` grants. Keep request and response bodies in memory. File transfers need the foreground worker. Expiration cancels the request and discards the reply. The server may already have acted on a write, so make retries safe.

An iOS background handler can await an `async` operation from a `local/*` package. Background calls carry no user activation, so Exact refuses `present` operations. If the task expires, Exact cancels pending calls.

### An Apple Watch app

In `app.json`, set `"watch": {"source": "watch.contract", "component": "Workout"}`. Put
`watch.contract` beside `app.contract` and declare `Workout` first. The watch app runs this
Contract even with the iPhone out of reach. `app.ts` and network requests stay on the phone.

By default, users can install the watch app on its own. If it needs the iPhone app to work,
add `"independent": false` inside `watch`. This sets
[`WKRunsIndependentlyOfCompanionApp`](https://developer.apple.com/documentation/bundleresources/information-property-list/wkrunsindependentlyofcompanionapp)
to false. Your watch app still needs to handle the phone going out of reach.

For an app with a live Rust data source declared in `rust.module.package`, use the same
`resource` calls on the watch. The first such call in the plan selects the data crate for
the watch build. The watch opens its own instance, so use `watch.sync` for shared state.
A watch that uses only built-in sources such as `exactTime()` links no app crate.

To answer a call on the watch, put the Swift implementation of `local/pulse` in
`modules/pulse/watchos/`. The phone uses `modules/pulse/ios/`. Both implementations
share all operations, streams and grants in `module.contract`. A module that only the watch
calls needs no implementation for any other platform. Put native views
and phone-only grants in a separate module. In shared components, test
`page.platform == "watchos"` on a resource from `exactPage()`.

The [pulse sample](../../apple/tool/tests/fixtures/watch-pulse/) uses simulated readings.
It reads the initial value once, subscribes to a `latest-value` stream and starts a
call from a button. The stream keeps its last sample in memory while the app sleeps.
It sends nothing to the phone. To [show live heart rate on both screens](../../modules/AUTHORING.md#show-apple-watch-heart-rate-on-iphone),
install `watch-workout` and `watch-pulse` and leave out `watch.sync`.

For a HealthKit provider, declare `requires device.health-read`
and include that grant in `grants` with `apple.permissions.NSHealthShareUsageDescription`.
Writing workouts also needs `device.health-write` and `NSHealthUpdateUsageDescription`.
For a workout that continues in the background, add `requires device.workout-processing`
to the same module and `"device.workout-processing"` to `grants`. This adds
`workout-processing` to the watch's `WKBackgroundModes`. Only targets that call a
HealthKit provider need HealthKit in their profiles. Test real readings on a paired watch.

```contract
component Workout:
  state step = 0 persist
  action advance:
    step = step + 1
  view:
    column gap=18 padding=6:
      text `Set ${step + 1}`
      button press=advance height=44:
        text "Done"
```

- The watch app draws `column`, `row`, `text`, and `button` with one `text`. A plain `list` scrolls
  with the whole view. Use `if`, `match` and `for` to choose its rows.
- A `button` shows the platform's button. Choose between its texts with `if`. Set its size,
  `margin` and `padding`, and put other layout on a `column` around it.
- Set `font-size`, `font-weight` and `color` on `text`. Lay out boxes with sizes, `padding`, `margin`,
  `gap`, flex and grid.
- Show a system symbol with a literal name and a progress bar with a value. For example, with
  `step` counting completed sets and `total` counting all sets, write

  ```contract
  list gap=4:
    text "Sets" font-weight=700 color="#ff7700"
    image "symbol:heart.fill" alt="Heart" width=20 height=20
    progress value=step max=total height=10
  ```

- Mark a root state `persist` to keep it when the app closes. A value whose JSON text is over
  256 KiB is not saved.
- watchOS draws a button up to 56 points high, centred in its box. Leave at least 16 points
  between buttons with `height=44`.

To send an edited routine to the watch and return finished sets to the phone, add this to `watch` in `app.json`.

```json
"sync": { "state": ["routine"], "watchState": ["finished"] }
```

Use either list or both. Declare each name as a root `persist` state of the same type in both
entries. Only the phone writes names in `state`. Only the watch writes names in `watchState`.
For example, declare `state finished: number[] = [] persist` in both entries. On the watch,
keep the rep counts for all completed sets in `finished`. On the phone, read `finished.length`.

Each side sends its latest saved values together. A new snapshot replaces any pending one, so
the phone can receive several sets at once. Until the first delivery each side shows its own
initial values. The last delivery stays available offline. Copy any targets that must stay
fixed during a workout. A snapshot over 65,536 bytes including its encoding stays local and
the system log gives its size. Keep secrets out of synced state. An app with its own Canvas drawer or a
[collection](../../docs/site/pages/sign-in.md#keep-records-per-account) cannot sync state.

An iPhone app cannot use both `watch.sync` and [`background_tasks`](#background-tasks-on-ios).
`exact check ios` refuses the pair. Remove one of them from `app.json`. A `watch` entry without
`sync` can stay beside background tasks.

A timer runs while the watch app is open. watchOS suspends the app some time after the wrist drops,
and a timer that missed ticks fires once when the app wakes. For a rest or a countdown, save the
Unix time at which it ends in a `persist` state, as the example does. After a sleep or a launch it
then ends at the first tick past that time. watchOS plays no haptic while the app is inactive or in
the background, so `haptic(kind)` waits until the app is active again.
`"success"`, `"warning"` and `"error"` play the watchOS success, notification and failure haptics.
Every other kind plays a click.

The [workout example](../../host/trials/watchos/workout/) reads the same `routine.json` at
build time in both entries. The phone computes the total in TypeScript and can add reps, which
it sends. The watch advances through the rep targets on each Done press and keeps the targets that
a workout started with. It returns the finished sets to the phone. Between two sets it counts down a 60-second rest and plays a haptic at the
end. A watch call to an app source in a TypeScript project fails the build with the source name.

Build from an Exact checkout on an Apple silicon Mac with Xcode and the
[TypeScript tools](../../docs/site/pages/start.md#typescript-tools). In your app's directory, run

```sh
rustup target add aarch64-apple-watchos-sim
exact build ios --sdk simulator
```

`Watch/<Name>.app` in the iPhone app defaults to the bundle id `<id>.watchkitapp`, the iPhone app's
name and versions, and `<id>` as its companion. It runs on watchOS 26 or later on an arm64 watch.
To keep an existing companion ID such as `org.example.gym.watch`, set `"bundleIdSuffix": "watch"`
inside `watch`. Exact adds the dot and uses the iPhone target's actual bundle ID as the prefix,
including any `host.ios.bundleId` override. Use ASCII letters, digits and hyphens. The names
`share` and `widgets` belong to other extensions.

For a watch icon, include a 1024 by 1024 PNG in `icons` with `"sizes": "1024x1024"`.
The embedded watch app gets its own catalog compiled from the primary artwork.

Install the iPhone app on a simulator and its `Watch/<Name>.app` on the paired watch simulator with
`xcrun simctl install`. `exact open ios` runs the iPhone app without the watch app.

From a checkout, `exact dev ios` also starts the watch app if the iPhone simulator is paired with a
booted watch simulator. Pair them once with `xcrun simctl pair <watch udid> <iPhone udid>`, and
start the watch with `xcrun simctl boot <watch udid>`. After an edit of the watch app, a save
builds and starts it again. With `watch.sync`, the checkout builds the phone app with its
own bundle ID so the two apps can exchange saved state. This takes longer on the first build.

For a watch, run `rustup target add aarch64-apple-watchos` and
`exact build ios --sdk device --unsigned`. The watch app's bundle ID needs a provisioning profile of its
own. Sign `Watch/<Name>.app` with that profile and `watch-entitlements.plist`, then sign the iPhone
app with `entitlements.plist`. Both files are beside the iPhone app. For the App Store, build with
`mobile_worker.py ios-payload` or your own archive, sign it, and import it with
[`ios-archive`](../../toolchain/guides/store.md#prepare-on-a-mac).

### Tool metadata on iOS

Each `intents.tools` key names a Contract `tool`. Its entry requires a nonempty `title`. The optional `doors` list selects descriptors for `apple`, `android` or `web`. A `destroys` tool selects `apple` by default. It can add `web` when its entry has `confirm`, and cannot select `android`.

- Under `parameters`, use the action's parameter names. Each accepts `title` and `description`. A string can name an `entity` declared in `intents.entities`. A number can specify `"type": "integer"`.
- Set `parameters.<name>.prompt` to the question Siri asks for a missing value.
- Each string in `apple.phrases` contains `${applicationName}`. With at least one phrase, `apple.systemImage` selects the App Shortcut’s SF Symbol (default `app`).
- `apple.authentication` accepts `required`, `local` or `always`.
- `apple.openOnFailure` defaults to `false`. Set it to `true` to offer to open the app when the tool’s `fails when` condition is true after the action.
- `confirm` is what a web page asks the person before a `destroys` tool runs. It takes a `message` and an optional `cancel`, the label of the button that refuses.

The Apple descriptor records the tool's inputs, result schema and confirmation requirement. A standalone iOS app also gets an App Intent for each tool, and an App Shortcut for each tool with `apple.phrases`. [Declare tools in your app](../../docs/site/pages/agents.md#declare-tools-in-your-app) shows the settings. This build requires:

- `"minimumOS": "17.0"` or later in `host.ios`.
- An `apple` object, which can be empty, in each tool's entry. If the entry lists `doors`, include `apple`. Remove `apple.tool` if present.
- A local action with one or more required arguments. Each can be an unrestricted string, a finite number, a safe integer or an entity offered by a declared widget. The result is optional and must be numeric when present. Leave out the `destroys` and `available when` clauses.
- One window without recording controls (`controls`), a custom widget bundle (`host.ios.widgetBundle`) or signed plan updates (`delivery.json`).

With a valid tool and its metadata, `exact build ios --plan --json` exits 0 with `stampable: false`. The `native_reasons` list identifies two blockers.

- `/intents` requires a native binary (`manifest_native_binary`).
- The prebuilt host cannot run the Contract `table.tools` entries (`core_engine_unsupported`).

For the prebuilt host, omit both `intents` and the `tool` declarations. Call the underlying action from a control and handle missing input and failures in the app.

## Packages and modules

Which packages and native modules the app links, and how each is configured.

| Key | Value | What it does |
|---|---|---|
| `packages` | list of names, or an object | List the packages Contract imports, such as `@exact/clipboard` or `local/camera`. A list gives each package empty settings. An object gives each package its settings by target, as its interface declares them. Refer to a secret by the environment variable that holds it, such as `{ "env": "EXACT_GOOGLE_MAPS_API_KEY" }`. |
| `modules` | list of tags | Custom element tags served by the app's module. An undeclared custom tag can cause `bake-unknown-module`. On the web, `"app-sources"` without a `modules/web` directory selects [trusted browser sources](../../web/DATA.md#trusted-browser-sources). |
| `grants` | list of strings | The [module capabilities](#module-capabilities) and any scoped entries the provider requires. |
| `link` | list of runner capability names or `local/<slug>` | Runner capabilities (such as `markdown`, `motion`, `router`, `sqlite`, `auth_session` or `presence`) or `local/<slug>` packages that a production native build links ahead of use. Otherwise a build links what the app and its grants use. These are distinct from `app.json` `grants`. |
| `config` | object | Named configuration strings by first-party package id. |
| `moduleConfig` | object | Settings keyed by module name. Settings alone do not activate a launch module. |
| `implementations` | object | The implementation each module interface binds on a target when the build cannot choose alone, as `{ "@exact/geolocation": { "web": "@fast/geolocation-web" } }`. Two candidates with no entry here are refused (`bake-implementation-ambiguous`). |
| `launch` | list of module names | Launch modules in startup order on macOS. iOS refuses these entries with `contract-module-target-unsupported`. An app for both lists them in `host.macos.launch`, which run after those of `launch`. The module `mac-alerts` supplies the type `MacAlertsLaunch`. |
| `hatches` | list of words, or an object | The app's hatch words: a node marked `hatch="word"` hands its platform view to the app module. An object names the platforms that handle each word, as `{ "avatar": ["ios"] }`. Only iOS passes the view to Swift, and the web and Linux refuse a word listed for them, which a plain list does. See [Set a native property on iOS](../../docs/site/pages/access-hatches.md). A word the Contract uses that this key lacks is refused (`bake-undeclared-hatch`). |
| `data` | list of words | The app's `data-*` attribute words, without `data-`. A `data-*` attribute in the Contract that this key lacks is refused (`bake-undeclared-data`). |
| `permissions` | object | Android permission names and usage text. For the standard packages, which require each of their Android permissions here (for example, `"android.permission.CAMERA": "Take a photo."`). What a module of the app's own requests goes in `android.permissions`. iOS and macOS read `apple.permissions`. |
| `android` | `{ permissions, contributions }` | What the app approves for the local modules it selects. `permissions` is an array of the Android permissions that their `AndroidManifest.xml` fragments and libraries can request, without usage text. The top-level `permissions` is for the standard packages. `contributions` lists the [native libraries](../../modules/AUTHORING.md#approve-native-code-in-an-android-library) to take from each Android archive. |
| `apple` | object | Apple build switches: `permissions` (usage text by permission name), `haptics` ([a haptic cue to an AHAP file](../../docs/site/pages/ios-haptics.md) under `haptics/`), `twoFingerWorlds` and `launchLink`. |
| `surfaces` | object | [Canvases that your own Rust and shaders draw](docs/recipes/gpu-module.md) on the web, macOS, Android, Linux, Windows and [standalone iOS builds](../../docs/site/pages/platforms/ios.md#build-a-standalone-simulator-app): each Contract canvas surface name to its crate and type, such as `{ "meter": "meter_view::Meter" }`. Android takes either `worlds` or `surfaces`. A name can be in `surfaces` or in `worlds`, not in both. |
| `worlds` | object | 3D game world surfaces on iOS, macOS, Android, Linux and the web: each Contract canvas surface name to its Rust world crate. The `canvas` takes no arguments, and `postMessage` sends the game its values. On iOS and macOS, a `canvas` without `surface` shows the first name in alphabetical order. Android supports a single `"world"` surface key. |
| `multiTouchWorlds` | list of surface names | The surfaces of `worlds` whose game receives [every finger](../../game/guide/TWO-FINGER.md#every-finger-on-ios-android-and-the-web), up to sixteen, on iOS and Android. On the web, `page.mjs` opts in instead. The other hosts refuse this key. |

## Module capabilities

List the capabilities your operations require in `grants`. For `app.contract`, `exact check` reports missing grants (`manifest-grant-missing`) for each of `web`, `ios`, `macos`, `android`, `linux` and `windows` configured under `host` in `app.json`. Even an empty object such as `"ios": {}` selects that host.

If the entry file has another name or none of those hosts is configured, a check without a target can pass with a missing grant. Name a target to check it alone, as in `exact check ios`. With no target, `exact check --strict` also checks the preview used by `exact open` and `exact test`. The [security philosophy](../../security-philosophy.md) describes what grants enforce today.

Check [which standard package calls run on each host](../../modules/PACKAGES.md#where-packages-run) before adding grants. The web supports selected operations. On iOS, Android, macOS and Linux, Contract can call `writeText` from `@exact/clipboard` as a statement. Check the [clipboard limits by host](../../modules/PACKAGES.md#clipboard-limits-by-host).

Standalone iOS, macOS and Android apps without collections can also use the following calls. On iOS, omit Canvas drawers in `data/` too. For iOS and macOS, build an app with `surfaces` or `worlds` [from an Exact checkout](../../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout).

- Read the clipboard with [`readText`](../../modules/PACKAGES.md#exactclipboard) or [`readImage`](../../modules/PACKAGES.md#paste-a-picture) on a press. Copy HTML with `writeHtml` or a picture with `writeImage`. iOS and macOS also support `writeUrl`, `writeItems`, `hasProbableWebURL` and `clipboardKinds`.
- Record audio and [read the level](../../modules/PACKAGES.md#show-a-live-recording-level) with `@exact/media`. You can also record video with sound on [iOS](../../modules/PACKAGES.md#exactmedia) and [Android](../../modules/PACKAGES.md#record-video-on-android).
- [Ask for biometry or the device passcode](../../modules/PACKAGES.md#exactlocal-auth) with `@exact/local-auth`.
- Schedule a reminder with `scheduleLocal` and dismiss it by id with `cancelLocal` from [`@exact/notifications`](../../modules/PACKAGES.md#exactnotifications). iOS and Android also support [`subscribePush` and `unsubscribePush`](../../modules/PACKAGES.md#push-on-android).
- [Show a number on the app's icon](../../modules/PACKAGES.md#show-a-number-on-the-apps-icon) on iOS and macOS with `setAppBadge`, and remove it with `clearAppBadge`. Linux apps can too, as can installed web apps in browsers that support it.

On Linux, apps with or without a collection can call `readText` on a press and use `writeHtml`, with or without `app.ts`. Apps without an account can also call `readImage` on a press. Ordinary apps and apps with device-local collections can call `scheduleLocal` and `cancelLocal` with or without `app.ts`. For [Linux reminders](../../modules/PACKAGES.md#exactnotifications), omit `app.ibc`, `rust.module.package`, `host.linux.updates`, `host.linux.drawing`, kept secrets and live activity calls such as `startActivity`. On iOS, macOS, Android and Linux, pass `tapUrl` to `scheduleLocal` to open a local path on click.

- For `manifest-usage-description-missing`, add the Apple usage text in `apple.permissions`.
- For `manifest-android-permission-missing`, add the Android permission and its purpose in top-level `permissions`.
- For `manifest-config-missing`, supply the package setting in `config`.

For example, a web app that takes photos and copies text includes these entries in its manifest.

```json
{
  "grants": ["media.camera", "clipboard.write"]
}
```

Contract accepts these standard package views.

- [`Map`](../../modules/PACKAGES.md#exactmaps) from `@exact/maps` on iOS, Android, macOS and the web. On iOS, omit Canvas drawers in `data/`.
- [`Viewfinder`](../../modules/PACKAGES.md#take-a-photo-on-ios-android-and-the-web) from `@exact/media` on iOS, Android and the web. On iOS, omit Canvas drawers in `data/`.
- [`barcode-scanner`](../../modules/PACKAGES.md#exactbarcode-scanner) from `@exact/barcode-scanner` on iOS, macOS, Android and the web. On iOS, omit Canvas drawers in `data/`.
- [`pencil-interaction`](../../modules/PACKAGES.md#exactpencil) from `@exact/pencil` in standalone iOS apps without collections or Canvas drawers in `data/`.
- [`shader`](../../modules/PACKAGES.md#exactshader) from `@exact/shader` on the web and Android, and in standalone iOS and macOS apps. The [shader recipe](docs/recipes/gpu-shader.md) lists the limits on each host.
- [`Browser`](../../modules/PACKAGES.md#exactwebview) from `@exact/webview` in standalone macOS apps without collections.

Contract accepts these standard package streams.

- [`audioLevel`](../../modules/PACKAGES.md#show-a-live-recording-level) and [`playbackLevel`](../../modules/PACKAGES.md#show-the-level-of-a-playing-sound) from `@exact/media`. Use `audioLevel` on the web or in standalone iOS, macOS and Android apps without collections (and on iOS without Canvas drawers in `data/`). Use `playbackLevel` on the web or in standalone iOS, macOS and Android apps without collections, and on iOS without Canvas drawers, `surfaces` or `worlds`.
- [`networkChanges`](../../modules/PACKAGES.md#send-again-after-a-reconnect) from `@exact/device` on the web and in standalone iOS, macOS and Android apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`exitReasons`](../../modules/PACKAGES.md#read-how-the-app-ended-before) from `@exact/device` in standalone iOS, macOS and Android apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`clipboardKinds`](../../modules/PACKAGES.md#show-paste-only-when-it-can-paste) from `@exact/clipboard` on iOS, macOS and Linux. On iOS and macOS the app must omit collections, and on iOS also Canvas drawers in `data/`.
- [`loginItem`](../../modules/PACKAGES.md#exactlogin-item) from `@exact/login-item` in standalone macOS apps without collections.
- [`nearbyServices`](../../modules/PACKAGES.md#exactlocal-network) from `@exact/local-network` in standalone iOS, macOS, Android and Linux apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`promptStreaming`](../../modules/PACKAGES.md#exactlanguage-model) from `@exact/language-model` in standalone iOS, macOS and Android apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`hingeChanges`](../../modules/PACKAGES.md#exactsensors) from `@exact/sensors` in standalone iOS and Android apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`state`, `scan` and `notifications`](../../modules/PACKAGES.md#exactbluetooth) from `@exact/bluetooth` in standalone iOS and Android apps without collections. On iOS, also omit Canvas drawers in `data/`.
- [`callEvents`](../../modules/PACKAGES.md#exactcalls) from `@exact/calls` in standalone iOS apps without collections or Canvas drawers in `data/`.
- [`pushEvents`](../../modules/PACKAGES.md#push-on-android) from `@exact/notifications` in standalone Android apps without collections and on the [web](../../modules/PACKAGES.md#web-push).
- [`notificationshow`](../../modules/PACKAGES.md#hear-that-a-reminder-appeared) from `@exact/notifications` on the web and in standalone iOS and macOS apps without collections. Write it as an attribute of the root component's outermost node. On iOS and macOS, the app must also call `scheduleLocal`. On iOS, also omit Canvas drawers in `data/`.

Contract refuses imports of other standard package streams (`contract-module-stream-unsupported`), other views (`contract-module-view-unsupported`) and operations that require bytes, such as `writePng` (`contract-module-bytes`).

The table lists declared capabilities, including ones a host refuses.

| Capability | Package | Needed by |
|---|---|---|
| `app.launch` | `@exact/calls` | The `callEvents` stream on iOS, which registers for calls before the first window opens. An [app-owned module](../../modules/AUTHORING.md) can require it too. |
| `auth.callback` | `@exact/auth-session` | `openAuthSession`. On the web, also add `"auth.callback <callback URL>"` to the same array. |
| `background.sync` | `@exact/background` | `queryAvailability`, `registerSync`, `requestSync` and `unregisterSync` |
| `background.transfer` | `@exact/background` | `enqueueTransfer` and the `transferProgress` stream (`enqueueTransfer` also needs a URL-origin grant) |
| `clipboard.read` | `@exact/clipboard` | `readText`, `readImage` and `hasProbableWebURL` |
| `clipboard.write` | `@exact/clipboard` | `writeText`, `writeHtml`, `writeItems`, `writeUrl`, `writeImage`, `writePng`, the built-in `copyText`, and the built-in [`copyImage`](../../modules/BUILTINS.md#copy-a-picture) (standalone iOS and macOS apps without collections, and on iOS without Canvas drawers, `surfaces` or `worlds`) |
| `device.bluetooth` | `@exact/bluetooth` | `requestBluetooth`, `write`, and the `state`, `scan` and `notifications` streams on iOS and Android |
| `device.calls-push` | `@exact/calls` | The `callEvents` stream on iOS, beside `device.calls` on the [call transport](../../modules/AUTHORING.md#bring-a-call-transport-to-ios). The app ID needs Push Notifications. |
| `geolocation` | `@exact/location` | `getCurrentPosition` and `geolocationPermission` |
| `ipc.listen` | `@exact/local-server` | `bindUnixSocket` |
| `local-auth` | `@exact/local-auth` | `authenticate` and `canAuthenticate` |
| `media.camera` | `@exact/barcode-scanner`, `@exact/media` | The `barcode-scanner` view, `takePhoto`, `takeStillPhoto` (Android), the `Viewfinder` view and all three video recording operations |
| `media.microphone` | `@exact/media` | `startAudioRecording`, `stopAudioRecording`, the latest-value stream `audioLevel` and all three video recording operations. For live samples on standalone iOS, macOS, Android and the web, see [`local/microphone`](../../modules/AUTHORING.md#hear-the-microphone). |
| `net.dns-sd` | `@exact/local-network` | The `nearbyServices` stream. Write a grant for each service type, such as `net.dns-sd _example._tcp` |
| `net.listen.loopback` | `@exact/local-server` | `bindLoopback`, `closeListener` and the `requests` stream |
| `notifications.deliver` | `@exact/notifications` | `scheduleLocal`, `cancelLocal` (iOS, macOS, Android and Linux), `notificationSettings` (iOS, macOS and Android), `setAppBadge` and `clearAppBadge` (iOS, macOS, Linux and the web), `notificationshow` (iOS, macOS and the web), `notificationclick` (iOS and macOS) and the `actions` stream (unavailable in Contract) |
| `notifications.push` | `@exact/notifications` | `subscribePush`, `unsubscribePush`, the `pushEvents` stream (Android and the web) and the `silentPush` stream. Android requires `google-services.json` for both calls and for `pushEvents`. The web requires `config["@exact/notifications"]["web.vapidPublicKey"]` for both calls. |
| `passkeys` | `@exact/passkeys` | `create`, `get`, `isSupported` and `getClientCapabilities` (iOS and macOS also need `config["@exact/passkeys"]["passkeys.rpId"]`) |
| `photos.library` | `@exact/photos` | `queryLibrary` and `openPhoto`; picking photos (`pickMedia`) needs no grant |
| `signin.apple` | `@exact/sign-in` | `signInWithApple` and `getAppleCredentialState` (also needs `config["@exact/sign-in"]["apple.clientId"]`) |
| `signin.google` | `@exact/sign-in` | `signInWithGoogle` (also needs `config["@exact/sign-in"]["google.serverClientId"]`) |
| `webview.partition.admin` | `@exact/webview` | `listPartitions` and `deletePartition` (also requires `webview.partition.attach`) |
| `webview.partition.attach` | `@exact/webview` | A `WebView` in a storage partition, `listPartitions` and `deletePartition` |

For a [Mac process recording](../../modules/AUTHORING.md), grant `device.system-audio-recording` to `local/system-audio` and explain the capture in `apple.permissions.NSAudioCaptureUsageDescription`. The provider needs no microphone grant.

For an [app-owned iOS call transport](../../modules/AUTHORING.md#bring-a-call-transport-to-ios), require `media.microphone` and `device.calls` in the same provider. List both bare names in `grants` and explain microphone use in `apple.permissions.NSMicrophoneUsageDescription`. Rebuild to add `audio` and `voip` for calls while the app is running.

For an [iOS or web provider that reads recordings](../../modules/PACKAGES.md#exactmedia), declare `requires fs.read` in the local module and list `"fs.read app:/tmp"` in `app.json` grants. The same line serves a module on Android. To delete a clip, declare `requires fs.write` and grant `"fs.write app:/tmp"`.

To [run a command-line tool](../../modules/AUTHORING.md#run-a-command-line-tool) from a Mac or Linux app, install `local/process` and name each program in `grants`, as in `"process.run git node"`. A call of any other program is refused.

To [open a route from a Spotlight result](../../modules/AUTHORING.md#open-a-link-in-the-app) on iOS or macOS, declare `requires app.spotlight` in the `module.contract` of one Swift module and list `"app.spotlight"` in `grants`. The app must declare `routes`, and only one of its modules can require this grant. Build a standalone app without collections. On iOS, also omit Canvas drawers in `data/`, `surfaces` and `worlds`.

The other hosts refuse a module that requires `app.spotlight`. In an app that also runs there, call the module under `if page.platform == "ios" || page.platform == "macos":`, with `page` from [`exactPage()`](../../modules/BUILTINS.md). The grant can stay in `app.json`.

To [export text with `saveFile`](../../docs/site/pages/platforms/macos.md#export-a-text-file) from a standalone macOS app or a Windows app, add `"fs.write doc:/"` to `grants` in `app.json`. `exact check macos` and `exact check windows` refuse the call if you grant only a narrower path such as `"fs.write doc:/nested"`.

The manifest cannot scope a standard package grant to a URL origin or path prefix. Both `@exact/oauth` operations fail with `manifest-grant-scope-owed`. The same applies to `enqueueTransfer` on iOS, macOS and Linux. Android and the web refuse that operation with `contract-module-target-unsupported`.

## Grant lines

### Named TypeScript sources

[`dataActor`](#data-build-and-run) is available on the web, and in development builds for iOS and macOS. Their release builds refuse it. For those builds, use the CLI built from source on a Mac with Xcode. Run `exact build ios --sdk simulator` or `exact build macos`. For a device, [sign the development build](../../modules/AUTHORING.md#sign-a-development-build-for-your-iphone) or use `exact build ios --sdk device --unsigned` for separate signing. `exact test` runs it. Shared hosts, `exact open` and `exact verify` refuse the declaration.

In an app with a collection, only a single-window [iOS account app](../../docs/site/pages/sign-in.md#keep-records-per-account) can use `dataActor`. Test that app with `exact test --target ios`, because `exact test` without a target refuses it. In that account app, no function in `app.ts` can use `fetch`, `WebSocket` or `local/storage`. Read the data with a declared HTTP source and pass the result to the actor.

By default, each native `app.ts` call starts with fresh module state. Grant `clock` for `Date` and `crypto.random` for `crypto.getRandomValues`, `crypto.randomUUID` and `crypto.subtle.digest`. A build reads the grant lines without running the file, so write them as [strings it can join](../../docs/site/pages/typescript.md#what-a-function-can-use).

```ts
export const grants = `clock
crypto.random`;
```

On native hosts, `crypto.subtle.digest` accepts `SHA-1`, `SHA-256`, `SHA-384` and `SHA-512`. Pass the algorithm as a string or in an object's `name` property. The name is case-insensitive.

For an app that calls a named TypeScript source, `exact check ios`, `exact check android` and `exact check --strict` flag a grant string that needs a function call or another file, `timers` or `sqlite.open` with `contract-ts-grants`. Use `after(ms, action)` in a Contract task for a delay. For SQLite on iOS, expose the operations through an [app-owned module](../../modules/AUTHORING.md).

A `net.fetch` grant does not add a global `fetch`. For HTTP reads, declare a [Contract source](../../web/DATA.md#data-layers-and-appts). In `exact dev ios`, a standalone iOS or macOS app without a collection, or an Android, Linux or Windows app, you can [import `fetch` from `exact:http`](../../docs/site/pages/typescript.md#what-a-function-can-use). Declare a matching `net.fetch` grant in `app.ts`. Linux refuses the import in some apps, such as one with an account, a document store or native modules, and on Windows `app.ts` cannot both import `exact:http` and call a native module. The linked section lists these limits.

A stateless call can issue a request only for a non-durable mutation sent by an action. The [session actor](../../docs/site/pages/typescript.md#share-typescript-state-across-calls) can request on any one-shot call from its sources, with up to eight requests out at once. With `dataActor`, every function in `app.ts` uses `await fetch(url, options)` from `exact:http`.

To [read a reply as it arrives](../../docs/site/pages/typescript.md#read-a-reply-as-it-arrives), import `fetch` from `exact:fetch` and call it in a source that `dataActor` names. It needs the same `net.fetch` grants and shares the limit of eight requests. `exact test` cannot answer it, so try that source in a standalone iOS or macOS development app.

To [send an app file](../../docs/site/pages/typescript.md#send-an-app-file) with `exactBodyFrom`, add an `fs.read` grant for its path beside the `net.fetch` grant. To [save a reply to an app file](../../docs/site/pages/typescript.md#save-a-reply-to-an-app-file) with `exactBodyTo`, use a path that starts with `app:/data/` and add an `fs.write` grant that covers it beside the `net.fetch` grant. `exact open` and `exact test` refuse `exactBodyTo`, so read the reply's `body` there.

### Data module grants

Each line limits an operation that a host already provides. Granting a file path, for example, does not give an `app.ts` function a file API. The default web build has its own [rules for TypeScript sources](../../web/DATA.md).

For example, an iOS request can read an additional secret already in the Keychain. Declare the grant in `app.ts`.

```ts
export const grants = "secret.keep device.key";
```

For this header secret, write all the grants in one literal. The compiler reports `app-auth-source-secret` if you build the value with `+`, `join` or a constant. See [Use another secret in a header](../../docs/site/pages/sign-in.md#use-another-secret-in-a-header).

If the app uses a Rust data crate instead, return the literal from `grants()` in `data/src/lib.rs`. The data module parser skips blank lines and lines beginning with `#` and rejects the set if a line fails to parse.

| Line | Target | Operation |
|---|---|---|
| `net.fetch https://api.example.com` | An `http` or `https` origin: scheme, host and optional port, no path | `fetch` to that origin. |
| `net.fetch https://*.example.com` | `*` as the leftmost label of a domain with at least two labels | `fetch` to every host strictly under the domain. |
| `net.fetch https:` | A scheme alone | `fetch` to every origin of the scheme. |
| `net.fetch local-network` | The word `local-network` | `fetch` to devices on the local network. From `app.ts`, [also in plain HTTP](../../docs/site/pages/typescript.md#talk-to-a-device-on-the-local-network). For [compiled code](../../docs/site/pages/rust.md#send-a-request) such as `app.rs`, write it under `grants` in `app.json`. On Android, it then opens plain HTTP for the whole app. |
| `net.websocket wss://feed.example.com` | The same four forms, with `ws` and `wss` | Allows a [declared WebSocket stream](docs/recipes/socket-ticket.md) on the web, iOS, macOS, Android, Linux and Windows. In `app.ts`, allows the [`WebSocket` of a session actor](../../docs/site/pages/typescript.md#share-typescript-state-across-calls). Use `ws:` only for loopback in a development build, and not on Android. |
| `net.dns-sd _wled._tcp` | A DNS-SD service type | Discovering that service on the local network. |
| `net.listen unix:/tmp/app` | `unix:` or `unix:<absolute path prefix>` | Listening on a Unix domain socket with `exactListen` on desktop hosts. |
| `fs.read app:/`, `fs.write doc:/` | An absolute path, `app:/`, `doc:/`, `home:/<folder>` or, for `fs.read` only, `bundle:/` (JSON-quote a path with spaces) | Reading or writing files under the path. `home:/` needs a folder under it. |
| `doc.keep` | None | Keeping chosen `doc:/` documents across launches (`recentDocuments` and `forgetDocument`). |
| `sqlite.open doc:/notes.db` | A path, as for `fs.write` | Opening the SQLite database. |
| `env.read HOME` | An environment variable's name, or `login:<NAME>` for a login shell variable | Reading the variable. |
| `secret.keep session` | A name of 1 to 64 lowercase letters, digits, `.`, `_` or `-`. Include at least one character other than `.` and avoid the reserved prefix `exact.presence.` | Keeping a secret in the platform’s secret store. See [limits on user presence](#require-user-presence). |
| `secret.hold ssh.password` | A secret name, as for `secret.keep` | Holding a volatile secret for the current launch only. Cannot share a name with `secret.keep` (`secret-name-twice`). |
| `storage.kv drafts` | A scope of 1 to 64 lowercase letters, digits, `.`, `_` or `-`, with at least one character other than `.` | A key-value store under the scope. |
| `process.spawn /usr/bin/tar` | An absolute path, a `bundle:/`, `home:/` or `app:/` path (never a bare namespace or `doc:/`), or `path:<name>` for a program on `PATH` | Starting the program. |
| `surface.read world`, `surface.write world` | A canvas surface name | Capturing or restoring the named surface. |
| `device.camera cameraPurpose` | A device name and the strings key of its purpose | Camera access. See [Device grants](#device-grants). |
| `auth.session https://accounts.example.com` | An origin, or `https://*.domain` | Signing in through the system browser at the origin. |
| `auth.callback com.example.app:/oauth` | The exact callback URI | Receiving the sign-in callback. |
| `auth.passkey example.com` | A relying-party ID | Passkey operations for a module interface that requests `auth.passkey`. |
| `browser.automation` | None | Driving a partitioned web view for a module interface that requests it. |
| `payment.apple-pay merchant.com.example.shop`, `payment.google-pay` | A merchant ID for Apple Pay, no target for Google Pay | Platform payment sheets for a module interface that requests them. |

No host supports the built-in MIDI commands. For the notes of a keyboard on standalone iOS, Android and web, [install the MIDI module](../../modules/AUTHORING.md#read-notes-from-a-midi-keyboard) and add `device.midi` to `grants` in `app.json`, without a purpose key.

`exact check` warns when the app starts a program through `@exact/child-process` without a `process.spawn` line, or calls a native module that asks permission without the line its interface names (`grant-missing`). Each warning gives the line to add. A passing check does not validate every grant line.

### Require user presence

In a standalone iOS app without an account collection, [`exact:secrets`](../../docs/site/pages/typescript.md#keep-a-secret) can require authentication for each use. Add one policy after the name, as in `secret.keep vault.key biometry-current-set`. Choose `user-presence`, `biometry-any`, `biometry-current-set` or `device-credential`.

On a press, call [`authenticate` from `@exact/local-auth`](../../modules/PACKAGES.md#exactlocal-auth) with `secret` set to the name. In the mutation’s `then` action, check that the status is `"authenticated"` before sending the operation. Unless you ask for a hold, success unlocks one `read`, `write` or `remove` on that name in the same session within 10 seconds. Without an unlock the operation fails with `PresenceRequired` and shows no prompt.

By default the Keychain item is available on this device after the first unlock. To change when it is available, append `apple.accessible=whenUnlockedThisDeviceOnly` or `apple.accessible=whenPasscodeSetThisDeviceOnly`. Each combination of policy and accessibility setting has separate storage. Switching back can restore access to an earlier value.

To let one prompt serve repeated reads, end the line with `hold=`, as in `secret.keep totp.entries user-presence apple.accessible=whenUnlockedThisDeviceOnly hold=5m`. Then call `authenticate(reason="Show your codes", secret="totp.entries", hold="foreground")`.

- Write a positive whole number of seconds or minutes without leading zeroes, such as `hold=90s` or `hold=5m`, up to 5 minutes.
- `hold=` is the last word and needs one of the two `apple.accessible` settings before it.
- The timer starts at the prompt. Reads do not extend it. The hold also ends when the scene enters the background, the device locks or the session ends.
- Each `write` or `remove` still needs its own prompt, without `hold`.

For names the import can use, `exact check` and `exact build` on iOS refuse `optional`, `apple.orWatch` and `apple.orCompanion`. An iOS app with an account collection, a macOS app or an Android app cannot use any presence policy on these names. Android also refuses `android.strongBox`. To keep a secret without a prompt, write just the name, as in `secret.keep totp.entries`.

## Device grants

The list maps each device grant to its iOS usage keys and Android permissions. Host support depends on the operation. For a package such as `@exact/media`, follow its [module capability requirements](#module-capabilities) even when a device line names the same hardware.

For a line marked `<key>`, supply a key from the base strings table so the purpose can be translated.

```ts
export const grants = 'device.geolocation-approximate locationPurpose';
```

`strings/en.json` holds `{ "locationPurpose": "Shows the weather where you are." }`. Omit the key for a line that takes none, such as `device.push`.

- `device.bluetooth <key>`: iOS `NSBluetoothAlwaysUsageDescription`; Android `BLUETOOTH_CONNECT`, `BLUETOOTH_SCAN`.
- `device.bluetooth-background`: needs `device.bluetooth`.
- `device.microphone <key>`: iOS `NSMicrophoneUsageDescription`; Android `RECORD_AUDIO`.
- `device.system-audio-recording <key>`: no iOS key or Android permission.
- `device.microphone-background <key>`: Android `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MICROPHONE`; needs `device.microphone`.
- `device.calls <key>`: Android `MANAGE_OWN_CALLS`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_PHONE_CALL`, `FOREGROUND_SERVICE_MICROPHONE`, `USE_FULL_SCREEN_INTENT`; needs `device.microphone`.
- `device.camera <key>`: iOS `NSCameraUsageDescription`.
- `device.geolocation <key>`: iOS `NSLocationWhenInUseUsageDescription`; Android `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION`.
- `device.geolocation-approximate <key>`: iOS `NSLocationWhenInUseUsageDescription`; Android `ACCESS_COARSE_LOCATION`; instead of `device.geolocation`.
- `device.geolocation-background <key>`: iOS `NSLocationAlwaysAndWhenInUseUsageDescription`; Android `ACCESS_BACKGROUND_LOCATION`, `RECEIVE_BOOT_COMPLETED`; needs `device.geolocation`; not with `device.geolocation-approximate`.
- `device.notifications <key>`: Android `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`.
- `device.push`: needs `device.notifications`.
- `device.speech-recognition <key>`: iOS `NSSpeechRecognitionUsageDescription`.
- `device.photos-add <key>`: iOS `NSPhotoLibraryAddUsageDescription`.
- `device.photos <key>`: iOS `NSPhotoLibraryUsageDescription`; Android `READ_EXTERNAL_STORAGE maxSdkVersion=32`, `READ_MEDIA_IMAGES`, `READ_MEDIA_VISUAL_USER_SELECTED`, `ACCESS_MEDIA_LOCATION`.
- `device.health-read <key>`: iOS `NSHealthShareUsageDescription`; companion key `NSHealthUpdateUsageDescription`.
- `device.health-write <key>`: iOS `NSHealthUpdateUsageDescription`; companion key `NSHealthShareUsageDescription`.
- `device.health-background`: needs `device.health-read`.
- `device.contacts <key>`: iOS `NSContactsUsageDescription`; Android `READ_CONTACTS`.
- `device.calendar <key>`: iOS `NSCalendarsFullAccessUsageDescription`; Android `READ_CALENDAR`; Android `WRITE_CALENDAR` for writes.
- `device.calendar-write-only <key>`: iOS `NSCalendarsWriteOnlyAccessUsageDescription`; Android `READ_CALENDAR`, `WRITE_CALENDAR`.
- `device.local-network <key>`: iOS `NSLocalNetworkUsageDescription`.
- `device.local-auth <key>`: iOS `NSFaceIDUsageDescription`; Android `USE_BIOMETRIC`.
- `device.midi <key>`: no iOS key or Android permission.
- `device.motion <key>`: no iOS key or Android permission.
- `device.background-sync`: no iOS key or Android permission.
- `device.periodic-background-sync`: no iOS key or Android permission.
- `device.background-fetch`: no iOS key or Android permission.
- `device.login-item`: no iOS key or Android permission.
- `device.global-shortcuts`: no iOS key or Android permission.
- `device.global-pointer`: no iOS key or Android permission.
- `device.attestation`: no iOS key or Android permission.
- `device.age-range`: no iOS key or Android permission.
- `device.shareplay`: no iOS key or Android permission.
- `device.private-cloud-compute`: no iOS key or Android permission.
- `device.cloudkit`: no iOS key or Android permission.
- `device.icloud-documents`: no iOS key or Android permission.
- `device.live-activities`: iOS `NSSupportsLiveActivities`.
- `device.tracking <key>`: iOS `NSUserTrackingUsageDescription`.
- `device.alarms <key>`: iOS `NSAlarmKitUsageDescription`; Android `SCHEDULE_EXACT_ALARM`, `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`, `WAKE_LOCK`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SYSTEM_EXEMPTED`.
- `device.nfc <key>`: iOS `NFCReaderUsageDescription`; Android `NFC`.
- `device.serial`: no iOS key or Android permission.
- `device.hid`: no iOS key or Android permission.
- `device.usb`: no iOS key or Android permission.

A companion key uses the same purpose text when the other HealthKit grant is absent. An Android calendar operation that writes events also needs `WRITE_CALENDAR`. A package can require additional permissions. For example, `@exact/media` requires `android.permission.CAMERA` for `takePhoto`.

When a line needs another, include both lines. For example, declare `device.microphone` alongside `device.microphone-background`, each with a purpose key. Choose only one of `device.geolocation-approximate` and `device.geolocation`.

## Data, build and run

How the app's TypeScript and Rust run, what the build reads and which commands the app adds.

| Key | Value | What it does |
|---|---|---|
| `env` | list of names or `{ name, launch }` entries | Public settings read as `import.meta.env.NAME` or as the whole base of a Contract `api` group with `url "{env:NAME}"`. The process environment takes precedence over `.env.local`, then `.env` beside `app.json`. API bases require a build value and cannot use `launch: true`. Native TypeScript builds and the trusted web source build check undeclared and unused names across both kinds of reads. Values ship with the app. Keep secrets out of them. |
| `strings` | `{ base }` | The string tables in `strings/<locale>.json` beside `app.contract`, read by `t("key")`. `base` (default `en`) is the locale every `t` is checked against and the others fall back to. |
| `dataActor` | `{ "scope": "session-reset", "sources": ["addNote", "notes"] }` | The web, and standalone iOS and macOS development builds. Name 1 to 32 distinct `app.ts` sources. They share one set of module state per window, or per page on the web, until a navigation reset, session close or code replacement. Reset on every account change, except in an [iOS account app](../../docs/site/pages/sign-in.md#keep-records-per-account), which clears the state itself when the login changes. Changing app state alone keeps the client. Unguarded resets are local to the window. Guarded sign-out resets reach sibling windows. Use a separate background handler. |
| `typescript` | `{ placement, sources, platforms }` | Where `app.ts` runs: `placement` is `main` (default) or `worker`, globally or per platform. `sources` names directories outside the app that its TypeScript imports, as `{ "core": "../../src/core" }`. |
| `rust` | `true`, `false`, a mode or an object | `module.package` names the app's Rust crate for [Rust data sources](../../docs/site/pages/rust-data.md), Linux drawings and macOS `store.rs`. Rebuild and relaunch after editing app Rust code, and [save fixed answers again](../../docs/site/pages/rust-data.md#save-the-answers). The schema still accepts replacement modes, but Exact 3 does not replace a running app's Rust crate. |
| `server` | `{ database }` | Server configuration for tests and verification. `database: false` declares a server that keeps no database. |
| `commands` | object | The app's own verbs for the `exact.mjs` app script that Exact 2 created, each a command as an argument list. Exact 3 does not ship `exact.mjs`, so nothing runs them. |
| `before_build` | argument list | A command that Exact 2's `exact.mjs` ran before each build to prepare files the repository does not hold, such as `["bun", "scripts/fetch.mjs"]`. Exact 3 does not ship `exact.mjs`, so nothing runs it. |
| `preload` | object | Named requests sent at process start, by hosts that support them: `url`, `method`, `headers`, `body`, `timeoutMs` and `when` (`start` or `foreground`). Strings may use `{secret:NAME}` for a `secret.keep` grant and `{env:NAME}` for a declared setting. |
| `event_streams` | object | Declared [server-sent event](../../web/DATA.md#follow-a-declared-stream), [NDJSON](../../web/DATA.md#read-a-json-value-from-each-line) or [WebSocket](docs/recipes/socket-ticket.md) streams, keyed by root resource name, each with an `on_event` handler and optional `on_open`, `on_end`, `idle_ms` and `reconnect`. Set `reconnect` to `true` to open a dropped connection again after a growing delay. The web, iOS, macOS, Android, Linux and Windows read all three. Other targets refuse the key. |
| `ndjson_posts` | object | One [Windows loopback POST](../../host/windows/README.md#stream-a-post-response) keyed by source name. Set `gate` and `when_body` to matching boolean state and request parameter names. Provide `on_open`, `on_record` and `idle_ms` (100 to 3,600,000). A true parameter requests ordered JSON lines. |
| `auth` | object | System browser sign-in. `{ "scope": ... }` names the scope. For [OAuth clients](#oauth-clients), set `kind` to `"oauth2-pkce"`. On the web, configure `auth.web` for a [cookie session](#web-cookie-sessions) or a [public browser client](../../docs/site/pages/sign-in.md#sign-in-from-a-static-site). |
| `forma` | path | The app's design: a `.forma` file relative to `app.json`. Default: `app.forma` beside `app.contract`, when there is one. |
| `frame_health` | `{ mode }` | [Count late UI updates on iOS](#count-late-ui-updates-on-ios) with `core`. Omit the setting or use `off` to leave the observer out. |
| `regions` | object | Linked region requests and their transport and artifact limits. |
| `brand` | `{ logo, wordmark }` | The app's logo and wordmark (`image`, `text`, `font` and `weight`). |
| `verify` | `{ accept }` | Findings of `verify`'s check that are the app's design, such as a brand palette's contrast, so the check accepts them. |
| `dev` | `{ rebuild }` | Rebuild preferences for `rust` and `typescript`, each `"save"` (default) or `"manual"`. |

### Count late UI updates on iOS

To measure a run without drawing a card over the app, include these settings in `app.json` and rebuild the standalone iOS app. Keep a higher minimum if your app already requires one.

```json
{
  "host": { "ios": { "minimumOS": "18.0" } },
  "frame_health": { "mode": "core" }
}
```

Use the direct profile and run `exact check ios`. The preview host, host packs, distribution profiles and apps with a collection cannot run the observer. Set `frame_health.mode` to `"off"` for those builds.

On a Mac with Xcode, the source CLI can build a development app with `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` for separate signing. For a release measurement, build the per-app device binary with `cargo run -p exact-apple-tool -- build device core --app /path/to/app.contract` from the repository and sign it for your phone.

1. Open the screen you want to measure. Tap with four fingers and choose **Clear**.
2. Exercise the app. Each window counts its own UIKit updates without requesting a refresh.
3. Tap with four fingers again. Counting pauses only while the report is open and resumes when it closes. **Copy Report** copies JSON. **Resume** closes the report without copying.

An update is late if its final Core Animation commit finishes past UIKit’s deadline. The `ui-update` report gives `updates`, `lateUpdates` and `observer_us` (total microseconds spent inside the counting callbacks). Input used to open the report can contribute updates. These counts cannot tell you when the GPU finished or when a frame reached the display.

### OAuth clients

In `auth`, set `issuer`, `authorizationEndpoint`, `tokenEndpoint`, `clientId`, `scopes`, `callback` and the name of the kept `secret`. See [Configure sign-in](../../docs/site/pages/sign-in.md#configure-sign-in).

On iOS, macOS and Linux, set `kind` to `"password"` to [sign in with a user name and password](../../docs/site/pages/sign-in.md#sign-in-with-a-password). It takes `issuer`, `tokenEndpoint`, `clientId`, `secret` and optional `scopes`. For a service that takes JSON, extra headers or other field names, add [`tokenRequest`](../../docs/site/pages/sign-in.md#match-the-services-token-request).

Public clients on iOS, macOS, Android and the web can also set `resource`, `authorizationParameters` and `userInfoEndpoint`. Android and public browser clients require `userInfoEndpoint`. A Linux account collection refuses `userInfoEndpoint`, `resource` and non-empty `authorizationParameters`.

- On the web, set `auth.web.kind` to `"oauth2-pkce"` to [request more resources from the same issuer](../../docs/site/pages/sign-in.md#request-two-resources-from-one-issuer). Each `auth.web.additionalClients` entry takes only a public `clientId`, an absolute `resource` URL and an API `origin`. Give every client a distinct origin, including the first client at `auth.web.origin`. Use HTTPS for both URLs. HTTP works on loopback.
- On iOS and macOS, to [sign in to two APIs](../../docs/site/pages/sign-in.md#sign-in-to-two-apis-on-apple-hosts), set `auth.userInfoEndpoint` and add exactly one `{ clientId, resource }` entry to `auth.apple.additionalClients`. Its `clientId` must differ from `auth.clientId`. The two resource URLs, `auth.resource` and the entry's `resource`, must use HTTPS and have different origins.

### Web cookie sessions

Set `auth.web.kind` to `"cookie-session"`, provide a valid `auth.issuer` and set `session`, `signIn` and `signOut` to paths on one account origin. It defaults to the page origin. To serve a static site with a separate backend, set `auth.web.origin` to an HTTPS origin without a path or query. HTTP works on loopback. Enable [credentialed CORS](../../docs/site/pages/sign-in.md#sign-in-on-the-web) for the site and use absolute URLs on the backend for private sources. Use an account operation such as `exactAccount()` in Contract. The manifest alone leaves API requests anonymous. The backend holds tokens and sets an `HttpOnly`, `Secure`, `SameSite=Lax` cookie.

Every backend must implement the following checks, including backends for pages without routes.

1. Mint a new login generation at each sign-in, even for the same subject. Encode at least 128 random bits as unpadded base64url. Keep the generation through token refresh. Signed out uses the literal `none`.
2. Return `Exact-Login: <generation>` and `Cache-Control: no-store` on the session GET. Its JSON body keeps three string fields. Set `state` to `signed-in` with a nonempty `subject`. Any other `state` counts as signed out and takes an empty `subject`. `error` may describe a failure. The session request carries no generation.
3. Before running any handler for a declared source on the account origin or either account POST, compare the request's `Exact-Login` with the generation derived from the cookie. If absent, malformed or different, return an empty `409` with `Exact-Login: changed` and `Cache-Control: no-store`. Reveal neither the login nor the subject. Perform no application read, write, upstream call or cookie change.
4. For every accepted request, return the generation derived from the incoming cookie in `Exact-Login`, even on an application conflict or a POST that changes the cookie. The browser cannot detect a backend that applies a mismatched write and falsely confirms it. See the [reference middleware](https://github.com/expo/exact/blob/main/web/tests/auth-cookie/login.mjs).

Exact reserves the header and sends it only to the account origin. The generation stays in memory and out of app code, storage, URLs, cross-tab messages and logs. Exclude this header from server logs too. A session answer without the generation blocks all source traffic. A source answer that does not confirm it cancels pending work, clears private answers and drafts, and triggers a session check. Queued writes fail with `login-changed`. A failed check or a repeated rejected generation leaves the account in `error`, and the console says what was missing. When a document opens under another subject, the other tabs clear their work at once. When it opens under the same subject, they read the session again and clear their work only if the generation changed. The page needs [Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) and reports `error` without them.

Use a live, whole document. The publisher refuses snapshots, embedding, fragments and `keep`. If it refuses split regions, [set `web_routes.client_shell` to `true`](../../web/REFERENCE.md#loading-client-routes). It refuses `event_streams`, whose answers cannot confirm the header, and a source that declares `Exact-Login` itself. This excludes WebSocket streams too. Routed account pages also refuse `persist` and `restore`.

## Hosts and release

Per-platform host settings, how people install the app and where its updates come from.

| Key | Value | What it does |
|---|---|---|
| `host` | object | Each platform's host settings under `web`, `ios`, `macos`, `android`, `linux`, `windows`, `tvos` and `watchos`. Use [`host.web.head`](#add-tags-to-every-page) for site-wide `meta`, `link`, `script` and `style` tags. Add exact origins to the policy with `host.web.csp`. Set `host.web.offline` to `true` for a site that [opens without a connection](../../web/REFERENCE.md#open-without-a-connection), or to `{ "except": [...] }` to leave large files out of the first download. `host.android.applicationId` and `host.ios.bundleId` select [store identifiers](#identity-and-install). `host.android` also takes `minSdkVersion`, `buildNumber` and [`appLinks`](#web-links-on-android). `host.ios` also takes `extendedVirtualAddressing` (request a larger virtual address space) and `increasedMemoryLimit` (request a higher memory limit). Set either or both to `true` for the iOS device app and enable the matching capabilities in its profile. Both default to `false` and have no effect on the Simulator or extensions. Other iOS settings include `buildNumber`, `deviceFamily`, `minimumOS`, `icon` (an Icon Composer project), `launchImage` (iOS builds do not draw it yet), `appClip`, `associatedDomains`, [`keychainGroups`](#share-keychain-items-on-ios), [`appGroups`](#share-files-between-ios-apps), [`mailClient`](#be-the-default-mail-app-on-ios), [`widgetBundle`](#your-own-widgetkit-extension), [`extensions`](#compiled-ios-extensions), `backgroundModes` (`"remote-notification"` with [the push grant](../../modules/PACKAGES.md#register-for-push) or `"audio"` for [playback in the background](../../modules/AUTHORING.md#continue-audio-playback-on-ios); [`background_tasks`](#background-tasks-on-ios) and grants add the other modes), `urlSchemes`, `localNetworking` (the local network usage text; setting it also defaults `appTransportSecurity.allowsLocalNetworking` to `true`) and `appTransportSecurity` (`allowsLocalNetworking` permits plain HTTP to local hosts, `allowsArbitraryLoadsInWebContent` exempts only web views from App Transport Security, and `allowsArbitraryLoads` exempts the whole app and takes precedence over both. `exact:http` has [its own rule](../../docs/site/pages/typescript.md#talk-to-a-device-on-the-local-network) and needs neither); `host.ios.infoPlist` takes [literal keys that a native SDK asks for](../../docs/site/pages/platforms/ios.md#set-a-key-that-an-sdk-asks-for), and raw `host.ios.entitlements` and `host.macos.entitlements` are refused (use typed fields and grants). `host.macos` takes [`widgetBundle`](#your-own-widgetkit-extension), [`appGroups`](#share-files-between-ios-apps), `resources`, `infoPlist` and `appTransportSecurity` (as on iOS), `minimumOS`, [`activationPolicy`](../../docs/site/pages/platforms/macos.md#choose-when-the-app-is-in-the-dock) (`regular`, `accessory` or `automatic`), `window`, `urlSchemes`, `store`, `storeSources`, `mcpRelay`, `mcpHttp`, `workspace`, `document`, `prewarmReader`, `workerEngine` and `keyboardNavigation`. Set `keyboardNavigation` to `true` to include buttons and form controls in the Tab order and let Tab leave a text area. Set `mcpRelay` to `true` alongside `store` to bundle `Contents/Helpers/exact-mcp`, which connects a local stdio MCP client to the app while it is open. The setting adds nothing else to the app. For the helper to connect, `store.rs` must open `LocalMcp` and decide whether to accept each client. `store.rs` reaches `LocalMcp` through the library named in `rust.module.package`, which must depend on `exact-agent-mcp` and export `LocalMcp` or a wrapper for it. An app with such a library builds only without a host pack. Set `mcpHttp` to a URL such as `"http://localhost:7391/mcp"` alongside `store` to let `store.rs` [serve local MCP clients over HTTP](../../docs/site/pages/agents.md#serve-an-open-mac-app-over-http) with `LocalMcpHttp`, reached through the same kind of library. Every other host refuses `mcpHttp`. `host.windows` takes `window` ([sizes](../../docs/site/pages/platforms/windows.md#set-the-window) or `"kind": "overlay"` to [cover every display](../../docs/site/pages/platforms/windows.md#cover-every-display), and [`keepRunning`](../../docs/site/pages/platforms/windows.md#keep-running-without-a-window) with either) and `local` ([sample rows](../../docs/site/pages/platforms/windows.md#data)), and `windows`, `linux` and `android` accept `painter`. |
| `install` | object | How people install the app, under `web`, `ios` and `macos`: `methods` (each a `kind`, such as `browser`, `testflight`, `app-store`, `download` or `terminal`, and a `url`), an optional `recommended` method and further `urls`. |
| `deploy` | object | Where the app's updates come from and how they apply: `channel`, `channels`, `signing` (`keys`, `key`), `activate` (`next-launch`, `app-decides` or `immediate`) and per-platform `store`. It is policy, never identity. |
| `toolchain` | content hash | Written by the toolchain: the web toolchain archive the app is pinned to. |
| `toolchainRelease` | object | Written by the updater with the pin: the accepted signed toolchain release. |
| `toolchainVerifiedRelease` | object | Written by `exact update --check`: a newer signed release it verified, removed when the update is applied. |
| `toolchainTrustMigrated` | boolean | Set by trust enrollment and by an update verified through the app's trust state. |

Do not edit the four `toolchain` keys by hand.

### Updates with new expressions

Set `"updates": { "expressions": "any" }` under `host.ios` or `host.macos` to let signed updates use expressions that the release does not. It makes the executable larger. See [Let updates use new expressions](../../toolchain/guides/app.md#let-updates-use-new-expressions) for the sizes and for what still needs a new binary.

### Share files between iOS apps

An [App Group](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.application-groups) gives the apps of one team a container that each of them can read and write. Name the same group in each app’s `app.json`.

```json
{
  "host": {
    "ios": { "appGroups": ["group.org.example.shared"] }
  }
}
```

Write the group’s full identifier. In your Apple developer account, [register the group](https://developer.apple.com/help/account/identifiers/register-an-app-group/), assign it to the App ID of each app and regenerate the provisioning profiles. The app’s share and widget extensions join the group too, so assign it to their App IDs. The Watch app does not join. A signed build stops if a profile lacks a group that its bundle requests.

Before you request profiles, run `exact check ios --sdk device --json` or `exact build ios --sdk device --unsigned --plan --json`. Both list the App Groups Exact requests under `result.app_groups`, keyed by bundle identifier. For example, an app with `"appGroups": ["group.example.editor"]`, its own WidgetKit bundle and a [compiled keyboard](#compiled-ios-extensions) can report this map.

```json
{
  "org.example.editor": ["group.example.editor"],
  "org.example.editor.widgets": ["group.example.editor"],
  "org.example.editor.keyboard": []
}
```

The empty list means Exact requests no groups for the keyboard. A widget declared under `widgets` also gets the group that carries saved widget values. The report omits the countdown extension that `local/alarms` adds to device builds. That extension requests no App Groups.

To share files from Contract or TypeScript, add `"grants": ["group:group.org.example.shared/"]` and run `exact module install group-storage` in each app. The [installed provider](../../modules/AUTHORING.md#share-files-between-ios-apps) replaces each file atomically. Both apps read the last complete value.

On macOS, set `host.macos.appGroups`. The app requests `com.apple.security.application-groups` for the listed identifiers. Choose the [Mac identifier](https://developer.apple.com/documentation/xcode/accessing-app-group-containers) before installing the module.

- To use the same identifier as on iOS, keep `group.org.example.shared`. Each Mac app needs its own profile authorizing that group, even outside the Mac App Store. Run `exact build macos --release --profile direct --sign-identity "$IDENTITY" --provisioning-profile <path>`. Exact checks that the profile allows the group and includes the signing certificate, embeds the profile and signs the app. For direct distribution use a Developer ID provisioning profile and a Developer ID Application identity.
  - To sign an app that uses a `group.` identifier externally, run `exact build macos --release --unsigned`. Embed the profile in `Contents/embedded.provisionprofile` and sign the app with the emitted entitlement plist.
  - An app that uses a `group.` identifier and sets `host.macos.widgetBundle` needs external signing, because the widget needs its own profile. See [Your own WidgetKit extension](#your-own-widgetkit-extension) for the signing order.
- For Mac apps on one team without a profile, replace `ABC1234567` below with your Team ID. Outside the store, run `exact build macos --release --sign-identity "$IDENTITY"` with that team's Developer ID Application identity. The Mac verifies the prefix against the signature. An ad hoc signature has no team.

```json
{
  "host": { "macos": { "appGroups": ["ABC1234567.org.example.shared"] } },
  "grants": ["group:ABC1234567.org.example.shared/"]
}
```

`exact dev ios` runs an app with `appGroups` if the app uses a Swift or Rust provider, including one from a standard package. For an app without one, `exact dev ios` [links the whole app](../../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout) if you installed the CLI from an Exact checkout. An app with a collection, or one that draws a canvas and sends requests, still stops with `dev.refused`.

With an installed toolchain, run `exact build ios --sdk simulator` on macOS with Xcode even if the app uses no provider. That build refuses an app that also uses `audio`, `video` or another feature the module SDK lacks. For those, use a CLI installed from an Exact checkout, where the same command without `--host-pack` [links the whole app](../../docs/site/pages/platforms/ios.md#build-the-app).

### Be the default mail app on iOS

Set `host.ios.mailClient` to `true` to let a person choose the app as their default mail app, and handle the `mailto` scheme:

```json
{
  "protocol_handlers": [{ "protocol": "mailto", "url": "/compose?to=%s" }],
  "host": {
    "ios": { "mailClient": true }
  }
}
```

The route receives the whole address, such as `mailto:ada@example.org?subject=Hello`. `exact check` requires a `mailto` registration in every build. Leave `distribution_only` off the handler. If the app handles incoming URLs itself, it can list `"mailto"` in `host.ios.urlSchemes` instead.

The app requests `com.apple.developer.mail-client`. [Apple grants this entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.mail-client) to an account that [asks for it](https://developer.apple.com/contact/request/default-mail-client). A signed build stops when the profile lacks it. On the Simulator, `mailClient` needs the same kind of build as [`appGroups`](#share-files-between-ios-apps).

### Languages of an Apple app

An iOS or macOS bundle declares the languages of its [string tables](../../docs/site/pages/contract.md#translated-text), the base first. An app without tables declares its `lang`. The system then writes its own texts in the app, such as the name of the Back button, in a declared language, and it can offer the languages in the app's settings. An iOS app with neither declares none, and those texts stay in English.

If the app's text comes from somewhere else, such as a server, list the languages yourself. The list replaces the derived one, and the first language is the one the app falls back to:

```json
{
  "host": {
    "ios": { "infoPlist": { "CFBundleLocalizations": ["en", "ja"] } },
    "macos": { "infoPlist": { "CFBundleLocalizations": ["en", "ja"] } }
  }
}
```

Run `exact check ios` or `exact check macos` to check the language tags. Rebuild the app for the system to offer a new language. Adding a string table in an over-the-air update leaves the installed bundle’s `Info.plist` unchanged.

### Share Keychain items on iOS

To share a sign-in item between two apps on the same team, add the same group to each app’s `app.json`.

```json
{
  "host": {
    "ios": { "keychainGroups": ["org.example.signin"] }
  }
}
```

To share only the items you select, choose a group name distinct from each bundle ID. Use the same syntax as `host.ios.bundleId`. Leave out the App ID prefix. Use provisioning profiles with the same App ID prefix that allow every requested group. Rebuild and sign both apps and their extensions. For the Simulator with an installed toolchain, run `exact build ios --sdk simulator` on macOS with Xcode. That build refuses an app that also uses `audio`, `video` or another feature the module SDK lacks. For those, use a CLI installed from an Exact checkout, where the same command without `--host-pack` [links the whole app](../../docs/site/pages/platforms/ios.md#build-the-app).

If the app uses a Swift or Rust provider, including one from a standard package, `exact dev ios` works too. For an app without one, `exact dev ios` [links the whole app](../../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout) if you installed the CLI from an Exact checkout. An app with a collection, or one that draws a canvas and sends requests, still stops with `dev.refused`.

Exact puts each bundle’s own group first, followed by the other groups in the order you list them. Each name appears once. An empty list adds nothing. Listing the app’s bundle ID explicitly gives its share and widget extensions access to the app’s default group, including existing items.

In both apps’ Swift providers, set [`kSecAttrAccessGroup`](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps) on the item and on queries for it. Use the full group, such as `ABC1234567.org.example.signin` on a device or `org.example.signin` in the Simulator. A write without a group still uses the bundle’s default. Declaring a new group does not move existing items or transfer Exact’s built-in account session.

### macOS bundle files

Each entry in `host.macos.resources` has a `to` path relative to `Contents` and one source. Use `from` for a path relative to the app directory. Use `Resources/<path>` for files or directories. A signed direct release also accepts one self-contained arm64 macOS executable, for example `{"from":"speech","to":"Helpers/speech"}`. To build the helper from a binary target of `rust.module.package`, use `{"bin":"companion","to":"Helpers/mcp"}` instead. This form works in development and signed direct releases from a source checkout. Omit `--host-pack` and `--export-host-pack`. The app or an external client starts the helper.

The package must also have a Rust library target (`lib` or `rlib`), even when the store is off. For the helper, `exact build macos --plan` checks the manifest and build options. Both `exact check macos` and the build use Cargo metadata to check the target name.

### macOS document type

A Mac build treats every nonempty `file_handlers` list as a Finder registration, even
when the app also ships on the web. Run `exact check macos` to check a shared manifest.
The Mac requires a standalone build, `navigate-new`, a document read grant and one
of the type pairs below. Omit `file_handlers` from the Mac build if only the web app
opens those types.

For a Mac reader, declare `read "/read" Reader` in `routes` and add these keys to
`app.json`. Listing `macos` under `host` includes it in `exact check` without a target.

```json
{
  "host": {"macos": {}},
  "file_handlers": [{"action": "/read", "accept": {"application/epub+zip": [".epub"]}}],
  "launch_handler": {"client_mode": "navigate-new"},
  "grants": ["fs.read doc:/"]
}
```

Each action must be a local route path without a query or fragment. A Mac viewer can also
register `application/pdf` with `.pdf`, `text/plain` with `.txt` and `text/markdown` with `.md`.
A workspace already edits plain text and Markdown. Give each type one handler.

In a standalone Mac app, opening two matching files from Finder opens two windows
at the action route, even when the app starts with that selection. Finder can list
the app under Open With. To use a double-click, choose it as the default viewer.
The route gets no file path. Without a Swift call that reads the file, the app
opens the route after checking that the file is readable. A Swift provider can
read a private snapshot for its window. Closing the window releases that
snapshot and leaves the originals alone. The window title is the file name until
the page sets one with `head title`.

In a Swift module with `requires fs.read`, a call can use
`try await self.context.readLaunchFile(context, offset: 0, count: 4096)`.
The result is `Data?`. A window without a launch file gets `nil`. Each read returns up to
1 MiB, with empty data at the end of the snapshot. The document grant gives no access
to picked files under `app:/tmp`.

`host.macos.document` declares a package type or an array of package types that the app's Swift modules save. Each type needs all three keys. No two entries can share a type identifier or extension, even with different capitalization.

- `name` is the kind that Finder shows, such as `"Lesson"`.
- `type` is a reverse-DNS name that your app owns, such as `"org.example.lesson.document"`.
- `extension` is the file extension without a dot.

Admission refuses the setting in an app without a Swift module. See [how to save a package](../../docs/site/pages/platforms/macos.md#save-a-package-from-a-swift-document-writer).

### macOS window size

All four dimensions in `host.macos.window` measure the content area in points. A standard title bar takes additional space above it.

- `width` and `height` set the main window's opening size. They default to 900 by 640.
- `minWidth` and `minHeight` set the minimum size for the main window. They default to 320 by 240. A window opened by name, including Settings, uses the same values unless its entry in `named` sets its own `minWidth` or `minHeight`.

Each dimension must be positive. The minimum width and height cannot exceed the corresponding opening dimensions.

To give Settings its own content size, add this object under `host.macos.window` and open it with `link href="/settings" target="settings"`.

```json
{
  "named": {
    "settings": { "width": 540, "height": 560, "minWidth": 540, "minHeight": 520 }
  }
}
```

Set the main window's dimensions directly on `host.macos.window`. Each entry in `named` inherits any dimensions you omit. Exact refuses `named.main`. The minimum must fit the opening size after inheritance. Opening a live window keeps its current size. A saved frame takes precedence over the opening size, subject to the minimum.

When you reopen a [named window](../../docs/site/pages/windows.md#window-size-and-relaunch), including Settings, Exact restores its position and size from when the window closed or the app quit. The minimum dimensions still apply. Exact skips saving a window in full screen, a window in a tab group or one that closes before its first page appears. It ignores a saved frame that lies entirely outside the visible area of every connected display.

Exact saves the main window's frame only with `host.macos.workspace`. It saves no frame for an unnamed window.

Separately, macOS can [reopen windows at their last position and size](../../docs/site/pages/platforms/macos.md#what-a-relaunch-opens) in a standalone app with [`restore` state](../../docs/site/pages/data.md#keep-a-value-with-its-window) and without Exact's sign-in. This applies to the main window and any unnamed windows. A local `collection` has only the main window.

### macOS window appearance

For an edge-to-edge picture, set `trafficLights` to `false` in `host.macos.window`. The window keeps its menu bar, resize edges and keyboard shortcuts. Set `app-region="drag"` on a strip so the person can move it. Put the strip in every window view, outside any conditional that could leave the window without one. Hiding the buttons also hides the title, so `hiddenTitle: true` adds nothing. The window buttons are visible by default.

If the app draws its own title bar, set `hiddenTitle` to `true` in `host.macos.window`. The main window and named windows open with the title hidden. An empty toolbar reserves space for the window buttons. Set `compactToolbar` to `true` for the compact style. Neither option changes the requested content size. [`app-region="drag"`](../../docs/site/pages/windows.md#move-a-small-window-by-its-empty-space) lets a person move a window by the empty space below its title bar too.

For a `fullscreen` route that draws its own controls, set `navigationBar="none"` on the page’s outer element. In that window the empty toolbar goes away. The window buttons stay visible. With `viewport-fit="cover"`, use `env(safe-area-inset-top)` to keep controls below them. Back restores the previous toolbar and inset.

To match the page before the first scene appears, set `background` in the same object. Supply both colors in `#rrggbb` form, for example `"background": {"light": "#f8fafc", "dark": "#0f172a"}`. The color follows the window's appearance. Omit `background` for the system window color.

## Static web build

Switches for `exact --static-web build`. See the [web reference](../../web/REFERENCE.md) for the build itself.

| Key | Value | What it does |
|---|---|---|
| `web` | `{ url_states, snapshots }` | The finite URL states a static build publishes and their snapshots; see [URL snapshots](../../web/REFERENCE.md#url-snapshots). |
| `web_host` | `patterns` or `exact-path` | Whether the host that serves the build routes by pattern (`patterns`, default) or only by exact path (`exact-path`). A single client shell needs `patterns`. |
| `web_routes` | object | `client_shell` publishes one document for all routes, none of which can use `render=build`. With it, set `transition` to `"fade"` to [cross-fade every page change](../../web/REFERENCE.md#fade-between-pages-in-one-document). In a web app with one stack, `"slide"` [slides between visits](../../web/REFERENCE.md#slide-between-pages-in-one-document). Other hosts ignore `transition`. For another site on this origin, list non-root prefixes in `external_paths` and individual paths in `external_exact`. Matching root-relative links use browser navigation and stay out of static publication. See [paths another site serves](#paths-another-site-serves). With `reserved_literals`, the literals of a table without typed parameters and redirects can have characters other than lowercase ASCII letters, digits and `-` on the web. [Overlapping routes](../../web/REFERENCE.md#overlapping-routes) need no option. `preserve_query_order` keeps query keys in order. `numbered_queries` lists keys that also accept a suffix such as `-1`. `separate` names routes that must load on their own; see [routes that load separately](#routes-that-load-separately). Set `report_visible_visits` to true to let the browser [report each visible pane](../../web/INTERACTIONS.md#find-the-width-of-a-visible-pane) through `exact.navigation`. Leave it off when the linked module supplies that record. |
| `web_entries` | list of paths | Paths to pre-render beyond `/`. |
| `web_closure_limit` | integer from 1 to 4096 | The most URLs the build pre-renders as cold documents. Default: 512. |
| `web_drawers` | object | Canvas 2D drawers by name, each `{ wasm, memory_pages }`: a WebAssembly file inside the app and its fixed memory, 1 to 65536 pages. |
| `web_image_templates` | map of names to paths | Sized SVG and PNG files under `assets/` for images that take a tint. See [local images](../../web/ELEMENTS-AND-STYLES.md#text-dates-images-and-lists). |
| `web_live_markdown` | boolean | Render changing Markdown documents and keyed resource rows with the shared Rust reader. |
| `web_mounted_references` | boolean | Resolve dynamic ID references against unique targets in the mounted app. |
| `web_previews` | `{ origin }` or `{ origins }` | The fixed origins of [sandboxed web previews](../../web/INTERACTIONS.md#preview-another-app). `"data:"` stands for `data:text/html` documents that a bound `src` holds, and `"'self'"` for paths from the site root, such as `/embed/card`. |
| `web_settings` | `{ namespace, version, slots }` | Root settings to import, share with another app on the origin or restart with a new `version`. `namespace` defaults to `app.id`. |
| `web_shortcuts` | `{ in_editors, repeat, when_hidden }` | Activate visible buttons and links in the current document or modal. A text field keeps the keys that type or edit. List an `aria-keyshortcuts` chord in `in_editors` to take one of them, and in `repeat` for held keys. In both lists, `"Mod+K"` means Command+K on Apple devices and Control+K elsewhere. `when_hidden` names buttons whose shortcuts work while hidden. |
| `web_source_worker` | worker name | A worker in `modules/web` that a live Markdown reader with app sources runs in. |
| `web_styled_markdown` | boolean | Draw inserted Markdown fields as styled text with source offsets and local undo. |
| `web_tooltips` | object | How manual tooltips and [`interestfor` hints](../../web/INTERACTIONS.md#show-a-tooltip) show on the web: `placement` (`above` or `below`), delays, `viewport_inset` and dismissal. macOS, Linux and Windows use only `hover_delay_ms` and `focus_delay_ms`, and only for `interestfor` hints. |
| `web_viewport_fit` | `auto`, `contain` or `cover` | Set the standalone document’s fit. Required when the root’s fit reads state or a resource. All fixed fits must agree. |
| `web_worlds` | object | Built game directories inside the app, by Contract canvas surface name. |

### Add tags to every page

Use `host.web.head` in `app.json` for tags shared by all web pages, including the 404 page. Exact writes its own tags first, then yours in array order. Each entry holds one `meta`, `link`, `script` or `style`. Write a string for an attribute value or `true` for a bare attribute such as `async`.

```json
{
  "app": {"id": "com.example.site", "name": "Acme"},
  "host": {
    "web": {
      "head": [
        {"meta": {"name": "google-site-verification", "content": "abc"}},
        {"link": {"rel": "alternate", "type": "application/rss+xml", "href": "/feed.xml"}},
        {"link": {"rel": "preconnect", "href": "https://stats.example.com"}},
        {"script": {"src": "https://stats.example.com/s.js", "async": true, "data-site": "7"}},
        {"script": {"type": "application/ld+json", "text": {"@context": "https://schema.org", "@type": "Organization", "name": "Acme"}}},
        {"script": {"type": "importmap", "text": {"imports": {}}}}
      ],
      "csp": {
        "connect-src": ["https://stats.example.com"],
        "img-src": ["https://stats.example.com"]
      }
    }
  }
}
```

Serve the feed at `/feed.xml` separately. Use an absolute HTTP or HTTPS URL for a remote script or stylesheet. Exact fingerprints local files such as `assets/setup.js` and `assets/site.css`. Put one import map before all module scripts. Use `imports` and `scopes` for site modules. Exact supplies module integrity and reserves names starting with `regions/` for page navigation. On split pages the build combines both sets of imports in the same tag.

Write inline JavaScript or CSS as a `text` string. Avoid `<!--` and `</script` in strings and `</style` in CSS. For JSON-LD or an import map, pass the object directly. Exact writes each `<` as `\u003C` so a value containing `</script>` survives the HTML parser.

The [publication server](../../web/AUTHORING.md#serve-and-deploy) sends the policy the build records. Exact adds remote script origins from `host.web.head` and hashes inline scripts and import maps. Linking a stylesheet leaves styles unrestricted, and JSON-LD needs no hash.

Use `host.web.csp` to list exact origins (scheme, host and optional port, with no paths or wildcards) for `script-src`, `connect-src` or `img-src`. The web build does not accept `style-src`. Entries in `script-src` add to Exact's sources. The policy omits `connect-src` and `img-src` until you list an origin for them. Once you do, that directive allows only `'self'` (plus `data:` for `img-src`) and the listed origins, so include every remote origin the app uses. Exact adds the `net.websocket` origins that `app.ts` grants in an app with [`dataActor`](#data-build-and-run). A second policy in `meta http-equiv` could only narrow the first, so Exact refuses it.

For server-driven screens, `host.web.head` takes metadata, discovery links and scripts from `assets/` files. Remove inline and remote scripts, JSON-LD, import maps, styles, stylesheet links and `host.web.csp`. These screens use a separate policy.

### Routes that load separately

List a route in `separate` to keep its view out of the pages that do not show it. Its code is fetched when a visit first opens the route.

```json
{
  "web_routes": {
    "separate": ["admin"]
  }
}
```

Use route names from `routes`. Draw each listed route's whole view inside one test of its own, such as `if top(nav).name == "admin"`. A view in an `else` stays in every page.

The release build fails with `web.route-not-separate` if another page still carries the view, and says why. `route_loading` in the build's `--json` result reports every route with a published page, listed or not. For a client shell, the report lists the routes whose views load on first use, or in `blocked_by` every reason that the build kept one script. Development builds and `exact check web` check the names only.

In a small app, the build may split only because you listed a route. If that route's code then fails to load, the browser opens the route as a new page and unsaved state is lost.

In a small app with route guards, listing a route moves each page's script into files, so the first press on a page can wait for them. If a press cannot load a listed route's code, the page stays as it is and the next press tries again.

### Paths another site serves

When several sites share an origin, list the paths that another site serves. Send those requests to that site before this app's fallback. The browser loads a matching link as a document and keeps its query and fragment. The publisher leaves these links out of static publication and prefetch. The [website guide](../../web/AUTHORING.md) shows which links match.

```json
{
  "web_routes": {
    "external_paths": ["/docs"],
    "external_exact": ["/", "/de", "/domain-extensions/statistics"]
  }
}
```

- `external_paths` lists prefixes. `/docs` matches `/docs` and `/docs/intro` but not `/docstore`. A prefix cannot be `/`.
- `external_exact` lists individual paths. `/de` matches `/de?from=app#top` but neither `/de/` nor `/de/whois-lookup`.

Write each entry with one leading slash, no query or fragment and no trailing slash except in `/` itself. Use nonempty segments of ASCII letters, digits and `-._~`, excluding `.` and `..`. Exact compares paths as written, case-sensitively. It refuses a repeated entry, a prefix inside another prefix and an exact path under a listed prefix.

Beside this app's routes and redirects, `exact check web` and the web build refuse an entry if and only if the static host answers a path the entry claims. An exact entry claims its own path. A prefix claims every path at or under it. Published files are the one exception, described last.

- **Routes.** A literal route serves its own path. List `/` only if this app does not serve the root. A capture serves every value unless the route lists its pages. With `pages=["com", "org"]`, `/domain-extensions/:tld` leaves `/domain-extensions/statistics` to the other site, as an exact path or as a prefix. Listing `statistics` there, or removing the page list, makes the entry a conflict.
- **Redirects.** The host resolves `.` and `..` segments and drops a fragment before matching. `redirect "/old/../de" -> lookup` therefore answers `/de` and conflicts with the exact path `/de` and with the prefix `/de`. The host answers a redirect without a capture only at that path as spelled, so `redirect "/d%65" -> lookup` answers `/d%65` and leaves `/de` free. In a redirect with a capture, the host decodes each literal segment, so `/d%65/:id` answers `/de/one`.
- **Published files.** An entry cannot name a published file, a directory that holds a published `index.html`, or a path the publisher reserves, such as `/assets` and `/routes.json`. An exact entry is compared with file names in any letter case, because the files of both sites may share a case-insensitive filesystem. `/de` therefore conflicts with a route `/DE`, although the host serves that route only at `/DE`.
