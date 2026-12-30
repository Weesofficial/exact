<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Built-in features

Contract reads some device and app facts and runs some platform commands
without a package. Read a fact with a resource. Run a command as a
statement in an action. For other device features, use a [standard
package](PACKAGES.md) or [build an app-owned module](AUTHORING.md).

## Where built-ins run

`exact check` with a target reports each built-in that the target does not
support. "Accepted" means that `exact check` passes, but the target does
nothing.

| Built-in | Web | iOS | Android | macOS | Linux | Windows |
|---|---|---|---|---|---|---|
| `exactTime`, `exactViewport`, `exactPage` | Yes | Yes | Yes | Yes | Yes | Yes |
| `exactDelivery` | Build fields | Yes | Build fields | Build fields | Yes | No |
| [`exactFrames`](#count-late-screen-updates) | 0 | Yes (0 before iOS 18) | Yes (0 before Android 12) | 0 | 0 (not in a game) | 0 |
| `canOpenURL` | No | Standalone only | No | Standalone only | No | No |
| `openURL` | Yes | Yes | Standalone only | Yes | [Not with every window](../docs/site/pages/platforms/linux.md#show-a-page-in-an-iframe) | Yes |
| `share` | Yes | Yes | Standalone only | Yes | No | No |
| [`showFile`](#show-a-file) | With an app module | Standalone UIKit | Standalone only | Standalone only | No | From a press |
| `copyText` | Yes | Not with a canvas drawn in Rust | Yes | Not with a `collection` | [Not with every window](#copy-text) | Yes |
| [`copyImage`](#copy-a-picture) | No | Not with a `collection` or a canvas drawn in Rust | No | Not with a `collection` | No | No |
| `openWindow` | Yes | Yes | Yes | Yes | Yes | No |
| `saveFile` | With an app module | No | No | Text only | No | Text only |
| `setScheme` | Yes | Yes | Yes | Yes | Yes | Yes |
| [`setLocale`](../contract/reference/docs/contract-grammar.md#formatting-by-locale) | Live standalone pages | Yes | Yes | Yes | Yes | Yes |
| `haptic` | Yes | Yes | Yes | Yes | Accepted | No |
| `wakelock` attribute | No | Yes | Yes | Yes | No | No |
| [`screencapture`](#keep-a-screen-out-of-screenshots) attribute | No | No | Yes | No | No | No |
| [`screenbrightness`](#set-the-brightness-of-the-screen) attribute | No | Yes | Yes | No | No | No |
| `orientationlock` attribute | [In full screen](#lock-the-orientation-of-a-web-page) | Yes | Yes | No | No | No |
| `video` element | Yes | Yes | Yes | Yes | [Files of the app and web addresses](../docs/site/pages/platforms/linux.md#play-a-video) | No |
| `audio` element | Yes | Standalone only | Yes | Standalone only | No | No |
| Live activities | No | [Built from source](#show-a-live-activity) | Accepted | [As a notification](#show-a-live-activity-on-android) | Yes | Accepted, but `exactActivities` is refused |
| Account sign-in | Yes | Yes | Yes | Yes (unverified) | Yes | No |

## Read the time, the screen and the page

Declare a resource with a shape that names the fields you read.

```contract
type Clock = {
  epochAtZero: number,
  timeZone: string,
}

type Viewport = {
  width: number,
  prefersColorScheme: string,
}

component App:
  resource clock = exactTime() as shape Clock
  resource viewport = exactViewport() as shape Viewport
  view:
    column:
      text clock.timeZone
      text viewport.prefersColorScheme
```

- `exactTime()` gives the clock, the UTC offset, the language and the
  time zone.
- `exactViewport()` gives the size of the app's window, the color scheme
  and display preferences.
- `exactPage()` gives the platform and whether the page is visible or has
  focus. On the web, it also tells you whether the browser is online.
  In a view or an action, `if page.platform == "web":` keeps its content or
  its statements out of the other hosts' builds. In an attribute or a derive,
  a build has only its host's value of `page.platform == "web" ? a : b`.

  Write the comparison with `==` or `!=`, or as a `case` of
  `match page.platform:`. You can add a condition with `&&`, as in
  `if page.platform == "web" && wide:`. To name two hosts, join two
  comparisons with `||`, as in
  `page.platform == "ios" || page.platform == "macos"`.

  To reuse a comparison, put it in
  [a function that takes the page](../docs/site/pages/contract.md#use-another-file-on-one-platform)
  and write `if onApple(page):`.

  Use this for [a package that some hosts lack](PACKAGES.md#call-a-package-on-some-platforms-only).

  `exact test`, `exact open` and `exact verify` answer `"web"` on every
  machine. [`exact test --target ios`](../docs/site/pages/testing.md#run-the-tests-as-another-platform)
  answers `"ios"`.

`exact check` accepts every field below on iOS, Android, macOS, Linux and
Windows, but a host returns a fixed value for a field it does not measure.
The tables name the hosts that measure each field. The web refuses a field
it does not provide. For browser behavior, see [Read the browser clock and
color scheme](../web/AUTHORING.md#read-the-browser-clock-and-color-scheme).

### Clock fields

Every host accepts all nine fields of `exactTime()`.

| Field | Type | Value |
|---|---|---|
| `epochAtZero` | `number` | Unix time in milliseconds when `performanceNow()` was 0 |
| `utcOffset` | `number` | Minutes east of UTC |
| `locale` | `string` | Language, such as `"en-US"` |
| `formatLocale` | `string` | Locale for dates and numbers |
| `resolvedLocale` | `string` | Locale of the strings table that `t` reads. Without a table, the device's or browser's `locale` on every host |
| `direction` | `string` | `"ltr"` or `"rtl"`: the direction in which the page is laid out. It follows the strings table that `t` reads, and is `"ltr"` without a table |
| `timeZone` | `string` | Time zone, such as `"Europe/Paris"` |
| `firstDayOfWeek` | `number` | First day of the week, from 1 for Monday to 7 for Sunday |
| `seed` | `number` | Random whole number below 2^32, new at each launch |

On iOS, macOS, Android and Linux, `formatLocale` includes `hc-h23` or `hc-h12`
when the person chose 24- or 12-hour time and the locale has the other, as in
`en-US-u-hc-h23`. On Linux the locale is that of `LC_TIME`, and the choice is
GNOME's time format setting. Windows and the web do not tell this choice. A
macOS app with an account collection tells it only when the app has
[translated text](../docs/site/pages/contract.md#translated-text).

On iOS, macOS and Windows, `firstDayOfWeek` follows the region and the
person's own choice in system settings. Android, Linux and the web follow
`formatLocale`, which includes that choice on Android 14 and later. A
browser that does not report week data gives 7.

An iOS app with an account collection reads the local clock, time zone and
calendar settings each time it mounts a view, including after a change of
account. Changes to those settings take effect on the next mount.

### Viewport fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `width`, `height` | `number` | All | |
| `safeAreaTop`, `safeAreaRight`, `safeAreaBottom`, `safeAreaLeft` | `number` | Web, iOS, Android, macOS | 0 |
| [`keyboardHeight`](../docs/site/pages/styles.md#safe-areas-and-layout-regions) | `number` | Web, iOS, Android | 0 |
| `prefersColorScheme` | `string` | Web, iOS, macOS, Linux | `"light"` |
| `prefersReducedMotion` | `bool` | Web, iOS, macOS, Android, Linux | `false` |
| `prefersReducedResourceUsage` | `bool` | iOS 27 or later with the iOS 27 SDK or later | `false` on earlier iOS versions or SDKs. Other hosts refuse it |
| `prefersReducedTransparency` | `bool` | Web, iOS, macOS | `false` |
| `prefersContrast` | `string` | Web, iOS, macOS | `"no-preference"` |
| `differentiateWithoutColor` | `bool` | iOS, macOS | `false` |
| `showBorders` | `bool` | iOS 26.1 and macOS 26.1 or later | `false` |
| `screenReader` | `string` | iOS and macOS (`"on"` or `"off"`) | `"unknown"` |
| `accessibilityTextSize` | `bool` | iOS | `false` |
| `liquidGlassAvailable` | `bool` | Standalone iOS and macOS apps without collections on OS 26 or later | `false` on older systems and other platforms |
| `arrangementAvailable` | `bool` | iOS 27.1 or later | `false` |
| `devicePosture` | `string` | Web, iOS 27.1 or later, Android | `"continuous"` |
| `horizontalViewportSegments`, `verticalViewportSegments` | `number` | Web, iOS 27.1 or later, Android | 1 |
| `segments` | list of `x`, `y`, `width` and `height` | Web, iOS 27.1 or later, Android | Empty |
| `devicePixelRatio` | `number?` | Web | `none` |
| `displayMode` | `string` | Web, macOS, Linux and Windows (`"fullscreen"` or `"browser"`) | `"standalone"` on iOS, `"browser"` on Android |
| `fullscreen` | `bool` | Web, macOS, Linux, Windows | `false` |
| `pointer` | `string` | Web, Android, Linux | `"coarse"` on iOS, `"fine"` elsewhere |
| `hover` | `string` | Web, Android, Linux | `"none"` on iOS, `"hover"` elsewhere |
| `anyPointer` | `string[]` | Web, Android, Linux | `["coarse"]` on iOS, `["fine"]` elsewhere |
| `anyHover` | `string` | Web, Android, Linux | `"none"` on iOS, `"hover"` elsewhere |
| `visualViewport` | `width`, `height`, `offsetLeft`, `offsetTop` and `scale`, each a `number` | Web | The size of the window, offsets of 0 and a scale of 1 |
| `orientationType` | `string` | Web, Android, iOS, macOS, Linux, Windows | None. `exact check` refuses it |
| `orientationAngle` | `number` | Web, Android, iOS, macOS, Linux, Windows | None. `exact check` refuses it |
| `update` | `string` | None | `"fast"`. The web refuses it |
| `colorGamut` | `string` | None | `"srgb"`. The web refuses it |
| `dynamicRange` | `string` | None | `"standard"`. The web refuses it |
| `gpuTier` | `string` | None | `"unknown"`. The web refuses it |

Use `liquidGlassAvailable` to choose a symbol and its instructions before the
first layout. It reports OS support even when Reduce Transparency is on.
Apple collection apps and embedded UIKit views refuse this field.

```contract
type Screen = { liquidGlassAvailable: bool }

component App:
  resource screen = exactViewport() as shape Screen
  derive symbol = screen.liquidGlassAvailable ? "symbol:add" : "symbol:sf/plus.circle.fill"
  view:
    column:
      image symbol alt="Add"
      if screen.liquidGlassAvailable:
        text "Use the plus button in the toolbar."
```

On iOS, `prefersReducedResourceUsage` changes while the view is open. Use it
to skip optional work such as loading the next illustration. Keep the current
page visible. Reduce Motion has its own setting.

```contract
type Media = { prefersReducedResourceUsage: bool }

component App:
  resource media = exactViewport() as shape Media
  view:
    text (media.prefersReducedResourceUsage ? "Current page only" : "Prefetch next page")
```

On iOS, build with the iOS 27.1 SDK or later to read fold posture and
viewport segments. With an older SDK, even on a newer device, the app
reports `"continuous"`, one segment on each axis and an empty `segments` list.

To know that the on-screen keyboard is up, test `keyboardHeight > 0`. On iOS
and Android it is the height of the whole keyboard, also where the page
already ends above the keys and `height` is smaller for it. On the web it is
the part of the page that the keyboard covers. It stays 0 in a browser that
makes the page shorter instead.

`pointer` and `hover` describe the main input. `anyPointer` lists `"coarse"`,
then `"fine"`, for each kind of pointer that is present, and `anyHover` is
`"hover"` when any of them can hover. A laptop with a touch screen gives
`"fine"` and `["coarse", "fine"]`, so a control that must suit a finger tests
`viewport.anyPointer.includes("coarse")`. On a phone or tablet with a mouse the
finger stays the main input. The web follows
[`any-pointer` and `any-hover`](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/any-pointer)
as devices come and go, and so do Android and the GTK windows of Linux. Other
native hosts do not report an attached mouse or touch screen.

`visualViewport` is the part of the page that the person sees while they zoom
with two fingers, in the page's CSS pixels, as in the web's
[`VisualViewport`](https://developer.mozilla.org/en-US/docs/Web/API/VisualViewport).
It changes at most once a frame. Declare the fields that you read:

```contract
type Seen = { width: number, scale: number }
type View = { anyPointer: string[], visualViewport: Seen }
component App:
  resource view = exactViewport() as shape View
  view:
    column:
      button "Send" height=(view.anyPointer.includes("coarse") ? 44 : 28)
      text `${view.visualViewport.width} at ${view.visualViewport.scale}`
```

`orientationType` and `orientationAngle` say how the screen is turned, as the web's
[`ScreenOrientation`](https://developer.mozilla.org/en-US/docs/Web/API/ScreenOrientation)
does. They tell the two landscapes apart, which `width` and `height` cannot.
In browsers without `screen.orientation`, the display's dimensions give
`"landscape-primary"` or `"portrait-primary"` and the angle is 0.
Android uses the rotation and natural shape of the display. macOS, Linux and
Windows use the display that contains the window, and follow the window to
another display. A tall window on a wide, unrotated display
still reports `"landscape-primary"` and 0. On a naturally wide display, a
rotation of 90° gives `"portrait-primary"` and 270° gives `"portrait-secondary"`.

On Linux, these fields need presenters with the
[`orientation` feature](../docs/site/pages/platforms/linux.md#install-the-tools).
On iOS and macOS, they require a standalone app without collections.
`exact check` refuses them in apps with local or account collections. The
embedded UIKit view also refuses them, as do embedded frames, live activities
and apps with `host.linux.drawing` on Linux. There, compare `width` and `height` to tell whether the
window is wide.

An iOS update can use either field if the installed app already reads one
of them. To add the first orientation read, ship a new binary.

iOS reports the window scene’s interface orientation. As in Safari, on iPad
the angles for landscape-primary, portrait-primary, landscape-secondary and
portrait-secondary are 0, 90, 180 and 270 degrees respectively. On a phone
whose natural position is portrait, the four positions are

| Position | `orientationType` | `orientationAngle` |
|---|---|---|
| Upright | `"portrait-primary"` | 0 |
| Its top to the left | `"landscape-primary"` | 90 |
| Upside down | `"portrait-secondary"` | 180 |
| Its top to the right | `"landscape-secondary"` | 270 |

The angle counts from the natural position of the display. A tablet that is
naturally landscape gives `"landscape-primary"` and 0 there. When a turn
changes the size of the window, both fields change together with `width` and
`height`. They follow the screen and not the device, so they stay the same
while the person has locked the rotation.

```contract
type Screen = { orientationType: string, orientationAngle: number }

component App:
  resource screen = exactViewport() as shape Screen
  view:
    text screen.orientationType
```

### Page fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `platform` | `string` | All | |
| `visibilityState` | `string` | Web, iOS, Android, macOS, Windows | `"visible"` |
| `hasFocus` | `bool` | Web, iOS, Android, macOS, Linux, Windows | `true` |
| `canShare` | `bool` | Web | `true` on iOS, on macOS and in an Android app that calls `share`. `false` elsewhere |
| `canShareFiles` | `bool` | iOS, macOS, Web | `false` |
| `canSharePictures` | `bool` | None | `true` on iOS, on macOS and in an Android app that links picture sharing. `false` elsewhere |
| [`pictureInPictureEnabled`](../web/INTERACTIONS.md#float-a-video) | `bool` | Web | `true` in an iOS, macOS or Android app that can float a video, `false` elsewhere |
| `onLine` | `bool` | Web | `true` |
| `navigationType` | `string` | Web | `""` |
| `name` | `string` | macOS (the window's name), Web (the tab's `window.name`) | `""` |
| `persisted` | `bool` | macOS, Windows (with [`keepRunning`](../docs/site/pages/platforms/windows.md#keep-running-without-a-window) or [an icon in the notification area](../docs/site/pages/platforms/windows.md#put-an-icon-in-the-notification-area)) | `false`. The web refuses it |
| `restores` | `number` | macOS, Windows (with [`keepRunning`](../docs/site/pages/platforms/windows.md#keep-running-without-a-window) or [an icon in the notification area](../docs/site/pages/platforms/windows.md#put-an-icon-in-the-notification-area)) | 0. The web refuses it |
| `frozen`, `canOpenFiles`, `iframePartition` | `bool` | None | `false`. The web refuses them |

Because `onLine` is always `true` in a native app, handle a failed request
instead of reading it. Standalone iOS, macOS and Android apps without
collections can also follow the network with `networkChanges()` from
[`@exact/device`](PACKAGES.md#exactdevice) and [ask the server again after a
reconnect](PACKAGES.md#send-again-after-a-reconnect). On iOS, the app must
also omit Canvas drawers in `data/`. For iOS and macOS, build an app with
`surfaces` or `worlds` [from an Exact
checkout](../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout).

On iOS, `visibilityState` is `"hidden"` while the window's
[scene](https://developer.apple.com/documentation/uikit/uiscene/activationstate-swift.enum)
is in the background: the person went to the Home Screen or another app, or
locked the screen. `hasFocus` is `true` while the scene is active. A call or
Control Center over the app makes it `false` and leaves the page `"visible"`.
To hide private content in the app switcher, cover it while `hasFocus` is
`false`. iOS sends that change before the app enters the background, and [takes
the switcher's picture](https://developer.apple.com/documentation/uikit/preparing-your-ui-to-run-in-the-background)
after it.
An app with an account collection reads the scene state each time it mounts
a view and follows that scene while the view is open.

On Android, `visibilityState` is `"hidden"` after
[`onStop`](https://developer.android.com/guide/components/activities/activity-lifecycle#onstop):
the person went to the Home Screen or another app, or turned the screen off.
`hasFocus` is also `false` while the notification shade covers the app. A
`change` on either field runs at once, before Android can end the process, and
a state with `persist` that its action sets is saved.

On macOS, `visibilityState` is `"hidden"` and `hasFocus` is `false` in these
cases:

- The app is hidden. This applies to all its windows.
- The window is minimized.
- The window has appeared on screen and is now completely covered.
- The main window is closed, or hidden with `hideWindow()`, and the app keeps
  running.

A window that only loses focus to another window or app stays `"visible"`, with
`hasFocus` `false`. `hasFocus` stays `true` while an alert, a sheet or a save
panel of the window is open, so an app that covers private content while
`hasFocus` is `false` keeps its own alerts. In a Mac app that declares an
origin collection, `visibilityState` stays `"visible"` and `hasFocus` stays
`true`.

On Windows, `visibilityState` is `"hidden"` and `hasFocus` is `false` while the
window is minimized, or while the app [keeps running without
it](../docs/site/pages/platforms/windows.md#keep-running-without-a-window). A
window that other windows cover stays `"visible"`.

To pause work while nobody can see the window, read `visibilityState` in a
task's `when`:

```contract
type Page = { visibilityState: string }

component App:
  state seconds = 0
  resource page = exactPage() as shape Page
  action advance:
    seconds = seconds + 1
  task tick when page.visibilityState == "visible":
    every(1000, advance)
  view:
    text `Seconds in view: ${seconds}`
```

To refresh when the person comes back, note that the page was hidden, and do
both steps with `change`. A phone can suspend the app before an
`after` or `every` that starts in the background runs, so a timer can miss
the visit to another app.

```contract
type Page = { visibilityState: string }

source headline() -> string:
  url "https://news.example/headline"

component App:
  state left = false
  resource page = exactPage() as shape Page
  resource latest = headline() as shape string else empty()
  action leave:
    left = true
  action comeBack:
    refresh latest
  task leaving when page.visibilityState == "hidden" key=page.visibilityState:
    change(leave)
  task returned when left && page.visibilityState == "visible" key=page.visibilityState:
    change(comeBack)
  view:
    text latest
```

## Count late screen updates

On iOS 18 or later and Android 12 or later, an app can count how many
updates its window drew and how many finished late. This works in
distribution builds. Earlier versions, the web, macOS, Linux and Windows
return 0 for both counts. `exact check linux` refuses the resource in a
game.

```contract
type Frames = { updates: number, late: number }

component App:
  state updates = 0
  state late = 0
  resource frames = exactFrames() as shape Frames
  action start:
    updates = frames.updates
    late = frames.late
  action read:
    refresh frames
  view:
    column:
      text `Late: ${frames.late - late} of ${frames.updates - updates}`
      button "Start here" press=start
      button "Read" press=read
```

- `updates` counts what the window drew since the app opened it, and `late`
  counts those that finished after the platform's deadline. Several changes can
  appear in one update. To measure part of a visit, tap **Read** and then
  **Start here** at the start. Tap **Read** again at the end.
- The app gets new counts when an action runs `refresh frames`, when the person
  leaves the app and when they come back. Counting never updates the screen by
  itself. Showing a new count does, and that update counts too.
- Exact sends the counts nowhere. To collect them, send them with a
  [mutation](../docs/site/pages/contract.md#send-a-mutation) of your own. A
  task that runs when [`visibilityState`](#page-fields) changes to `"hidden"`
  reads the new counts. They hold no content, screen names or times.

Each platform sets its own deadline. Keep the two sets of counts separate.

- On iOS, [UIUpdateLink](https://developer.apple.com/documentation/uikit/uiupdatelink)
  reports each update. An update is late if its last commit finishes after
  UIKit’s completion deadline. Build the app from source so Exact can link
  the counter. The local collection host cannot supply `exactFrames()`.
  A signed update can read the counts if the installed binary already
  links the counter. The [four-finger report](../contract/reference/APP-JSON.md#count-late-ui-updates-on-ios)
  is a separate development option. Clearing it leaves the app’s counts intact.
- On Android, an update is late when its
  [total duration](https://developer.android.com/reference/android/view/FrameMetrics#TOTAL_DURATION)
  exceeds its [deadline](https://developer.android.com/reference/android/view/FrameMetrics#DEADLINE).
  If the phone is too busy to report every update, Android gives the number
  it left out. Those count in `updates` only. App actions run on a separate
  thread, so a slow action can delay its result without making an update late.

Declare the resource in the app's root component. A separate window, such as
a picker’s, has its own updates. An app without the resource links no counter
unless it requests the development report.

## Read the app's release

On the web, iOS, Android and macOS, read `version` and `buildNumber` as strings.

```contract
type Build = { version: string, buildNumber: string }
component About:
  resource release = exactDelivery() as shape Build
  view:
    text `${release.version} (${release.buildNumber})`
```

Android reads the installed package’s `versionName` and decimal version code.
Web publications take `app.version` and `app.buildNumber` from `app.json`,
defaulting to `"1.0.0"` and `"1"`. The optional `production: bool` field is
false for a development publication and true for a release. Use a fixed
resource without refresh. The web host refuses installed update fields
such as `seq` and `staged`.

Standalone iOS and macOS sessions read the version and build number
from the installed app bundle. Updating its Contract code leaves both
values unchanged.

On Linux, `exactDelivery()` gives the installed `version` and
`buildNumber`. If you read `buildNumber`, set `host.linux.buildNumber`
or `app.buildNumber` in `app.json` to a numeric string, or pass
`--build-number` on a release build.

With [live updates](../docs/site/pages/platforms/linux.md#signed-updates)
enabled, `deliveryCheck()` checks for an update. When a compatible
update is ready, `staged` turns `true` and `deliveryActivate()` switches
to it. Standalone Linux apps and `"nextLaunch"` builds refuse both
commands.

On iOS, include `production: bool` in the shape you read from
`exactDelivery()`. A release build returns `true`. A development build,
including a preview installed on a phone, returns `false`. The flag works
without `delivery.json` and stays the same across updates. Android, macOS
and Linux refuse a shape that names `production`.

On iOS, add a signed [`delivery.json`](../toolchain/guides/app.md) beside
`app.contract` to use `deliveryCheck()` or read `checkStatus`. The app
checks automatically after its first frame. Check Now uses the same
origin and joins any check in progress. A verified update runs on the
next launch.

```contract
type Update = { checkStatus: string, staged: bool, seq: number }

component App:
  resource release = exactDelivery() as shape Update
  action check:
    deliveryCheck()
  view:
    column:
      button "Check Now" press=check
      text release.checkStatus
      if release.staged:
        text "Update ready on next launch"
```

`checkStatus` starts at `"idle"`, becomes `"checking"`, then reports
`"current"` for no change, `"selected"` for a verified update selected
for next launch, or `"failed"` for a network or verification failure.
A missing metadata file (HTTP 404) counts as no change. A failed check
leaves any earlier selection in place. `staged` tells you whether a
different release is selected. `seq` identifies the running release,
with zero for the embedded app.

Android and macOS refuse `deliveryCheck()`. On Android, macOS and iOS, `deliveryActivate()` has no effect. The following example uses Linux live updates.

```contract
type Delivery = {
  version: string,
  buildNumber: string,
  staged: bool,
}

component App:
  resource delivery = exactDelivery() as shape Delivery
  action update:
    deliveryActivate()
  view:
    column:
      text delivery.version + " (" + delivery.buildNumber + ")"
      if delivery.staged:
        button "Update" press=update
```

On iOS, macOS, Android and Linux, read `refusedReason` and `refusedSeq` to say why
the device did not take an update.

```contract
type Release = { seq: number, refusedReason: string, refusedSeq: number }
component UpdateStatus:
  resource release = exactDelivery() as shape Release
  view:
    column:
      text `Update ${release.seq}`
      if release.refusedReason == "network":
        text "Connect to the internet to update."
      if release.refusedReason == "storage":
        text "Free some space to update."
      if release.refusedReason == "incompatible":
        text "Install the latest version of the app."
```

`refusedReason` is one of these values:

| Value | Meaning |
|---|---|
| `""` | No update was refused since one was last selected |
| `"network"` | The update service did not answer, or a file was missing there |
| `"signature"` | The app cannot trust the metadata: it is damaged, expired or signed with another key |
| `"sequence"` | The update is not newer than what the device already has |
| `"incompatible"` | The update needs a part that the installed app lacks |
| `"content"` | A file does not match its signed digest |
| `"storage"` | The device could not keep a file |
| `"boot"` | The update started, failed and was rolled back |

`refusedSeq` is the refused update's sequence, or 0 if the app had not
yet verified one. Both fields survive a restart. They clear when a later
update is selected. A check that finds nothing new, or no metadata file
(HTTP 404), leaves them unchanged. The path or address of a failure is
only in the development log.

On iOS, macOS and Android, an open window shows a refusal as soon as the
check ends. On Linux, it does so with live updates. With `"nextLaunch"`, the app reads
the refusal the next time it starts. An app without installed updates
reads `""` and 0. An installed iOS, macOS or Android app that does not read these
fields refuses an update that does, because it does not contain them.

For a Mac app distributed directly, build a new executable with
`delivery.json` and include the fields in the resource shape. For example,
if release 4 needs a native part the app lacks, this shows `Refused incompatible 4`
even after a restart.

```contract
type Release = { refusedReason: string, refusedSeq: number }
component App:
  resource release = exactDelivery() as shape Release
  view:
    column:
      if release.refusedReason != "":
        text `Refused ${release.refusedReason} ${release.refusedSeq}`
```

See [stage a signed mobile update](../toolchain/guides/app.md) for how a
release reaches the app.

### Release fields

"Refused" means that `exact check` rejects a shape that names the field.

| Field | Type | Value | Refused on |
|---|---|---|---|
| `version`, `buildNumber` | `string` | The installed app or web publication | |
| `production` | `bool` | Whether this is a release build | Android, macOS, Linux |
| `checkStatus` | `string` | Progress of `deliveryCheck()` on iOS, `"idle"` on Linux. Built Android and macOS apps refuse it at launch even though `exact check` accepts it | Web, and iOS without `delivery.json` |
| `staged` | `bool` | Whether another release is ready on iOS, Linux and macOS with the refusal reader. Otherwise `false` | Web |
| `seq` | `number` | Sequence of the running update. 0 for the embedded app and on macOS without the refusal reader | Web |
| `refusedReason` | `string` | Why the device last refused an update | Web |
| `refusedSeq` | `number` | Sequence of the refused update, or 0 if unknown | Web |
| `stream` | `string` | `"<channel>/<target>"` with Linux live updates. `"embedded"` otherwise | Web |
| `embeddedSeq` | `number` | Always 0 | Web |
| `sunset` | `string` | Always `""` | Web |
| `interpreted` | `string[]` | Always empty | Web |
| `compatibilityId` | `string` | Always `""` | Web, Linux |

## Open a link and share

To let a reader return to the same screen after reading a source, call
[`openBrowser(url=link)`](PACKAGES.md#exactin-app-browser) from
`@exact/in-app-browser`. It presents Safari on iOS, a Custom Tab on
Android or a new tab on the web. The result tells you when the reader
closes it. On macOS, the default browser opens and the app gets
`dismissed: false` immediately.

`openURL(url)` asks the system to open a link. On the web, it opens
only `http` and `https` links, from an action that a person starts.

In a standalone iOS or macOS app, declare the companion’s scheme in `app.json`,
for example `"open_url": { "schemes": ["reader"] }`. Call
`canOpenURL("reader://book/1", "link")` to ask about that URL without
opening it. The element with `id="link"` receives `"available"` or
`"unavailable"` in its `change` handler. An undeclared scheme always
answers `"unavailable"`. To check again when the app returns, run the
action in a task when `page.visibilityState == "visible"` (see
[Page fields](#page-fields)). If a Mac window stays visible behind another
app, macOS checks the last URL again for each mounted receiver when
your app becomes active.

On a press, call `openURL("reader://book/1", "link")`. The same handler
receives `"opened"` when the system accepts the handoff or `"failed"` if it
refuses. Offer the web link on failure even after a positive check.
The companion may have been removed. Keep the receiving element mounted
until the reply arrives. Collections and UIKit Canvas apps cannot use these forms.

On Android, `openURL` and `share` need a standalone hybrid app.
`exact check android` refuses both if the app declares an origin
collection, uses a `canvas` element or has a nonempty `worlds` object in
`app.json`. Use `openURL` with one argument. `openURL("app-settings:")`
opens the app's settings.

`share(title=, text=, html=, url=, files=, preview=)` opens the system share sheet. Use
`text=` for a message or `url=` for a link. On iOS, macOS and Android,
you can also share a picture of a visible element. Give it `id="card"` and
pass `files=["#card"]`. To share text on the web from the same action,
test the page's `canSharePictures` field.

```contract
type Page = { canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  action send:
    if page.canSharePictures:
      share(files=["#card"])
    else:
      share(text="12 reviewed")
  view:
    column:
      text "12 reviewed" id="card"
      button "Share" press=send
```

On iOS and macOS, `preview=` chooses what the share sheet shows. The receiver
still gets only the report:

```contract
component App:
  action send:
    share(title="Weekly report", files=["#report"], preview="#chart")
  view:
    column:
      column id="report" padding=12:
        view id="chart" width=120 height=120 background-color="AccentColor"
        text "12 reviewed"
      button "Share" press=send
```

In this example both elements must be on screen. On iOS and macOS, a column can be the
picture or the preview even without a background. The report includes its
12 points of transparent padding. The Share button sits outside the report,
so it stays out of the picture. The web and Android refuse `preview=` in
a call that can run there.

In a standalone iOS or macOS app, either ID can name a
[`template`](../contract/cli/src/vocab/concepts.md#share-share-text-a-link-a-file-or-a-picture-of-an-element) outside the window.
For example, `template id="report" width=360 scale=2:` around a report
component produces a picture 720 pixels wide at the full height of its content.
Other hosts require a visible element for a picture.

Android links picture sharing when a `share` call with `files=` can run
on Android, including inside `if page.canSharePictures`. An app that shares
only text or links has `canShare` set to true and `canSharePictures` set
to false.

The web accepts a picture only in a branch that cannot run there, such as
`if page.canSharePictures`, or a comparison of `page.platform` with a literal
name.

On the web, you can also [share a file that the app
holds](../web/DATA.md#share-a-file).

To keep the links and emphasis of a text, pass an HTML version of it beside
`text=`, as in `share(text="Read this", html="Read <b>this</b>")`. On iOS and
macOS, both are one item: Mail and Notes can take the HTML, and a plain text
field takes `text=`. The web and Android share `text=` only. Exact puts
`<meta charset="utf-8">` in front of your HTML and removes nothing from it.
Escape any text that you did not write, such as a reader's name.

On Android, the message and the link go to the other app as one text,
with a space between them. Write a whole URL, such as
`https://example.com`. Android refuses a `file` URL.

Android draws each element and its children as one PNG. The receiving app
has read access to those pictures for up to an hour. The PNG uses
software drawing, so it omits hardware backdrop blur. An image still
loading in the drawn area cancels the share, even if another child later
paints over it. A share can hold up to 16 pictures and
8,388,608 pixels in all. The sheet stays closed if an element is missing or
out of view, or if a text field, video, frame or native view that the canvas
cannot draw is visible in the picture. The app sends none of the
accompanying text either.

In a standalone **iOS or macOS** app, share an export by its path. Add
`"grants": ["fs.read app:/data/words.csv"]` to `app.json` and finish writing
the CSV before enabling the button. A grant for `app:/data` covers the whole
folder.

```contract
type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  state csv = "word,count\u000d\ncafé,3\u000d\n海,1\u000d\n"
  action export:
    if page.canShareFiles:
      share(files=["app:/data/words.csv"])
    else:
      share(text=csv)
  view:
    button "Share" press=export
```

The receiver gets `words.csv` with the type indicated by `.csv`. Exact
copies the file before opening the sheet, so edits and replacements leave
the export intact. It keeps the copy until the activity or service finishes,
fails or is cancelled. List up to 20 files totalling at most 16 MiB.
You can put `"#id"` pictures between them.

Use regular files under `app:/data/`, `app:/cache/` or `app:/tmp/`. A Swift
provider can write the export as follows, passing the app's bundle identifier
on macOS and `nil` on iOS. [`local/storage`](AUTHORING.md#keep-files-between-launches)
keeps its files in a separate folder. Write the export to the app’s data folder.

```swift
import Foundation

func saveWords(_ csv: String, macBundleID: String?) throws {
  let manager = FileManager.default
  var root = try manager.url(
    for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
  if let macBundleID { root.appendPathComponent(macBundleID) }
  let folder = root.appendingPathComponent("data")
  try manager.createDirectory(at: folder, withIntermediateDirectories: true)
  try Data(csv.utf8).write(to: folder.appendingPathComponent("words.csv"), options: .atomic)
}
```

`canShareFiles` is true when the app links file sharing and has an app file
read grant. Apps with a collection cannot share app files. `exact check` checks literal paths.
Exact checks every file again when you share. A missing file, a link or an
ungranted path keeps the whole sheet closed, including any text. Android
takes the text branch. Linux and Windows have no share sheet.

A browser can lack a share sheet. Show the button where the `canShare` field
of `exactPage()` is true, and a `copyText` button elsewhere. When a host
refuses a share, nothing opens and its log says why. Closing the sheet is
not an error.

On iOS, macOS and the web, declare `mutation outcome as shape string` and
write `send outcome = share(url=link)` in the action. Leave out `preview=`.
On iOS and macOS the activity or service reports `"completed"` or
`"cancelled"`. On the [web](../web/DATA.md#read-how-a-share-ended) the
browser reports `"handoff"` or `"cancelled"`. A refusal or error sets
`failed(outcome)`.

`exact check` refuses this `send` for Android, Linux and Windows, even in
a platform guard. Choose a file [by platform](../docs/site/pages/contract.md#use-another-file-on-one-platform).
On Android call `share` without `send`. On Linux and Windows use `copyText`.

This example runs on the web, iOS, Android and macOS.

```contract
component App:
  action open:
    openURL("https://exact.expo.dev")
  action send:
    share(title="Exact", url="https://exact.expo.dev")
  view:
    column:
      button "Open" press=open
      button "Share" press=send
```

## Show a file

`showFile("app:/data/plan.pdf", title="Plan.pdf")` shows a file that the app holds, in
the viewer of the platform. The viewer gets a copy, so the app's file stays as it is.
`title=` is optional: without it, the viewer shows the name of the file. The app hears
nothing when the viewer closes.

```contract
component App:
  action open:
    showFile("app:/data/plan.pdf", title="Plan.pdf")
  view:
    button "Open the plan" press=open
```

On iOS, macOS, Android and Windows, add a read grant to `app.json` for the folder of the file.

```json
{
  "app": { "id": "com.example.plans", "name": "Plans" },
  "grants": ["fs.read app:/data"]
}
```

On these hosts, `exact check` refuses a literal path that
no grant covers or that contains `%`, `\` or an empty, `.` or `..` part. Exact checks computed
paths when the action runs. It refuses missing files and symbolic links, and logs the refusal.

On iOS and macOS, use a standalone app without a Rust world or surface, and on iOS
without a Canvas drawer. Quick Look reads a private copy and Exact removes it on close.
The file can be under `app:/data/`, `app:/cache/` or `app:/tmp/`. On iOS the preview
opens over the page or sheet.

On macOS, `showFile` opens Quick Look. A second call changes the document and title in the
same window. The arrow keys go to the control that had focus when the preview opened. If you
open a preview from a sheet, that sheet receives the arrows until you dismiss it. Space and
Escape close the preview and return focus to the control if its window is still open.

For example, to preview each new selection, put `bind=selected keydown=pressed` on a
[list](../docs/site/pages/interactions.md#long-and-grouped-lists) whose row keys are filenames.
Space opens the current file. A change of selection also opens a preview, even if the last
one was closed.

```contract
component App:
  state files = ["plan.pdf", "budget.pdf"]
  state selected: string? = none
  derive name = selected ?? ""
  task follow key=name:
    change(preview)
  action preview:
    if name != "":
      showFile(`app:/data/${name}`)
  action pressed(key: string):
    if key == " ":
      preview()
  view:
    list virtualized=true bind=selected keydown=pressed height=240:
      for file in files key=file:
        button file height=48
```

On Android, the file opens in the app that the person has for its type. If there is none,
Android says so and your app stays open. Exact refuses a file still being written or over
16 MiB. The copy stays in the app's private cache for at least a day because Android does
not report when the other app is done with it.

On the web, [your `app.ts` answers with the file](../web/DATA.md#show-a-file). A PDF, a plain
text, a picture, audio or video opens in a new tab. Other types are saved as a download.

On Windows, call `showFile` from a press for a PDF, plain text, raster picture,
audio or video under `app:/data/`. Windows keeps the copy until the app window closes.
On iOS and Windows the limit is 16 MiB. If the title cannot name a file, Exact tries
the original filename.

Linux and the terminal refuse `showFile`.

## Copy text

`copyText(text)` writes plain text to the clipboard after the action
completes. Add the `clipboard.write` grant to `app.json`. The app does not
need to list `@exact/clipboard`. See the
[clipboard limits by host](PACKAGES.md#clipboard-limits-by-host).

On web pages with account sign-in, use `copyText` from a Contract action.
You can also import `writeText` or `writeHtml` from the
[clipboard package](PACKAGES.md#exactclipboard) in Contract or in a default
`app.ts` source. To show whether the browser allowed the copy in Contract,
send `writeHtml` to a string mutation and check `failed` on that mutation.
Clipboard reads are unavailable on account pages.

iOS refuses `copyText` with
`surfaces`, `worlds` or a `canvas` drawer, and macOS refuses it with a
`collection`. On Linux, an app that uses `copyText` can have
plain views, text fields, HTTP requests, context menus, a status item,
`local/*` modules, [live Rust queries](https://exact.expo.dev/docs/learn/rust-data),
reminders and `app.ts`. With Rust queries it can have no reminders, `app.ts` or
`collection`. With `app.ts` it can have no HTTP
requests or remote images. It can also have a `collection`, but then no HTTP
requests of its own, remote images or `local/*` modules. `exact check linux`
refuses `copyText` beside motion, `openWindow`, live activities,
signed updates and games. Beside reminders it also refuses controls such as
`select` or a checkbox, and beside reminders or a collection `exactPage()`.

On the web, `copyText` in a
[`copy` action](../docs/site/pages/contract-grammar.md#clipboard) sets the
text of the copy in progress.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "grants": ["clipboard.write"]
}
```

```contract
component App:
  state code = "EXACT-42"
  action copy:
    copyText(code)
  view:
    button "Copy code" press=copy
```

## Copy a picture

To copy an image file on any of the six hosts, use
[`writeImage`](PACKAGES.md#copy-a-picture-by-its-address).

On iOS and macOS, `copyImage("#chart")` copies the same picture as
`share(files=["#chart"])` without opening the share sheet. Add
`"grants": ["clipboard.write"]` to `app.json`. No package import is needed.
iOS and macOS apps with a `collection` refuse it, as do iOS apps with
`surfaces`, `worlds` or a `canvas` drawer.

```contract
component App:
  action copy:
    copyImage("#chart")
  view:
    column:
      scroll height=100:
        column id="chart" height=240 flex-shrink=0:
          text "12 reviewed"
      button "Copy Chart" -exact-menu="edit" press=copy
```

Give the ID to the content inside the scroller. The PNG includes the whole
mounted element, even the part below the scroll area. The menu command stays
outside the picture. If the element is hidden, missing or no longer mounted,
the previous clipboard item stays in place.

## Read the HTML of a paste

On iOS, macOS and the web, a `paste=` handler can read the HTML that the reader copied beside
its text, such as the address of a link. `e.html` is `none` for a copy
without HTML, for one over 1 MiB, and for Paste and Match Style. On macOS,
it is also `none` when the pasteboard holds several items. Use `e.text` to
read their combined text. The field still inserts plain text.

```contract
component App:
  state fragment = ""
  action pasted(e: ClipboardEvent):
    fragment = match e.html { case some(html) => html, case none => "" }
  view:
    textarea aria-label="Article" paste=pasted
```

Any app can put any HTML on the clipboard. Parse the string as data. Do not
load it as a page or run it.

## Open a window

`openWindow(location)` opens a route in its own window. Declare `routes`
and build the location with `path`. Pass `reuse=true` to bring forward a
window that already shows that location, or `reuse=false` to open a new
one on each press.

```contract
routes nav:
  home "/"
  notes "/notes"

component App:
  action open:
    openWindow(path("notes"), reuse=true)
  view:
    main width="100%" height="100%":
      if top(nav).name == "home":
        button "Open notes" press=open
      else:
        text "Notes"
```

- On the web, call `openWindow` directly from a press so the browser can
  open a tab or window.
- On Android, it opens as a separate task. macOS and Linux open a window.
- On iOS, an iPad app built with the standalone `core` host opens a second
  scene. An app that `exact build ios` stamps onto a prebuilt host and any
  app on an iPhone open the route in the current window. See
  [Build the app](../docs/site/pages/platforms/ios.md#build-the-app).

## Save a file

`saveFile` has two forms.

- **Text.** `saveFile("export", text=draft, suggestedName="Note.md")` shows
  a save sheet in a standalone macOS app, or a save dialog on Windows. Both
  need the `"fs.write doc:/"` grant. See [Export a text
  file](../docs/site/pages/platforms/macos.md#export-a-text-file).
- **An existing file.** On the web, enable [trusted browser
  sources](../web/DATA.md#trusted-browser-sources). For a file input or
  drop target, provide `pickFiles` and `saveFile` in the app module.
  Pass the path from `pickFiles` to `saveFile("files", path, name)`.
  Exact calls the module's `saveFile(path, name)`.

On iOS and macOS, [export a prepared file with an app-owned
module](../docs/site/pages/platforms/ios.md#export-a-prepared-file).

## Change the color scheme

`setScheme("light")` and `setScheme("dark")` override the system's color
scheme for the app. `setScheme("system")` follows the system again. On the
web, set `app.id` in `app.json`. See [Light and
dark](../docs/site/pages/forma.md#light-and-dark).

```contract
component App:
  action dark:
    setScheme("dark")
  action system:
    setScheme("system")
  view:
    row gap=8:
      button "Dark" press=dark
      button "Use system" press=system
```

## Play a haptic

`haptic(kind)` requests haptic feedback after the action commits. `kind` is
`"selection"`, `"impact"` (same as `"impact-medium"`), `"impact-light"`,
`"impact-medium"`, `"impact-heavy"`, `"impact-soft"`, `"impact-rigid"`,
`"success"`, `"warning"` or `"error"`.

On the web, the command calls `navigator.vibrate` if the browser has it.
Selection and impacts request one pulse, success and warning request two,
and error requests three. The browser and device decide whether to
vibrate.

On macOS, the command plays one of three trackpad patterns, on a Mac that has
a haptic trackpad.

On Android, the command plays the closest system effect. It needs no
permission and follows the phone's touch feedback setting.

On iOS, you can [bind a cue to your own Core Haptics
pattern](../docs/site/pages/ios-haptics.md) in `app.json`.

```contract
component App:
  action done:
    haptic("success")
  view:
    button "Done" press=done
```

## Keep the screen on

Set `wakelock="screen"` on an element to keep the screen awake while the
element is displayed on a visible route. Scrolling it out of view leaves
the request in place if the element stays mounted. Set `wakelock="none"`
to withdraw that element's request.

```contract
component App:
  view:
    column wakelock="screen":
      text "Recipe step 3"
```

On macOS, a visible window can keep the display awake even when another
app has focus. Hiding, fully covering or minimizing the window withdraws
its request.

On iOS and macOS, `exact check` refuses `wakelock` if the app declares an
origin collection or has a nonempty `surfaces` or `worlds` object in
`app.json`. On iOS, it also refuses `wakelock` if the app has both a `canvas`
element and a `data/Cargo.toml` file.

## Keep a screen out of screenshots

On Android, set `screencapture="none"` on an element that shows something
private. While the element is displayed on a visible route, screenshots,
recordings, casts and the list of recent apps leave the app's window out.
Android sets
[`FLAG_SECURE`](https://developer.android.com/reference/android/view/WindowManager.LayoutParams#FLAG_SECURE)
on the window and on every dialog, menu and hint over it, before the first
frame that shows the element.

```contract
type Page = { platform: string }

component App:
  state shown = false
  resource page = exactPage() as shape Page
  action flip:
    shown = !shown
  view:
    column:
      button "Card number" press=flip
      if shown:
        text "4111 1111 1111 1111"
        if page.platform == "android":
          column screencapture="none"
```

The request ends when the last such element leaves or is hidden, once its
page has finished moving out. An element that is scrolled out of view, or
under a sheet, still asks. To ask only in some state, put the element in an
`if`, as here. An empty `column` is enough. On Android 10 and 11, a recording
can still show the magnifier and the toolbar that open while a person selects
text. The magnifier shows some of that text.

The web, iOS, macOS, Linux and Windows refuse the attribute, so an app for
them too keeps it under `if page.platform == "android":`. There, show the
private value only after a press. On macOS, the window's sharing setting
cannot guarantee that a recording leaves the window out.

In a standalone iOS app, hide a private value while the scene is being
recorded or mirrored. On iOS 17 and later, `screenCaptured` is true when
the scene reports an active capture. It is false without a reading.
This cannot prevent a screenshot or hide the first frame of a recording.

```contract
type Page = { screenCaptured: bool }

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.screenCaptured:
        text "Hidden"
      else:
        text "Card number"
```

## Set the brightness of the screen

On Android and in a standalone iOS app, set `screenbrightness` on an
element to request a brightness while it is displayed on a visible route.
Use it for a barcode or a ticket that a scanner reads. `0` is the dimmest
and `1` the brightest.

```contract
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  view:
    column padding=24:
      text "TICKET 4821"
      if page.platform == "android":
        column screenbrightness=1
      if page.platform == "ios":
        column screenbrightness=1
```

If several displayed elements ask, the brightest wins. Android sets the
window's
[`screenBrightness`](https://developer.android.com/reference/android/view/WindowManager.LayoutParams#screenBrightness)
and leaves the person's own setting alone. The screen returns to that
setting when the last such element leaves or is hidden, or when another app
is in front. No permission is needed.

On iOS the setting changes the device’s main display. Exact restores the
previous brightness when the last request ends, when the app enters the
background or when it quits normally. If the person moved the brightness
slider, their choice stays. Returning to the ticket asks again.

The web, macOS, Linux and Windows refuse the attribute. Keep it inside
the platform checks above when building for them too.

## Lock the screen orientation

In a standalone iOS app, an Android app or a web page in full screen, set
`orientationlock` on an element to request an orientation while the element is displayed on a
visible route. The system can decline to rotate.

```contract
component App:
  view:
    column orientationlock="portrait":
      text "Scan the code"
```

`"portrait"` and `"landscape"` each allow both rotations. Add `-primary`
or `-secondary` to pick one. `"natural"` requests upright portrait on iOS.
On Android it requests the display's natural orientation, which is landscape
on many tablets. `"current"` keeps the orientation the screen has when the
request begins. If the system hasn't reported one yet, Exact waits for the
first reading. `"any"` adds no restriction. Hiding the element, removing it
or setting `"none"` withdraws the request.

Requests can only narrow the orientations the app and device allow. On
iPhone and Android, `orientation` in `app.json` limits that set. On iPad, the
app allows all four orientations by default. If no allowed orientation
satisfies every visible request, the app ignores the requests until the
conflict clears.

Android ignores requests in split screen. [From Android
16](https://developer.android.com/about/versions/16/behavior-changes-16), it
also ignores them on displays at least 600dp wide, such as a tablet or an
unfolded foldable. Lay the screen out for both orientations there.

If `app.json` sets `orientation` to `"landscape"`, `exact check` rejects
the portrait example above with `orientationlock-outside-manifest`.

Put the request on the screen content. If you write `orientationlock`
inside a `dialog` or popover in the same component, `exact check` reports
`orientationlock-in-top-layer`. If a child component makes the request
there, Exact ignores it.

`exact check ios` also refuses `orientationlock` in the same apps where
it refuses [`wakelock`](#keep-the-screen-on).

### Lock the orientation of a web page

A browser locks the screen only for a page in full screen, and mostly on
Android. Enter [full screen](../docs/site/pages/windows.md#show-the-window-full-screen)
from a press:

```contract
type Window = { fullscreen: bool }

component App:
  resource view = exactViewport() as shape Window
  action toggle:
    if view.fullscreen:
      exitFullscreen()
    else:
      requestFullscreen()
  view:
    column orientationlock="landscape":
      button (view.fullscreen ? "Leave full screen" : "Full screen") press=toggle
```

The page asks for the orientation when it enters full screen, follows each
change of the request there, and releases the lock when it leaves. `"current"`
keeps the orientation the screen has when full screen begins. While
[one element](../docs/site/pages/migrate.md#keep-custom-video-controls-in-full-screen-on-the-web)
has the screen, only the requests on it, inside it and on a sheet above it
count. Outside full screen the attribute does nothing, and `orientation` in
`app.json` does not limit the request. Computers and Safari do not lock the screen, and other
browsers can decline. The console then says why and the page stays as it is, so
lay it out for both orientations.

## Play video and audio

Add `controls=true` to a `video` element to show playback controls on the
web, iOS, Android and macOS. If the app declares an origin collection,
`exact check macos` requires you to omit `controls` or set it to the
literal `false`.

On iOS, macOS and Android, remote videos use `http` or `https` URLs.
Bundled video files can be `.mp4` or `.m4v`, and on iOS and macOS also
`.mov`. For Android, bundle an `.mp4` or `.m4v` file instead of a `.mov`.

On iOS, macOS and Android, a video can also play a file that native code
in the app put in its `app:/data/`, `app:/cache/` or `app:/tmp/` folder,
such as `app:/data/movie.mp4`. An `audio` can too. Save
the file before you set `src`, because saving it later does not start the
player.

```contract
component App:
  view:
    video src="https://example.com/movie.mp4" controls=true
```

`volume` goes from 0 to 1. `playbackRate` is the speed, and iOS, macOS
and Android keep it between 0.25 and 4. `currentTime` is a position in
seconds. The player jumps there each time the value changes.

On the web, in a standalone iOS or Mac app and on Android, a `video`
reports `play`, `playing`, `pause`, `ended`, `error`, `timeupdate` and
`durationchange`. They also fire when the viewer uses the playback
controls:

```contract
component App:
  state paused = true
  state seconds = 0
  action ran:
    paused = false
  action halted:
    paused = true
  action tick(t: number):
    seconds = floor(t)
  view:
    column:
      video src="https://example.com/movie.mp4" controls=true paused=paused play=ran pause=halted ended=halted timeupdate=tick
      text `${seconds} s`
```

`playing` fires each time the picture begins to run: after a start, a wait
for data and a move. Its action can take the position in seconds.

The system's controls on iOS and macOS have a speed menu, as some browsers
do. `ratechange` gives the action the speed that the viewer chose, also
while the video is paused. Bind it to `playbackRate`, and the next video
starts at that speed too:

```contract
component App:
  state lesson = 1
  state speed = 1
  action changed(rate: number):
    speed = rate
  action next:
    lesson = lesson + 1
  view:
    column:
      video src=`https://example.com/lesson-${lesson}.mp4` controls=true playbackRate=speed ratechange=changed
      text `${speed}×`
      button "Next" press=next
```

`ratechange` also fires when the app itself sets another speed. It works on
the web and in a standalone iOS or Mac app. Android's playback controls have
no speed menu, so `exact check android` refuses it.

Between your own changes, the player keeps what the viewer chose. A new
`loop` leaves a video paused or muted, and at its speed and volume.

The web also accepts `poster`, `preload`, `crossorigin`, `controlslist`,
`disableremoteplayback`, `disablepictureinpicture`, `preservesPitch` and
`playbackVisibilityThreshold` on `video`. Of these, iOS, macOS and Android
accept `disablepictureinpicture` and `poster`.

On Android and in standalone iOS apps, set
`canStartPictureInPictureAutomaticallyFromInline=true` on the main video
to let it float when the viewer goes Home or switches apps. The video must
be visible and playing. Leave the attribute out to keep entry manual.
`disablepictureinpicture=true` prevents both ways of entering.
The same enter and leave events tell you when the window opens and closes.

On iOS, include `"host": { "ios": { "backgroundModes": ["audio"] } }` in
`app.json`. The viewer can turn off automatic entry in system settings.
On macOS and the web, omit the attribute and
[float the video from a press](../web/INTERACTIONS.md#float-a-video).

```contract
component App
  state status = "Closed"
  action start
    requestPictureInPicture("clip")
  action entered
    status = "Started"
  action left
    status = "Stopped"
  view
    column
      video "assets/film.mp4" id="clip" controls=true playsinline=true loop=true autoplay=true canStartPictureInPictureAutomaticallyFromInline=true width=320 height=180 enterpictureinpicture=entered leavepictureinpicture=left
      button "Float" press=start
      text status
```

Put the film in `assets/film.mp4`. On iOS, use the window's return button
to keep watching on the page.

On Android, a video behind a dialog stays on the page. If several visible
videos opt in and are playing, the frontmost one floats. Only a request
from your app sends `pictureinpictureerror` if Android refuses entry.
The window has a Play or Pause button. Expand it to keep watching on the
page. Close it to stop playback and save the position for your return.
If you paused in the window, the video stays paused when you return or
scroll it out of view and back, even without inline controls.

On Android and in standalone iOS and Mac apps, the poster uses the video's
`object-fit`. It stays until the video first plays or moves to another time
and the player has a frame to show. Changing `src` restores the poster.
If the picture fails to load, the video plays without it.

```contract
component App:
  view:
    video "assets/clip.mp4" poster="assets/cover.jpg" controls=true width=320 height=180
```

`startTime` and `endTime` play one part of a video on the web, in a
standalone iOS, Mac or Android app and in a Linux app. Windows refuses both
settings.
A character can keep all its moves in one file and go from one to the next.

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
      video "assets/character.mp4" muted=true autoplay=true startTime=from endTime=to loop=repeats ended=idle
      button "Wave" press=wave
```

The wave starts when the idle part ends. `ended` fires then, and the
action sets the idle part as the next one, so the character never stops.

Both are positions in the file, in seconds. The part starts with the
picture that the file shows at `startTime` and ends with the last one
before `endTime`. Without `startTime` the part starts with the file, and
without `endTime` it ends with it. Do not add `controls`, because they
show the whole file.

Use finite times with `0 <= startTime < endTime`. The web reports
`invalid-value` for a negative start or an end at or before the start.
iOS and macOS keep the last valid selection (initially the whole file)
without sending an error. Android and Linux play the whole file for an
invalid range, including a start at or beyond the end of the file. A
development build for Android logs a warning once per video. The native
hosts treat a nonfinite time as an omitted bound.

- While the video plays, a new part starts when the current one ends. A
  part that starts where the last one ended goes on without a cut.
  Before any other part, the last frame can stay for a frame or two. On
  Android it stays until the player has found the new place, also in a loop.
  Linux goes on without a cut, unless you set the part in the last quarter
  second of a loop.
- To start the new part at once, also call `fastSeek` with a time in it.
- `loop=true` repeats the part until you set a new one.
- `ended` fires each time a part ends and does not repeat. If no other
  part is set by then, the video first pauses on the last frame. It goes
  on when you set a new part.

A person can [float a video](../web/INTERACTIONS.md#float-a-video) above
other apps on the web, iOS and macOS.

The `audio` element plays sound on the web, on Android and in standalone
iOS and macOS apps. On iOS and macOS, bind `src`, `paused`, `autoplay`, `loop`, `muted`,
`volume`, `playbackRate` and `currentTime`, and handle `play`, `playing`,
`pause`, `ended`, `error`, `timeupdate` and `durationchange`. On iOS, macOS
and Android, either omit `controls` or set it to the literal `false`.

`playing` fires each time the sound begins to run: after a start, a wait
for data and a move. Its action can take the position in seconds. `play`
can fire earlier, while the sound still loads.

On a Mac, playback continues when another window covers the reader, the
window is minimized or the app is hidden. If Close hides the primary window
because of `keepRunning` or a status item, playback continues there too.
Playback stops when you remove the element or end the window’s session.
Changing `src` releases the old player. Set `paused` to `true` with the new
source to wait for Play.

In a standalone iOS or macOS app, give `audio` a `startTime` and an exclusive
`endTime` in seconds. The player stops there and sends `ended`, even at
half speed or during background playback on iOS. Changing the times replaces
the current sentence immediately. Use `fastSeek` to replay the same
sentence while it plays.

```contract
component App:
  state paused = true
  state from = 12.4
  state until = 13.05
  action replay:
    paused = false
    fastSeek("lesson", from)
  action nextLine:
    from = 14
    until = 14.6
    paused = false
  action halted:
    paused = true
  view:
    column:
      audio "assets/chapter.wav" id="lesson" startTime=from endTime=until playbackRate=0.5 paused=paused pause=halted ended=halted
      button "Replay" press=replay
      button "Next line" press=nextLine
```

Seeks stay inside the range. Omit both times for normal playback and
set `currentTime` to the position where the lesson should resume.

- `loop=true` repeats the range without sending `ended`.
- The compiler refuses a literal negative `startTime`, a literal
  `endTime` of 0 or less, and a literal `endTime` at or before a literal
  `startTime`. When the app computes such a time, the sound stops and
  `error` fires.
- The web, Android, Linux and Windows refuse both times on
  `audio`. To play the whole file on the web and Android, put the range
  in a branch for iOS and macOS.

```contract
type Page = { platform: string }

component App:
  state paused = true
  resource page = exactPage() as shape Page
  action play:
    paused = false
  action halted:
    paused = true
  view:
    column:
      if page.platform == "ios" || page.platform == "macos":
        audio "assets/chapter.wav" id="lesson" startTime=12.4 endTime=13.05 paused=paused pause=halted ended=halted
      else:
        audio "assets/chapter.wav" id="lesson" paused=paused pause=halted ended=halted
      button "Play" press=play
```

On iOS, macOS and the web, use `waiting=waitForData playing=resume` to show
a spinner while the sound buffers. A slow start sends `play`, then
`waiting`, then `playing` when the sound starts. A later stall sends
`waiting` once and `playing` when the sound resumes. Clear the spinner
on `pause`, `ended` and `error` too.

The system can pause a player when headphones come off or a call arrives.
`pause` then fires, as it does after your own `paused=true`. Handle it so
that the button shows Play.

```contract
component App:
  state paused = true
  action toggle:
    paused = !paused
  action halted:
    paused = true
  view:
    column:
      audio "assets/chapter.mp3" paused=paused pause=halted ended=halted
      button (paused ? "Play" : "Pause") press=toggle
```

To resume in the app, change `paused` from `true` to `false`. Returning to
the app, changing the speed or setting a new `src` leaves the sound paused.
Without a `pause` handler, the listener presses Pause and then Play.
On iOS, when leaving the app pauses playback, `pause` does not fire.
Playback resumes on return.

To follow the sound, take the position from `timeupdate`. It fires about
four times a second while the sound plays, and once after a move and at a
pause. `durationchange` gives the length. Both are in seconds. On the
web, on Android and in standalone iOS and macOS apps, `fastSeek` moves
an `audio` or a `video` each time it runs and leaves a paused one paused.

```contract
component App:
  state paused = true
  state start = 75
  state playhead = 75
  action tick(t: number):
    playhead = t
  action halted:
    paused = true
  action back:
    let next = max(0, playhead - 15)
    playhead = next
    fastSeek("chapter", next)
  action toggle:
    paused = !paused
  view:
    column:
      audio "assets/chapter.mp3" id="chapter" paused=paused currentTime=start timeupdate=tick pause=halted ended=halted
      button "Back 15 seconds" press=back
      button (paused ? "Play" : "Pause") press=toggle
```

`currentTime` is where to go: the player moves there when the value
changes and when a new `src` is ready. Keep it apart from the state that
`timeupdate` writes. With one state for both, every report moves the
player.

On Android, bind `src`, `paused`, `autoplay`, `loop`, `muted`, `volume`,
`playbackRate`, `currentTime` and `metadata`. Omit `waiting`. `fastSeek` also
works before the sound has loaded. Playback pauses while another page
covers the element, and `pause` does not fire. A modal sheet leaves it
playing, and an `audio` in a `dialog` plays only while the dialog is open.
A bundled file must be `.mp3`, `.m4a`, `.aac`, `.wav`, `.flac` or `.ogg`.

On the web, iOS and Android, a level bar or a mouth can
[follow how loud the sound is](PACKAGES.md#show-the-level-of-a-playing-sound).

To record a voice note, use [`@exact/media`](PACKAGES.md#exactmedia).
On iOS, macOS and the web, `stopAudioRecording()` returns the finished
note's temporary path in `result.path`. A local provider with
`fs.read app:/tmp` can read it again until the session ends.

### Keep listening in the background

On phones, leaving the app pauses playback by default. For a standalone app on
iOS and Android, set `audio_session` to `playback` in `app.json`. iOS
also needs the `audio` background mode.

```json
{
  "audio_session": "playback",
  "host": { "ios": { "backgroundModes": ["audio"] } }
}
```

These settings cover every `audio` element. Set
`audiovisualBackgroundPlaybackPolicy` on each `video` that should keep
playing. This button lets the listener choose.

```contract
component App:
  state background = true
  action toggleBackground:
    background = !background
  view:
    column gap=12:
      video "assets/clip.mp4" controls=true paused=false
        audiovisualBackgroundPlaybackPolicy=(background ? "continuesIfPossible" : "pauses")
        metadata=MediaMetadata(title="Chapter one", artist="Story reader", album="Stories", artwork="assets/cover.png")
      button (background ? "Pause on Home" : "Keep playing on Home") press=toggleBackground
```

Only `continuesIfPossible` requests background playback. Muted and
zero-volume players pause. Both `automatic` and `pauses` keep the default.
With `playback`, the last audible background player to start takes
Now Playing and the system Play and Pause buttons. This works with or
without video controls. On iOS, setting `paused=true` on that audio or
video keeps system Play available.

On iOS, give a seekable `audio` with a known duration a nonnegative
`currentTime` to offer the Lock Screen skip buttons and scrubber.
Use `currentTime=0` to start at the beginning or `currentTime=start` as
in the chapter above. The player requests 15-second skips and uses the
interval or position the system sends. A move updates Now Playing and
fires `timeupdate` even while paused. Play resumes at the chapter’s
`playbackRate`. Omit `currentTime` to keep just the playback buttons.

Set `metadata` for what the system's controls show. Without a title, they
show the app name, or the page title on the web. `artwork` is one picture:
an `https` address or a PNG, JPEG or WebP file of the app, such as
`assets/cover.png`. A square picture of about 1,000 pixels fits every
device. It loads when its player takes the controls, and until then they
show the words alone.

Android adds a media playback service only when an `audio` or a `video` can
continue. There, only the player with the system buttons goes on after Home.
A video takes them when it starts. An `audio` takes them when no other
player uses them, so a short sound leaves them to the music. The other
sounds pause and come back with the app. The system Pause button silences
every sound. Playback starts in the foreground. Pause keeps the
notification controls for five minutes. When a call or another app takes
the audio focus, `pause` fires and playback stops until you play it again.
For an iOS-only app, choose `playback-mix` to mix with other apps
and leave them the system buttons. Omit the policy and `metadata` on
desktop hosts.

On the web, a hidden page, such as one behind another tab, pauses its
players. With `audio_session` set to `playback` or `playback-mix`, every
audible `audio` plays on there. An audible `video` plays on with
`continuesIfPossible`, whatever the session. Muted and zero-volume players
always pause, and the browser can stop any player. `metadata` becomes the
[`metadata` of the Media Session API](https://www.w3.org/TR/mediasession/),
which names the last audible player to start.

## Show a live activity

A live activity shows the state of a task, such as the next train, outside
the app. Declare each kind under `live_activities` in `app.json`, with the
component that draws it and the shape of its state. Start, update and end
an activity with `startActivity`, `updateActivity` and `endActivity`, and
read the running activities with `exactActivities()`. An iPhone with iOS 17
or later shows the activity on the Lock Screen and in the Dynamic Island.
Linux shows each local (non-push) activity in a desktop window, and
[Android](#show-a-live-activity-on-android) as a notification. The [Caltrain
example](../apps/caltrain/app.contract) uses all four.

```json
"data": ["privacy"],
"live_activities": [
  {
    "kind": "fast",
    "component": "FastActivity",
    "state": "Fast",
    "preview": { "endsAt": 1798761600000, "done": 0.25 }
  }
]
```

```contract
type Fast = { endsAt: number, done: number }
type Started = { id: string }
type Running = { id: string, kind: string, activityState: string }
type Activities = { activities: Running[] }
type Clock = { epochAtZero: number }

component App:
  resource clock = exactTime() as shape Clock
  resource running = exactActivities() as shape Activities
  state endsAt = 0 persist
  mutation sent as shape Started
  derive shown = first(running.activities.slice(0, 32).filter(a => a.kind == "fast" && a.activityState == "active"))
  derive id = match shown { case some(a) => a.id, case none => "" }
  derive why = match failure(sent) { case some(f) => f.message, case none => "" }
  action start:
    let goal = clock.epochAtZero + performanceNow() + 7 * 3600000
    endsAt = goal
    send sent = startActivity("fast", Fast(endsAt=goal, done=0))
  action halfway:
    send sent = updateActivity(id, Fast(endsAt=endsAt, done=0.5), some("Half of your fast is done"))
  action stop:
    send sent = endActivity(id, Fast(endsAt=endsAt, done=1), "immediate")
  view:
    column gap=8:
      if id == "":
        button "Start" press=start
      else:
        button "Halfway" press=halfway
        button "Stop" press=stop
      text why

component FastActivity:
  props:
    endsAt: number
    done: number
  view:
    view slot="lockScreen" data-privacy="public":
      column gap=8:
        text "Fasting" font-weight=600
        time datetime=endsAt format="countdown" font-size=28
        progress value=done max=1 width="100%"
    view slot="compactLeading" data-privacy="public":
      image "symbol:sf/timer" width=18 height=18
    view slot="compactTrailing" data-privacy="public":
      time datetime=endsAt format="countdown"
    view slot="minimal" data-privacy="public":
      image "symbol:sf/timer" width=18 height=18
    view slot="expanded":
      view slot="leading" data-privacy="public":
        image "symbol:sf/timer" width=24 height=24
      view slot="trailing" data-privacy="public":
        time datetime=endsAt format="countdown"
      view slot="center" data-privacy="public":
        text "Fasting" font-weight=600
      view slot="bottom" data-privacy="public":
        progress value=done max=1 width="100%"
```

- A component has one `view` for each of the eight places. On iOS each place
  draws what [an iPhone widget](../contract/reference/APP-JSON.md#iphone-widgets)
  draws, and `exact check ios` names the line of anything else. A tap opens the
  first `link` of the place.
- A locked phone hides a place without `data-privacy="public"`.
- The background of the `lockScreen` view fills the whole banner. A text
  without a color is white in the Dynamic Island.
- Pass the record type named by `state` in `app.json` to all three calls.
  For a literal kind, `exact check` points to a mismatch in `startActivity`.
  With a computed kind or an activity id, iOS returns `encoding` and leaves
  the activity unchanged.
- `updateActivity` takes an alert and a stale date after the state. The alert
  opens the Dynamic Island and plays a sound. After the stale date, in Unix
  milliseconds, `activityState` is `"stale"`.
- `endActivity` takes `"immediate"`, `"default"`, which leaves the activity on
  the Lock Screen for up to four hours, or the Unix time in milliseconds at
  which it goes.
- iOS ends an activity after eight hours. For a longer task, start a new one
  when the person opens the app, or by push.
- On iOS, `failure(sent)` tells why a send did nothing. Its `code` is
  `denied` when Live Activities are off for the app, `visibility` when the app
  is not in front, `limit` when too many activities are running, `size` when the
  attributes and state together exceed 4 KB, `encoding` if they cannot be
  written as JSON or the state type differs, `unknown` for an unrecognized
  kind or id, or `unsupported` before iOS 17.
- An update of the app that changes the `state` type cannot draw an older
  activity. It shows the app's name until the next `updateActivity`.

Build the iPhone app from source with `exact build ios --sdk simulator`.
For a device, [sign the development build](AUTHORING.md#sign-a-development-build-for-your-iphone)
with profiles for the app and its `.widgets` extension, or use
`--sdk device --unsigned` for external signing. `exact dev` shows no
activity. An iOS app that declares an origin collection cannot start one yet.

### Put a button in an activity on iOS

On iOS 17 and later, a `button` in the `lockScreen` place or in a region of
`expanded` runs an app source. If the app is closed, iOS starts it in the background.
Name the source with `press` in the entry of `app.json`, and give the button a
literal `name`. `value` is optional and can come from the state:

```json
"live_activities": [
  {
    "kind": "fast",
    "component": "FastActivity",
    "state": "Fast",
    "press": "pressed",
    "preview": { "endsAt": 1798761600000, "done": 0.25 }
  }
]
```

The source must be one that the page names too, in a `resource` or a `send`. Export
it from `app.ts`. It can await a [Swift module of the app](AUTHORING.md), such as one
that sends the press to your server:

```contract
component App:
  mutation noted as shape bool
  action note:
    send noted = pressed("page", "note", "")
  view:
    button "Add a note" press=note

component Controls:
  props:
    done: number
  view:
    button name="note" value=`${done}`:
      text "Add a note"
```

```ts
import { send } from "local/replies";

export async function pressed(activity: string, name: string, value: string): Promise<boolean> {
  return await send({ activity, name, value });
}
```

- The source takes the id of the activity, the `name` and the `value`, and returns
  `unit`, `bool` or `string`. It has 30 seconds. Presses run one after another.
- It runs like [a background task](PACKAGES.md#exactbackground): in the bytecode of
  the app, without a page. An `app.ts` that imports `exact:http` cannot have one, and
  neither can an app with signed updates (`delivery.json`).
- It cannot call `updateActivity`. The activity changes when that Swift module updates
  it, with the next push, or when the page next runs.
- `exact check` refuses a button in the compact and the minimal places, where iOS runs
  none, and a `press` handler, which needs a page. A `link` still opens the app.

### Show a live activity on Android

Android shows each local activity as an ongoing notification. Android 16 can
also show it as a
[Live Update](https://developer.android.com/develop/ui/views/notifications/live-update),
with a short text in the status bar. The component draws nothing there.
Instead, `android` names the field of the state that fills each part:

```json
"host": {
  "android": {
    "notificationChannels": [{ "id": "deliveries", "name": "Deliveries" }]
  }
},
"live_activities": [
  {
    "kind": "delivery",
    "component": "Delivery",
    "state": "DeliveryState",
    "preview": { "place": "Kitchen", "status": "On its way", "done": 0.2, "short": "8 min", "eta": 1766490000000 },
    "android": {
      "channel": "deliveries",
      "title": "place",
      "text": "status",
      "progress": "done",
      "chip": "short",
      "when": "eta"
    }
  }
]
```

| Key | Field of the state | Where it shows |
|---|---|---|
| `title` | A string | The first line. Without it, the `title` of the entry, or the app's name |
| `text` | A string | The second line |
| `progress` | A number from 0 to 1 | A progress bar |
| `chip` | A string | The status bar, on Android 16 and later |
| `when` | A time in Unix milliseconds | The time beside the app's name |

- `exact check android` refuses a name that is no field of the state, or a field
  of another type. A field can be optional; its part is left out while it is
  `none`.
- `channel` is the `id` of one of the
  [notification channels](../contract/reference/APP-JSON.md) of the app, with an
  `importance` above `min`. Without it, the activity uses a quiet channel of its
  own. An update with an alert plays the sound of the channel.
- A locked phone shows only the app's name and the `title` of the entry. Write
  `"visibility": "public"` to show all the parts.
- A tap opens the first `link` in the `lockScreen` view of the component. Write
  its `href` there as a path, such as `/orders`, or as `path("order", id)` with
  string fields of the state. The link cannot be inside an `if`, a `match` or a
  `for`. Without a link, a tap opens the app where it was.
- The first `startActivity` asks for the permission to post notifications on
  Android 13 and later. `failure(sent)` has the code `denied` when notifications
  are off for the app or the channel, `size` when the state exceeds 4 KB,
  `encoding` when it cannot be written as JSON or has another type, and
  `unknown` for an unrecognized kind or id.
- When the person swipes the notification away, the activity ends:
  `exactActivities()` no longer lists it, and a later `updateActivity` fails
  with `unknown`.
- `endActivity` with `"default"` shows the final state for four hours, and with a
  Unix time in milliseconds until then. The person can swipe it away before.
  `"immediate"` removes the notification at once.
- When the person signs out, end the activities of the account with
  `"immediate"`. A notification stays after the app closes.
- An Android app that shows live activities cannot have a collection or take
  signed updates (`delivery.json`) yet.

### Start an activity by push on iOS

A server can ask iOS to start a Live Activity while the app is closed. It
needs the app's push-to-start token and the names of what it starts. Add
`"push": true` to the entry in `live_activities`, and read both with
`exactActivities()`. Both push examples use the `Fast` type and `FastActivity`
component [above](#show-a-live-activity). Add the server's origin to
`grants` in `app.json`, here `"grants": ["https://api.example.com"]`.

```contract
type PushStart = {
  kind: string,
  generation: string,
  shape: string,
}

type Activities = {
  linked: bool,
  frequentPushesEnabled: bool,
  pushToStartToken: string?,
  pushToStartActivities: PushStart[],
}

source savePushStart(token: string, activities: PushStart[]) -> bool:
  url "https://api.example.com/push-starts"
  method "POST"
  body json

component App:
  resource activities = exactActivities() as shape Activities
  mutation saved as shape bool
  derive token = activities.pushToStartToken ?? ""
  action save:
    send saved = savePushStart(token, activities.pushToStartActivities)
  task register when token != "" key=token:
    after(1, save)
  view:
    text (token == "" ? "No token yet" : "Token available")
```

- On iOS 17.2 or later, `pushToStartToken` is a hex string. It can take a
  minute or more to arrive on first launch. It is absent until then and
  while Live Activities are off for the app. The task runs again for each
  new token.
- `pushToStartActivities` has one item for each entry with `"push": true`.
  `shape` changes when a field of the entry's `state` type changes, and
  `generation` when anything that the activity draws changes.
- `frequentPushesEnabled` tells whether the person allows frequent updates.
  iOS asks for them only with `"frequent": true` in the entry.
- The build signs the `aps-environment` entitlement. A development build
  takes pushes from the sandbox server of APNs.

The server sends [a push of type
`liveactivity`](https://developer.apple.com/documentation/activitykit/starting-and-updating-live-activities-with-activitykit-push-notifications)
to the token, with the topic `<bundle id>.push-type.liveactivity`. Copy an
item of `pushToStartActivities` into `attributes`. On iOS 18 or later,
`"input-push-token": 1` in the start requests a token for later updates.
Omit that key on iOS 17. `state` holds every field of the
state type, with `null` for an absent one.

```json
{
  "aps": {
    "timestamp": 1767052800,
    "event": "start",
    "input-push-token": 1,
    "attributes-type": "ExactActivityAttributes",
    "attributes": {
      "kind": "fast",
      "generation": "<generation>",
      "shape": "<shape>"
    },
    "content-state": {
      "shape": "<shape>",
      "state": { "endsAt": 1767078000000, "done": 0 }
    },
    "alert": { "title": "Fast started", "body": "7 hours to go" }
  }
}
```

In `exact test`, give each field that the app declares except `linked`.

```contract-test
answer fetch "https://api.example.com/push-starts" with 200 true
test "The server gets the push-to-start token"
  answer source "exactActivities" with {"frequentPushesEnabled": true, "pushToStartToken": "a1", "pushToStartActivities": [{"kind": "fast", "generation": "g", "shape": "s"}]}
  clock +10
  expect fetch "https://api.example.com/push-starts" method POST times == 1
```

### Update an activity by push on iOS

For an entry with `"push": true`, read `activities[].token` from
`exactActivities()` whether the app or a push started the activity.
Once the server has this token, it can update or end that activity while
the app is closed. This example sends the server the id, token and state
shape for one fast.

```contract
type PushStart = { kind: string, generation: string, shape: string }

type Running = {
  id: string,
  kind: string,
  activityState: string,
  token: string?,
}

type Activities = {
  activities: Running[],
  pushToStartActivities: PushStart[],
}

source saveActivity(id: string, token: string, shape: string) -> bool:
  url "https://api.example.com/activities"
  method "POST"
  body json

component App:
  resource activities = exactActivities() as shape Activities
  mutation saved as shape bool
  derive fast = first(activities.activities.slice(0, 32).filter(a => a.kind == "fast" && a.activityState == "active"))
  derive id = match fast { case some(a) => a.id, case none => "" }
  derive token = match fast { case some(a) => a.token ?? "", case none => "" }
  derive start = first(activities.pushToStartActivities.slice(0, 32).filter(a => a.kind == "fast"))
  derive shape = match start { case some(a) => a.shape, case none => "" }
  action save:
    send saved = saveActivity(id, token, shape)
  task register when token != "" && shape != "" key=token:
    after(1, save)
  view:
    text (token == "" ? "No token yet" : "Token available")
```

The token is absent until ActivityKit issues it. The task sends each new
hex token to the server. Replace the previous token for that id. An entry
without `"push": true` has no token.

Send the push to this token with the same topic and push type as for a start.
Use the `shape` from the installed app and include every field of the state.
Set `timestamp` to the current Unix time in seconds. Here the progress bar
is halfway through a seven-hour fast.

```json
{
  "aps": {
    "timestamp": 1767065400,
    "event": "update",
    "content-state": {
      "shape": "<shape>",
      "state": { "endsAt": 1767078000000, "done": 0.5 }
    }
  }
}
```

To end the activity, set `event` to `end` and include its final state.
An optional `dismissal-date` gives the Unix time in seconds when iOS should
remove the activity from the Lock Screen. Use a later `timestamp` for each
push so iOS can ignore updates that arrive out of order.

On macOS, Android and Linux, and in an iOS app that declares an origin
collection, both tokens are absent and `pushToStartActivities` is empty. Linux
refuses an app that also calls a URL source, and Windows refuses `exactActivities()`.
`exact dev` reads neither token, and a prebuilt host pack refuses an app
with `live_activities`. Run `exact build ios`.

To test registration, supply the id and token of a running activity.

```contract-test
answer fetch "https://api.example.com/activities" with 200 true
test "The server gets the update token"
  answer source "exactActivities" with {"activities":[{"id":"one","kind":"fast","activityState":"active","token":"a1"}],"pushToStartActivities":[{"kind":"fast","generation":"g","shape":"s"}]}
  clock +10
  expect request POST "https://api.example.com/activities" {"id":"one","token":"a1","shape":"s"}
```

## Read a game world

On a website that mounts a game, `exactSurface("world")` reads the HUD
that the game publishes, and `exactCanvasPerformance("world")` reads the
pixel size of its canvas. The argument is the world's name under `worlds`
in `app.json`. See [mount a built
game](../web/AUTHORING.md#mount-a-built-game).

## Sign in to an account

`exactAccount()` reads the signed-in account, and `exactSignIn()` and
`exactSignOut()` sign the person in and out.

- On the web, add a `web` entry to the `auth` block in `app.json`. Use a
  public OAuth client on a static site, or a cookie session with a backend
  that holds the tokens. See [Sign in on the
  web](../docs/site/pages/sign-in.md#sign-in-on-the-web).
- On Android, the app needs an `auth` block with `userInfoEndpoint` and a
  private scheme callback. Sign-in lasts for the current activity. The app
  can show who is signed in, but it cannot open account collections or
  send the access token. See [Sign in on
  Android](../docs/site/pages/sign-in.md#sign-in-on-android).
- On iOS, macOS and Linux, the app needs an `auth` block with
  `"kind": "oauth2-pkce"` and an account-partitioned origin collection.
  All three also take [`"kind":
  "password"`](../docs/site/pages/sign-in.md#sign-in-with-a-password).
  On macOS, sign-in is [unverified for
  distribution](../docs/site/pages/sign-in.md#try-sign-in-on-macos). See
  the [Notes example](../docs/site/pages/notes.md).

## Not available

`exact check` refuses `exactMIDI()` and `exactTransport()` on every
target. On standalone iOS, macOS, Android and the web, install
[the audio module](AUTHORING.md#schedule-short-sounds) for short timed
sequences and [the microphone module](AUTHORING.md#hear-the-microphone)
for live samples. On standalone iOS, Android and the web,
[the MIDI module](AUTHORING.md#read-notes-from-a-midi-keyboard) reads
the notes of a keyboard.
