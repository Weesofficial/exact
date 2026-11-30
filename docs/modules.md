# Standard modules

Exact's standard modules are prebuilt packages for platform features such as
in-app purchases, notifications, and the camera. Each one is in the checkout's
`packages/` folder and is named `@exact/<module>`. To add one, give your agent
the prompt, or run `bun exact.mjs add` in the app's folder:

<!-- tabs -->
<!-- tab: Agent prompt -->

```prompt Add a standard module
Add the Exact standard module that this app needs. The list of modules is https://github.com/expo/exact/blob/main/docs/modules.md, and the Exact checkout has the same page at docs/modules.md.

1. If this folder is not an Exact app (it has no exact.mjs and app.contract), stop and tell me.
2. Pick the module for the feature I asked for. If no module fits, or I did not name a feature, ask me.
3. Run `bun exact.mjs add <module>` in the app's folder.
4. Import what you use, as the command says. If it prints a grant, add the grant to app.ts.
5. Tell me which module you added and what the command printed.
```

<!-- tab: Terminal -->

```sh
bun exact.mjs add purchases
```

<!-- /tabs -->

`bun exact.mjs add` adds the module to the app's `package.json` as a path into the
checkout and installs it, so the module never differs from the Exact that the
app compiles against. Then import what you use: `use … from "@exact/purchases"`
in `app.contract`, or `import` in `app.ts`. When a module needs the person's
permission, the command also prints the grant to add to `app.ts`. The
[permissions recipe](recipes/permissions.md) shows that flow.

Many modules use the names of the matching web API. For example,
`@exact/geolocation` has the Geolocation API's `getCurrentPosition`, and
`@exact/purchases` follows the Digital Goods API. A module name links to its
recipe when one exists.

## Sign-in and security

| Module | What it does |
| --- | --- |
| [`@exact/oauth`](recipes/oauth.md) | OAuth 2.0 and OpenID Connect sign-in from data code: authorization code with PKCE, token refresh, an authorized `fetch`, and sign-out. |
| [`@exact/sign-in`](recipes/sign-in.md) | Sign in with Apple and Google in the provider's sheet or popup, with an ID token for the app's server. |
| `@exact/passkeys` | Passkeys: register, sign in, and tell the credential manager what the server knows. |
| `@exact/local-auth` | A check of the person in front of the device, and secrets that only a person present can read. |
| `@exact/attestation` | A proof for the app's server that a request comes from a genuine build on a genuine device (App Attest and Play Integrity). |
| `@exact/age-range` | The person's age range, as the app stores provide it (Declared Age Range and Play Age Signals). |
| `@exact/tracking-consent` | Apple's App Tracking Transparency prompt, on iOS and tvOS. |

## Payments and the app stores

| Module | What it does |
| --- | --- |
| [`@exact/purchases`](recipes/purchases.md) | In-app purchases and subscriptions through the App Store or Google Play. |
| `@exact/payments` | Payment for physical goods and services with Apple Pay or Google Pay. |
| `@exact/store-review` | The store's own rating prompt. |
| [`@exact/store-update`](recipes/store-update.md) | Whether the store has a newer binary of the app, its store page, and Google Play's in-app update flows. |

## Notifications and background work

| Module | What it does |
| --- | --- |
| `@exact/notifications` | Local notifications, their clicks, the app badge, and the permission. |
| `@exact/push` | Push messages from the app's own server, including Expo push token exchange. |
| `@exact/alarms` | An alert at a time or after a countdown that rings through silent mode and Focus. |
| `@exact/calls` | Voice and video calls in the system's call interface: CallKit on iOS, Core-Telecom on Android, and Media Session on the web. |
| [`@exact/background`](recipes/background-work.md) | Work the platform runs while the app is not on screen. |
| [`@exact/background-transfer`](recipes/background-transfers.md) | Uploads and downloads that the system finishes after the app leaves the screen. |

## Location and maps

| Module | What it does |
| --- | --- |
| [`@exact/geolocation`](recipes/permissions.md) | Where the device is. |
| `@exact/geocoding` | Places for an address or a coordinate, from the platform's geocoder. |
| `@exact/geofencing` | Regions the platform watches while the app is closed, with an event when the device enters or leaves one. |
| `@exact/maps` | The `exact-map` view: MapKit on Apple, the Maps SDK on Android, and the app's raster tiles on the web. |

