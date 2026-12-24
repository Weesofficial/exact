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

| Built-in | Web | iOS | Android | macOS | Linux |
|---|---|---|---|---|---|
| `exactTime`, `exactViewport`, `exactPage` | Yes | Yes | Yes | Yes | Yes |
| `exactDelivery` | Build fields | Yes | Build fields | Build fields | Yes |
| `openURL` | Yes | Yes | Standalone only | Yes | No |
| `share` | Yes | Yes | No | Yes | No |
| `copyText` | Yes | Yes | Yes | Yes | Yes |
| `openWindow` | Yes | Yes | Yes | Yes | Yes |
| `saveFile` | With an app module | No | No | Text only | No |
| `setScheme` | Yes | Yes | Accepted | Yes | Yes |
| [`setLocale`](../contract/reference/docs/contract-grammar.md#formatting-by-locale) | Live standalone pages | No | No | Yes | No |
| `haptic` | Yes | Yes | Yes | Accepted | Accepted |
| `wakelock` attribute | No | Yes | Yes | Yes | No |
| `orientationlock` attribute | No | Yes | No | No | No |
| `video` element | Yes | Yes | Yes | Yes | No |
| `audio` element | Yes | Standalone only | No | No | No |
| Live activities | No | Accepted | Accepted | Accepted | Yes |
| Account sign-in | Yes | Yes | Yes | One window (unverified) | Yes |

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

`exact check` accepts every field below on iOS, Android, macOS and Linux,
but a host returns a fixed value for a field it does not measure. The
tables name the hosts that measure each field. The web refuses a field it
does not provide. For browser behavior, see [Read the browser clock and
color scheme](../web/AUTHORING.md#read-the-browser-clock-and-color-scheme).

### Clock fields

Every host accepts all seven fields of `exactTime()`.

| Field | Type | Value |
|---|---|---|
| `epochAtZero` | `number` | Unix time in milliseconds when `performanceNow()` was 0 |
| `utcOffset` | `number` | Minutes east of UTC |
| `locale` | `string` | Language, such as `"en-US"` |
| `formatLocale` | `string` | Locale for dates and numbers |
| `resolvedLocale` | `string` | Locale of the strings table that `t` reads. Without a table, the device's or browser's `locale` on every host |
| `timeZone` | `string` | Time zone, such as `"Europe/Paris"` |
| `seed` | `number` | Random whole number for each launch on the web and Linux. Always 0 on iOS, Android and macOS |

### Viewport fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `width`, `height` | `number` | All | |
| `safeAreaTop`, `safeAreaRight`, `safeAreaBottom`, `safeAreaLeft` | `number` | Web, iOS, Android, macOS | 0 |
| `keyboardHeight` | `number` | Web, iOS, Android | 0 |
| `prefersColorScheme` | `string` | Web, iOS, macOS | `"light"` |
| `prefersReducedMotion` | `bool` | Web, iOS, Android | `false` |
| `prefersReducedTransparency` | `bool` | Web, iOS | `false` |
| `prefersContrast` | `string` | Web, iOS | `"no-preference"` |
| `screenReader` | `string` | iOS (`"on"` or `"off"`) | `"unknown"` |
| `accessibilityTextSize` | `bool` | iOS | `false` |
| `arrangementAvailable` | `bool` | iOS 27.1 or later | `false` |
| `devicePosture` | `string` | Web, iOS, Android | `"continuous"` |
| `horizontalViewportSegments`, `verticalViewportSegments` | `number` | Web, iOS, Android | 1 |
| `segments` | list of `x`, `y`, `width` and `height` | iOS, Android | Empty. The web refuses it |
| `devicePixelRatio` | `number?` | Web | `none` |
| `displayMode` | `string` | Web | `"standalone"` on iOS, `"browser"` on Android, macOS and Linux |
| `pointer` | `string` | Web | `"fine"` |
| `hover` | `string` | None | `"hover"`. The web refuses it |
| `update` | `string` | None | `"fast"`. The web refuses it |
| `colorGamut` | `string` | None | `"srgb"`. The web refuses it |
| `dynamicRange` | `string` | None | `"standard"`. The web refuses it |
| `gpuTier` | `string` | None | `"unknown"`. The web refuses it |

### Page fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `platform` | `string` | All | |
| `visibilityState` | `string` | Web, Android, macOS | `"visible"` |
| `hasFocus` | `bool` | Web, Android, macOS, Linux | `true` |
| `canShare` | `bool` | Web | `true` on iOS and macOS, `false` on Android and Linux |
| [`pictureInPictureEnabled`](../web/INTERACTIONS.md#float-a-video) | `bool` | Web | `false` |
| `onLine` | `bool` | Web | `true` |
| `navigationType` | `string` | Web | `""` |
| `name` | `string` | macOS (the window's name) | `""`. The web refuses it |
| `persisted` | `bool` | macOS | `false`. The web refuses it |
| `restores` | `number` | macOS | 0. The web refuses it |
| `frozen`, `canShareFiles`, `canSharePictures`, `canOpenFiles`, `iframePartition` | `bool` | None | `false`. The web refuses them |

Because `onLine` is always `true` in a native app, handle a failed request
instead of reading it.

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

See [stage a signed mobile update](../toolchain/guides/app.md) for how a
release reaches the app.

### Release fields

"Refused" means that `exact check` rejects a shape that names the field.

| Field | Type | Value | Refused on |
|---|---|---|---|
| `version`, `buildNumber` | `string` | The installed app or web publication | |
| `production` | `bool` | Whether this is a release build | Android, macOS, Linux |
| `checkStatus` | `string` | Progress of `deliveryCheck()` on iOS, `"idle"` on Linux. Built Android and macOS apps refuse it at launch even though `exact check` accepts it | Web, and iOS without `delivery.json` |
| `staged` | `bool` | Whether another release is ready, on iOS and Linux. `false` on Android and macOS | Web |
| `seq` | `number` | Running release on iOS and Linux. 0 for the embedded app and on Android and macOS | Web |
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

On Android, use the one-argument form in a standalone hybrid app.
`exact check android` refuses `openURL` if the app declares an origin
collection, uses a `canvas` element or has a nonempty `worlds` object in
`app.json`. Use `openURL("app-settings:")` to open the app's settings.

`share(title=, text=, url=, files=)` opens the system share sheet. Use
`text=` for a message or `url=` for a link. On iOS and macOS, you can
also share a picture of a visible element. Give it `id="card"` and pass
`files=["#card"]`. The web rejects any `files=` argument.

On iOS and macOS, `exactPage().canShareFiles` is false even with an
`fs.read` grant. The host check rejects a literal `app:/` path in
`files=`. If a computed value produces a path at run time, the host
refuses the whole request, including any text or pictures.

This example runs on the web, iOS and macOS.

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

## Copy text

`copyText(text)` writes plain text to the clipboard after the action
completes. Add the `clipboard.write` grant to `app.json`. The app does not
need to list `@exact/clipboard`.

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
  scene. Any other iOS app opens the route in the current window. See
  [Build the app](../docs/site/pages/platforms/ios.md#build-the-app).

## Save a file

`saveFile` has two forms.

- **Text.** `saveFile("export", text=draft, suggestedName="Note.md")` shows
  a save sheet in a standalone macOS app with the `"fs.write doc:/"` grant.
  See [Export a text file](../docs/site/pages/platforms/macos.md#export-a-text-file).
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
web, set `app.id` in `app.json`. Android accepts the command and keeps
following the system. See [Light and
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
origin collection or has a nonempty `worlds` object in `app.json`. On iOS,
it also refuses `wakelock` if the app has both a `canvas` element and a
`data/Cargo.toml` file.

## Lock the screen orientation

In a standalone iOS app, set `orientationlock` on an element to request
an orientation while the element is displayed on a visible route. iOS
can decline to rotate.

```contract
component App:
  view:
    column orientationlock="portrait":
      text "Scan the code"
```

`"portrait"` and `"landscape"` each allow both rotations. Add `-primary`
or `-secondary` to pick one. `"natural"` requests upright portrait.
`"current"` keeps the orientation the screen has when the request begins.
If iOS hasn't reported one yet, Exact waits for the first reading.
`"any"` adds no restriction. Hiding the element, removing it or setting
`"none"` withdraws the request.

Requests can only narrow the orientations the app and device allow.
On iPhone, `orientation` in `app.json` limits that set. On iPad, the app
allows all four orientations by default. If no allowed orientation
satisfies every visible request, the app ignores the requests until
the conflict clears.

If `app.json` sets `orientation` to `"landscape"`, `exact check` rejects
the portrait example above with `orientationlock-outside-manifest`.

Put the request on the screen content. If you write `orientationlock`
inside a `dialog` or popover in the same component, `exact check` reports
`orientationlock-in-top-layer`. If a child component makes the request
there, Exact ignores it.

`exact check ios` also refuses `orientationlock` in the same apps where
it refuses [`wakelock`](#keep-the-screen-on).

## Play video and audio

Add `controls=true` to a `video` element to show playback controls on the
web, iOS, Android and macOS. If the app declares an origin collection,
`exact check macos` requires you to omit `controls` or set it to the
literal `false`. On iOS, macOS and Android, remote videos use `http` or
`https` URLs, and bundled video files must be `.mp4` or `.m4v`. A video
can also play a file that native code in the app put in its
`app:/data/`, `app:/cache/` or `app:/tmp/` folder, such as
`app:/data/movie.mp4`. On iOS, `audio` can too. Save the file before you
set `src`, because saving it later does not start the player.

```contract
component App:
  view:
    video src="https://example.com/movie.mp4" controls=true
```

`volume` goes from 0 to 1. `playbackRate` is the speed, and iOS, macOS
and Android keep it between 0.25 and 4. `currentTime` is a position in
seconds. The video jumps there each time the value changes.

The web also accepts `poster`, `preload`, `crossorigin`, `controlslist`,
`disableremoteplayback`, `disablepictureinpicture`, `preservesPitch` and
`playbackVisibilityThreshold` on `video`. `exact check` refuses them for
iOS, macOS and Android, except that iOS and macOS accept the literal
`disablepictureinpicture=true`.

The `audio` element plays sound on the web and in standalone iOS apps.
On iOS, bind `src`, `paused`, `autoplay`, `loop`, `muted`, `volume` and
`playbackRate`. Omit event handlers and either omit `controls` or set it
to the literal `false`.

### Keep listening in the background on iOS

By default, leaving the app pauses playback. To keep audio playing in
a standalone iOS app, include these settings in `app.json`. Choose
`playback-mix` instead of `playback` to mix with other apps.

```json
{
  "audio_session": "playback",
  "host": { "ios": { "backgroundModes": ["audio"] } }
}
```

These settings cover every `audio` element. On each `video` that should
keep playing, also set `audiovisualBackgroundPlaybackPolicy`. Bind it
to a switch to let the listener choose.

```contract
component App:
  state background = true
  action changeBackground(on: bool):
    background = on
  view:
    column:
      video "assets/clip.mp4" controls=true paused=false audiovisualBackgroundPlaybackPolicy=(background ? "continuesIfPossible" : "pauses")
      input type="checkbox" switch checked=background change=changeBackground aria-label="Background playback"
```

Only `continuesIfPossible` requests background playback. Muted and
zero-volume players pause. Both `automatic` and `pauses` keep the default.
These settings do not guarantee lock screen controls. On the web the
attribute has no effect. Omit it on Android and desktop hosts.

## Show a live activity

A live activity shows the state of a task, such as the next train, outside
the app. Declare each kind under `live_activities` in `app.json`, with the
component that draws it and the shape of its state. Start, update and end
an activity with `startActivity`, `updateActivity` and `endActivity`, and
read the running activities with `exactActivities()`. Linux shows each
local (non-push) activity in a desktop window. The [Caltrain
example](../apps/caltrain/app.contract) uses all four.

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
  A macOS account app has one window, and its sign-in is [unverified for
  distribution](../docs/site/pages/sign-in.md#try-sign-in-on-macos). See
  the [Notes example](../docs/site/pages/notes.md).

## Not available

`exact check` refuses `exactMIDI()` and `exactTransport()` on every
target.