## Camera, media, and speech

| Module | What it does |
| --- | --- |
| `@exact/camera` | A viewfinder and photo capture, and a photo or video from the system camera. |
| `@exact/media-capture` | Camera and microphone streams (`getUserMedia`), which the camera and recording modules share. |
| `@exact/recording` | Camera and microphone streams recorded to files, and audio levels. |
| `@exact/photos` | The person's photo library: read photos and add new ones. |
| `@exact/speech-recognition` | Speech to text from the microphone, a stream, or a file. |
| `@exact/speech-synthesis` | Text spoken aloud. |

## On-device recognition and models

| Module | What it does |
| --- | --- |
| `@exact/barcode-detection` | Barcodes and QR codes in a still image, or live in a camera stream the app shows. |
| `@exact/face-detection` | Faces in a still image. |
| `@exact/text-detection` | Text in a still image. |
| `@exact/translation` | Translation and language detection on the device. |
| `@exact/language-model` | The device's own language model. |

## Sensors and device state

| Module | What it does |
| --- | --- |
| [`@exact/device`](recipes/device.md) | The battery, the network type, data saving, and the power state, as live values. |
| `@exact/motion` | Acceleration, rotation, the magnetic field, and orientation. |
| `@exact/altimeter` | Air pressure, and the change in height since reading began. |
| `@exact/pedometer` | The steps the device counted since a given time. |
| `@exact/health` | Steps, distance, active energy, and workouts from the platform's health store. |
| [`@exact/nfc`](recipes/nfc.md) | Read and write NFC tags. |

## The person's data and sharing

| Module | What it does |
| --- | --- |
| `@exact/contacts` | The person's contacts, from the system's picker or the address book. |
| `@exact/calendar` | The person's calendars: add an event in the system's editor, or read and write events. |
| `@exact/compose` | The system's mail and message composers, filled in for the person to send. |
| `@exact/clipboard` | The clipboard: read text and images, and write an image with its text. |

## The Home Screen and system search

| Module | What it does |
| --- | --- |
| [`@exact/app-icon`](recipes/alternate-app-icons.md) | The app's icon, chosen from the alternate icons the app ships. |
| `@exact/quick-actions` | The menu on the app's icon. |
| `@exact/search-index` | The app's content in the system's search. |

## Desktop

| Module | What it does |
| --- | --- |
| `@exact/dock` | Ask for the person's attention from the Dock or the taskbar. |
| `@exact/login-item` | Open the app when the person logs in. |
| `@exact/global-shortcuts` | A key combination that reaches the app while another app is in front. |
| [`@exact/window-management`](recipes/displays.md) | The displays, and where the pointer is. |
| [`@exact/screen-capture`](recipes/screen-capture.md) | Still images of a display, a region, or a window. |
| `@exact/child-process` | Programs that a desktop app's data code starts. |

## Connected devices

| Module | What it does |
| --- | --- |
| [`@exact/usb`](recipes/usb-hid-serial.md) | USB devices and their transfers. |
| [`@exact/hid`](recipes/usb-hid-serial.md) | HID devices and their reports. |
| [`@exact/serial`](recipes/usb-hid-serial.md) | Serial ports: line settings, signals, and the bytes in and out. |
| `@exact/gamepad` | Connected game controllers, their button labels, rumble, and light. |
| [`@exact/local-network`](recipes/local-network.md) | Services on the local network, found by DNS-SD. |

## Web pages

| Module | What it does |
| --- | --- |
| [`@exact/in-app-browser`](recipes/in-app-browser.md) | A web page over the app with the platform's browser controls, or in the browser beside it. |
| `@exact/browser` | Clear the data of a partitioned `iframe`. |
| [`@exact/browser-automation`](recipes/wait-for-a-frame-click.md) | Scripts, input, and dialogs in a partitioned `iframe`'s page. |

## Data and graphics

| Module | What it does |
| --- | --- |
| [`@exact/convex`](recipes/convex.md) | Convex from data code: live queries, mutations, and actions over one socket. |
| [`@exact/model-viewer`](recipes/model-viewer.md) | A glTF model on a canvas, with camera controls, preset views, and labels. |
| [`@exact/shader`](recipes/gpu-shader.md) | A canvas that a WGSL fragment shader draws. |
