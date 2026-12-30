# What the beta does not do

This list binds as [`RULES.md`](RULES.md) does. It comes from
[LLP 1207](../llp/1207-refocusing-exact3-around-shipped-apps.rfc.md) (as amended 2026-12-04),
[LLP 1208](../llp/1208-ibex3-and-the-three-language-data-layer.rfc.md), and
[LLP 1209](../llp/1209-substantive-apps-production-program.rfc.md), which say why each line is
here.

The beta is done when a machine without `rustc` installs the versioned `exact` toolchain, builds and
verifies two real apps for the web, iOS and Android, and delivers a signed update and a rollback to
physical devices (LLP 1207 D5). The two apps are the shop benchmark and an authenticated, offline
Notes app with TypeScript logic (on `ibex3`), a declared collection (on Exact's store) and device
packages (D1, D3, D4). Two in-tree games on the same three platforms are held to the same bar, while
continuing game capability work in parallel (D9).

Those apps and games set the bar for the release. They do not limit what may be built: a feature
that people ask for is built when they ask (see [Adding scope](#adding-scope)).

## Adding scope

A change that takes a line off this list, or builds what a line defers, says in its commit message
which of these it is:

- **A trade.** It names the line of work that moves behind it.
- **A waiver.** The owner of the project waives the trade, and the message says so.
- **A request.** Somebody asked for it, and it is something Exact should have eventually. The owner's
  standing waiver of 2026-12-23 admits it now, whatever phase this list or an LLP names for it. The
  message says that it answers a request, and the pull request links it. The change updates the entry
  below that deferred it.

Without one of the three, a reviewer refuses the change. The standing waiver settles only the timing:
the design, its checks and P9 apply as to any other change, and an entry that gives a reason other
than the beta still needs that reason answered.

## Platforms

- **tvOS app host.** It follows the beta. Keep shared code compiling
  where it compiles today. The owner waiver of 2026-12-13 permits only the
  tvOS scorekeeper to use the shared runtime without a shipping app,
  plus its focused checks. Other work and checks specific to this host remain deferred.
  The macOS and Windows waivers below cover staged app-host work.
  - **watchOS companion app.** `exact build ios` embeds it. The owner waivers of
    2026-12-23, for this app and for requested improvements, cover the rest of
    [LLP 1126.002 §4](../llp/1126.002-the-watch-app-and-its-live-driver.rfc.md#4-stages)
    and its focused checks. The waiver includes live heart rate from
    `watch-workout` to an open iPhone page using `watch-pulse`.
    Its consumers are apps that ask for a watch app, the
    watch entry of `apps/caltrain` and an authenticator app. The target for iOS `apps/hello` is +0 B (P9). The waiver
    leaves tvOS and the beta release criteria unchanged.
- **Linux desktop alpha.** An owner waiver on 2026-12-14 admits staged Linux desktop
  work and its focused checks. The first target is Ubuntu x86-64 with `apps/notes`
  ([LLP 1231 §5](../llp/1231-linux-host-on-the-flipper-one-panel.rfc.md)).
  The owner waiver of 2026-12-23 for requested improvements covers GTK
  `keydown` actions, explicit view stops with `tabindex=0`, and one Tab stop,
  arrow keys and focus recovery in toolbars and grids.
  LLP 1231.000 requires authoring and installation away from the build tree. The beta release criteria
  stay unchanged. Full desktop qualification still follows LLP 1209.010 D3.
- **Direct3D 12.** Games reach Metal, Vulkan and the web's command ring first (D9). Last commit
  holding the retired `gpu/d3d12` code: `9b7ab6c51`.
- **Android controls drawn or native beyond the settled set.** Text input, system dialogs, sheets,
  pickers, `WebView`, haptics, predictive back, dynamic colour and scroll physics are native; boxes,
  text, lists and painted visuals are drawn. Each remaining control is decided by measurement on a
  current and an older phone (LLP 1207 section 5, Q2), not before.

## Substrates

- **A second shipping UI engine.** One `Engine` implementation ships. Exact 3 ships `engine/core`
  (LLP 1190) and its coupled `layout/`/`text/` solvers (LLP 1186) as that single engine (LLP 1207
  D2, Q1). `engine/interim`, `engine/calls`, `engine/images` (last commit: `3b1af2b9c~1`),
  copied `runner/` (`exact-runner`, last commit: `2f5908b85~1`, LLP 1230), vendored
  `vendor/taffy/` (last commit: `5c8282d74~1`), legacy `engine/host/` (`f12195262~1`),
  standalone `svg-filter/` (`b29c9c664~1`), standalone `textflow/` (`5421b1b9a~1`), and
  unshipped `scene/focus/` (`6bba7da87~1`) are retired. `kernel/` holds schema, style and
  table data. See `vector/tests/convergence_boundaries.rs` for the boundary checks.
- **A second shipping Web host.** `web/` (`exact-static-web`) is the single shipping Web compiler
  and runtime (`LLP 1241`). Last commit holding the retired copied exact2 web stack (`host/web-js/`,
  `host/web/`, `host/web-capabilities/`, `markdown/editor/`, and exact2-only `tools/browser/`
  scripts): `8f99fc310` (shared `web/serve/`, `web/motion/`, `store/collection-host/typed-slab.js`,
  `modules/web/`, and `tools/browser/` browser/schema/test helpers remain).
- **Personal pages rendered for a request** (LLP 1153.004, LLP 1207 D8). The owner waiver of
  2026-12-23 covers anonymous request documents, without scripts or taken over by the browser
  with their answers. Request pages that read an account remain deferred, and so do documents
  without scripts that read the viewport, the clock, persisted state or a timer.
- **Further investment in Thin Hermes** (`js/hermes`, `js/hermes-sys`, `tools/hermes-thin`). Retired
  in favor of `ibex3` behind `js/api` (LLP 1207 D3, LLP 1208).
- **The earlier custom JavaScript prototype** (`js/vm`, `js/builtins`, LLP 1189) and W3 interim
  QuickJS-NG runtime (`js/runtime`). Retired in favor of `ibex3` (D3). Last commit holding the
  retired `js/` VM prototype and `js/runtime` code: `7970ef605`.
- **A new unlinked speculative crate** outside the committed shipping paths (`engine/core` +
  `layout/`, `ibex3` + `TypedSlab`, Exact's store, and `game/` + `gpu/`). Last commit holding the
  retired copied `data/` (`exact-data`) composer crate and unused `secrets/broker` feature:
  `72d12feec` (live `data/crypto/`, `data/actor-api/`, `data/seam/`, and `data/storage.d.ts` remain).
  The owner's standing waiver of 2026-12-23 for requested features admits `uniform/`, a renderer
  that an app may choose for the same picture on every platform (LLP 1172.023.007). No app links it
  until step 3 of that document, where `apps/shop` does. The platform's drawing stays the default.
- **SQLite in an app.** `store/sqlite` is the yardstick Exact's store is measured against and an arm
  of the power-cut rig. No app links it (D4). Exact's own store at SQLite-comparable binary size
  (~800–880 KB) is accepted without a separate beta size-cut track. Last commit holding the retired
  unlinked `store/raw-sqlite` crate: `72d12feec`.
- **Sync server expansion** (`sync/`), until an in-tree app uses a collection end to end on a phone
  (D4). Last commit holding the retired `sync/` code: `93d82574383cf89da8879e1b4608c3a7ebb53dd3`.
- **Secondary orders and counted prefixes in the collection engine.** `store/collection` holds one
  order per collection and is not a many-index query engine (LLP 1203 D1; D4). Last commit holding
  the retired `store/collection-slice` code: `0338d41869ead72d036025a7b58f351528f6e558`.
- **Rekey on confirmation.** Keys are drawn on the client, so server-assigned rekeying and alias
  maps are not needed (LLP 1203.000; D4). Last commit holding the retired `store/collection-slice`
  code: `0338d41869ead72d036025a7b58f351528f6e558`.
- **The resident bound and its overflowed state.** No beta app consumes a bounded resident
  collection snapshot or its `Overflowed` state (D4). Last commit holding the retired
  `store/collection-slice` code: `0338d41869ead72d036025a7b58f351528f6e558`.
- **Stateful `explore/` JS-heap checkpointing.** `LLP 1192` actor schedules remain on the hostless
  door explorer + `store/faults` (LLP 1208 D3).
- **Certified `.ibx.ts` native C11 leaves and Rust-to-`.ibx.ts` crate migrations.** First-party Rust
  crates stay pure Rust, and any `.ibx.ts` native leaf proposal waits until after Beta and
  `LLP 1208` S2 under a consumer-backed Spec (`LLP 1208.000` D1–D3).
- **Live replacement of app Rust data crates** (`LLP 1029.000`, superseded by `LLP 1229`). Ordinary
  app iteration uses Contract and TypeScript (`ibex3`); optional custom app Rust crates iterate via
  hostless `cargo test` and incremental rebuilds, and in-process native `dylib` patching is not
  built. Whole-instance save-carrying reload for Rust games remains on the game track (`LLP 1183.009`, `LLP 1229`).

## Authoring and verification

- **Kept secrets from TypeScript** (LLP 1172.009.000 D1–D6,
  LLP 1209.001 D1). The owner waiver of 2026-12-23 covers `exact:secrets`
  for the phone and watch entries of an authenticator app, including
  compiler checks and hostless testing. Each host refuses the import
  until qualified under D5. Stateless calls may read eligible `secret.keep`
  names. Only a one-shot `send` may write or
  remove them. Under the same waiver a session actor in a standalone iOS or
  macOS development app without a collection may read, write and remove them
  in any turn once its module has loaded. Sign-in and header credentials stay with the account door.
  watchOS allows only reads, and the web is excluded.
- **Compile-time selection of `page.platform` beyond views, values, actions and packages** ([LLP 1258.003 D4](../llp/1258.003-button-sizing-layered-shadows-and-admission-parity.rfc.md)).
  The owner waiver of 2026-12-23 covers the arms of an `if`, the alternatives of a
  value, and the images and packages that only those arms use: a named target leaves
  out what it never shows or runs. The same waiver covers the watch entry.
  A comparison passed as a prop, a widget and a live activity keep both arms.
- **Verification-only syntax in ordinary app source** (`Id<T, carrier>`, `parseId`, `formatId`;
  LLP 1196). It stays opt-in until real apps show it earns its place (D6).
- **A second primary authoring surface.** Contract is the primary surface (LLP 1207 D6).
  Screens written in a compiled language wait for a screen that Contract cannot express
  ([LLP 1279.001](../llp/1279.001-screens-in-a-compiled-language.rfc.md)).
- **New proof layers.** Lean proofs of asynchronous behaviour (LLP 1172.024 step 6), the
  multi-executor spine of LLP 1201 over engines that do not ship, and properties that only an
  unlinked substrate reads wait until every seeded real-world defect class fails closed on the
  shipped paths (D7).

- **Android linked expression records** (LLP 1172.014 E2, E7). The beta waiver covers only the iOS release producer and its build-specific update check.

## Packages

- **More than the beta's packages.** The beta ships the locked 16 consumer-derived packages
  ([LLP 1209.003](../llp/1209.003-beta-packages-lifecycle-and-external-distribution.rfc.md) D1,
  amending LLP 1207 D5), each qualified on the web, iOS and Android on a device (or an explicit
  schema-declared refusal on the web). Any additional beta package requires a recorded trade or
  waiver. A package directory that is a schema and a reducer double with no native code is not a
  package. The owner waiver of 2026-12-23 admits `@exact/in-app-browser` for
  the food log's source links. The owner waiver of 2026-12-24 admits
  `@exact/location` for a transit app that lists the stations near you. It
  reads the position once while the app is open; following movement, regions
  and background location stay deferred. The owner waiver of 2026-12-23 for requested improvements
  admits `@exact/contacts` for invites and transfers in a wallet app; reading or writing the address
  book stays deferred. Last commit holding the 49 retired schema-only stub package directories: `700ac3ab9`.

## Recorded beta waivers (2026-12-04, amended 2026-12-23)

- **`@exact/login-item`** (LLP 1172.008.000, owner waiver of 2026-12-23 for requested improvements). On macOS 13 and later, an app can offer Open at login, open Login Items in System Settings and tell whether it launched at login. On Windows the same waiver covers per-user startup for portable executables and hidden startup for tray apps.
- **`local/face-tracking`** (LLP 1172.008.003, owner waiver of 2026-12-23 for requested improvements). The owner released on-device iOS face weights and head and eye rotations for a native avatar renderer. The waiver also covers the Android example for app-supplied frames.
- **`@exact/barcode-scanner`** (LLP 1172.008.000 §3.5, owner waiver of 2026-12-23 for requested improvements). An app can show the back or the front camera in its page, receive the codes in the picture and list the formats that the device reads on iOS, macOS, Android and the web. The owner released barcode and text recognition and face detection in still pictures in `@exact/vision` on iOS and macOS and face detection in still pictures on Android under the same waiver. The owner also released `cropImage` for visitor photo uploads on iOS, macOS and the web. Telling whose face it is stays out.

- **`@exact/shader`** (LLP 1181, owner waiver of 2026-12-23 for requested improvements). An app can draw one WGSL fragment shader in a canvas on the web and Android. The same waiver releases still and moving shaders on iOS and macOS. Textures as inputs, several passes and compute stay out.

- **`@exact/language-model`** (LLP 1133.016). The owner waiver of 2026-12-23 releases on-device availability and one cancellable foreground prompt on iOS, macOS and Android. It also releases explicit model downloads on Android.

- **`@exact/calls`** (LLP 1172.008.003 D2, owner waiver of 2026-12-23 for requested improvements). An iOS app with a call transport can register with PushKit at launch and receive incoming calls and CallKit actions. Outgoing calls and mute stay out.
- **`@exact/translation`** (LLP 1172.008.000 §3.7, owner waiver 2026-12-23). Sentence cards can read language availability, request a download on a press and translate with installed languages on iOS and macOS 26 or later.

- **`@exact/passkeys`** (LLP 1133.011, requested 2026-12-25). An app can register a passkey, sign in with it and derive a secret on iOS, macOS, Android 14 and the web. The owner waiver of 2026-12-23 covers reporting account name changes, preferring immediately available credentials and returning typed failure details. Conditional sign-in, security keys on Apple's systems, `largeBlob` and earlier Android stay out.

- **`@exact/local-network`** (LLP 1133.036, the owner's standing waiver of 2026-12-23 for requested features). A companion app can find its device by the service that it announces on iOS, macOS, Android and Linux, and talk to it in plain HTTP from `app.ts`. On Linux the request comes from a module of the app. Announcing a service and Windows stay out.

- **`@exact/bluetooth`** (LLP 1172.008.000 §3.6, owner waiver of 2026-12-23 for requested improvements). A page can find peripherals by service, follow a characteristic's notifications and make acknowledged writes on iOS and Android while the app is visible. Background use, characteristic reads, pairing and the other hosts stay out.

- **`@exact/app-icon`** (LLP 1163, the owner's standing waiver of 2026-12-23 for requested features). A person can choose the app's icon on Android and standalone iOS from the icons that `app.json` lists. On macOS, the web, Linux and Windows, `appIcon()` answers `available = false`. The chosen icon in Recents stays out.
- **`@exact/sensors`** (LLP 1172.008.000 §3.6, the owner's standing waiver of 2026-12-23 for requested features). A page can follow the angle and status of a hinge on iOS and Android. Motion, steps and altitude stay out.

- **`@exact/dictionary`** (LLP 1172.008.000 §3.7, the owner's standing waiver of 2026-12-23 for requested features). Study cards can check for a definition and show it in the system dictionary on iOS and macOS. Android, the web, Linux and Windows stay out, because they have no system dictionary to open.

- **The Car App Library service of an Android app** (LLP 1172.008.003, owner waiver of 2026-12-23 for requested improvements). A charging app can name a Kotlin service of its module in `host.android.carAppService`, and the host checks who binds it. Car screens written in Contract and CarPlay stay out.

- **`@exact/maps`** (LLP 1172.008.000 §3.6, owner waiver 2026-12-23). The places directory can set the camera, read settled bounds and draw routes and areas under tappable markers on iOS and macOS with MapKit, on Android with MapLibre Native and on the web with MapLibre GL JS. The Google Maps provider for Android stays out. Markers can show pictures of the app and give way to each other. The owner released clustered GeoJSON points on all four hosts. The owner released `map-user` on all four hosts for a position, accuracy and heading supplied by the app. MapKit offers its map types. The owner also released bottom camera padding for MapKit, MapLibre Native and both web maps.

- **Workspace routes** (LLP 1172.011 §1, LLP 1212.002 D3). The panel
  granted a narrow beta waiver on 2026-12-19 pending owner ratification.
  On every host, two capture patterns may overlap in a table of plain
  literals and untyped captures. The earlier row must hold
  the literal at the first literal versus capture position. It owns the
  shared URLs. Redirects and static pages remain excluded.

- **Web session admission** (LLP 1172.025 A2a). Granted on 2026-12-19
  under the owner's delegation, pending ratification. The CLI and session
  implementers may start a web session from the development publication
  and defer engine admission until an operation needs it. This covers
  interactive sessions only.

- **Authored web tests** (LLP 1172.025.000 §1.1). The owner waiver of
  2026-12-23 covers browser tests with launch settings, stored values, pointer,
  key, clipboard, file and drag input, replies to HTTP requests and calls, the
  clock, reloads and checks of the app's state on one development publication
  per app.

- **Declared HTTP refusal codes** (LLP 1172.000 E16). The panel granted
  this beta waiver and renewed it on 2026-12-20, pending owner ratification.
  A source can name one fallback field after `reason`. An `api` can set the
  default. The owner waiver of 2026-12-23 for requested improvements covers
  a JSON Pointer to a nested field. Automatic field selection remains
  deferred.

- **Local iPhone development signing** (LLP 1242 D3, LLP 1246 §3).
  The panel granted this beta waiver on 2026-12-19, pending owner
  ratification. It authorizes the Apple toolchain to sign a separate
  development build on macOS with an explicitly supplied identity and
  profile. The owner waiver of 2026-12-23 releases one development profile
  per bundle for WidgetKit, share and compiled iOS extensions. It also releases
  installation, launch and live Contract saves for `exact dev ios --phone`
  on a registered development device (LLP 1199 D3). Shop’s native modules
  are the beta consumer. Physical iPhone verification is pending. Account
  access, automatic provisioning and device registration remain outside
  this waiver.

- **Settings row reordering** (LLP 1215.004 D3). The owner waiver of
  2026-12-23 covers moving a string-keyed row within one grouped section
  on iOS and the web. Other sections stay fixed. It also covers moving the
  selected rows of a virtualized list together on iOS and macOS (D5), and
  moving a tile of a mounted grid on iOS, Android and the web (D4). The same
  waiver covers Option-drag to copy a row within a virtualized list on macOS
  and moving a clip within a virtualized strip on iOS and macOS (D4).

- **HTTP from a stateless TypeScript mutation** (LLP 1209.001 D1).
  The owner waiver of 2026-12-23 covers text, headers, binary bodies and
  bodies read from an app file, and replies written to one (LLP 1185.002 D4),
  on iOS, macOS, Android, Linux and Windows.
  A Contract action may `send` a
  non-durable mutation whose TypeScript source uses `exact:http` only
  for origins in the app's `net.fetch` grants. The engine never retries
  the write automatically. The waiver ends when an actor can own request
  issuance and recovery. Move the same `exact:http` import into the actor
  and app code that reconciles before retrying will keep working.

- **One TypeScript data actor per session between navigation resets** (LLP 1192 D1,
  LLP 1209.001 D1). The panel granted this beta waiver on 2026-12-19,
  pending owner ratification, for the session client port. It covers one
  actor in ordinary standalone iOS and macOS development apps. The owner
  waiver of 2026-12-23 lets 1 to 32 sources share that actor, and
  `exact test` runs it.
  The owner also released shared in-memory state and grant-scoped
  `exact:http` fetch in single-window iOS and macOS account development apps. The account host retires the actor on a change
  of login and keeps it across a token refresh.
  The Apple worker retains its realm from first use until navigation
  resets, the session ends or code changes. Apps without a host login must reset
  navigation on every account change. Changing only the user in state
  or following a guard redirect to login leaves the client intact.
  Neither `exact check` nor `exact build` can detect a missing reset.
  Release for iOS and macOS stays closed until the owner decides whether this
  contract protects users and the client passes qualification on a physical iPhone.
  The owner waiver of 2026-12-23 covers eight asynchronous requests at
  a time under the actor’s `net.fetch` grants. In standalone Apple development
  apps the owner also released incremental response reads for chat replies.
  Readers from `exact:fetch` share the eight slots with `exact:http`.
  The same waiver covers `setTimeout`, `setInterval` and the two calls that
  clear them, with at most 256 timers waiting in one actor. It also covers the
  web's `WebSocket` under a `net.websocket` grant, with at most eight sockets
  open in one actor and 1 MiB in one message.
  The same waiver opens the actor to the web, in development and release
  builds, with the same limits. The owner also released computed package
  keys in confined actors on iOS and macOS and in `exact test` under the
  waiver of 2026-12-23 (LLP 1192.001 D2). Android remains closed.
  Under that waiver the owner also released streaming source results.
  Actor resources can return async iterators on the web, in standalone iOS
  and macOS development apps and in `exact test` (LLP 1209.001 D1).
  Other new globals, durable state and heap migration remain deferred.

- **Foreground-started iOS location recording** (LLP 1207 D8, LLP 1172.008.003 D2,
  LLP 1266.003 D2). Granted on 2026-12-19 under the owner's delegation,
  pending ratification before shipment. The modules and Apple builders
  admit the paired grants for the port of a shipped track recorder under
  When In Use authorization. The owner waiver of 2026-12-23 releases
  relaunch: a provider granted `app.launch` may rejoin a recording that
  the user started. It also admits the paired grants on Android, where the
  app approves the location service itself. Always access and background
  starts remain deferred.
  A report of 2026-12-22 covers a physical iPhone with iOS 27.2.1: it
  recorded a simulated route for 14 minutes while locked. After a kill, iOS
  started the app again within 3 to 4 seconds, but that build had no
  `launch()` and recorded nothing until the app was opened. Resuming from
  `launch()` has run on a simulator only. The two-hour run with real
  movement and a resume on a locked iPhone remain to be qualified. Withhold
  the support announcement until D7 passes and revert the waiver at beta
  exit if that evidence is missing.

- **Web sign-out continuation** (LLP 1172.009 E5). The panel granted a
  beta waiver under the owner's delegation on 2026-12-20, pending
  ratification. After confirming local sign-out, only the initiating tab
  may follow a destination on the account origin. The account server
  controls any onward redirect to the provider.

- **Routed cookie sessions and persisted drafts** (LLP 1172.009 E5, E15).
  Granted on 2026-12-18 under the owner's delegation for this backlog run,
  pending the owner's ratification. Refuse `persist` on routed web pages
  with an account operation until restoration can prove that the draft
  belongs to the confirmed login. A draft can contain a private reply.

- **Inline SVG on Apple hosts** (LLP 1177.019 §2). The owner waiver of
  2026-12-23 covers literal affine transforms on UIKit and AppKit, and
  local static clips and opaque white geometric masks on UIKit. A shipping
  app port uses 369 clip paths. The owner released local static linear and
  radial gradients on UIKit on 2026-12-23. The standing waiver of the same
  day admits transitions and a bound dash offset on UIKit, and keyed loops
  on UIKit, AppKit, Android, Linux and Windows, which were requested. It also admits a transition of
  `stroke-dashoffset` on Android. Other motion on the other hosts,
  keyframes in a drawing, computed lists on its elements, external
  references, bounding-box content units, translucent masks, repeated
  gradients and focal points remain outside this subset.

- **Mutation failure handlers** (LLP 1217.000 D4, LLP 1172.013 E11), granted 2026-12-18 under the owner's delegation, pending ratification.
  The waiver covers `on failed(e)` on mutations.
  The owner waiver of 2026-12-23 also releases `key=` on parallel sends,
  `pending(m, key)`, the optional second parameter in `on failed(e, key)`, the
  answer as a parameter of the `then` action, and `then` on parallel mutations,
  whose action takes the reply and that key.
  Cancellation arms and sending the same mutation from its handler remain deferred.

- **Standalone calendar labels** (LLP 1172.011 E1). The owner waiver of
  2026-12-23 covers month and weekday names in the selected format locale
  for calendar menus and column headings.

- **Live number styles on the web** (LLP 1172.011 E1 and E10). The owner
  waiver of 2026-12-23 covers live `formatNumber` calls in the default
  `en-US` locale with currency, compact, decimal and percent styles.
  Decimal and percent accept a literal fraction digit count.
  The next entry covers other locales. The contributor reports a shipping
  app that displays changing prices, percentages and compact counts. The
  app is unnamed and unverified. The Contract reference uses currency and percent
  in its [dashboard pattern](../contract/reference/docs/patterns/dashboard/app.contract)
  and [money recipe](../contract/reference/docs/recipes/money.md).

- **Formats in the app's language** (LLP 1060 §2). The owner waiver of 2026-12-23 covers
  `formatDate`, `formatDateRange`, `formatDay`, `formatDuration`, `formatTime`, `formatNumber` and
  `relativeTime` with string
  tables on every host and in live web pages. A weekly chart names its bars in Japanese with
  them, and a reading streak its first and last day. `formatNumber(bytes, "file")` answers a
  request from an app with offline downloads, and `formatDuration` one from a chart of time spent
  reading. `relativeTime` answers one from a list of cards due for review.

- **Manual iOS update checks** (LLP 1207 D8, LLP 1172.014 E8), granted 2026-12-18 under the owner's delegation, pending ratification.
  The food log settings screen can call `deliveryCheck()` when the app
  links signed delivery. It reads the result through `exactDelivery()`.
  The host keeps the installed origin and the next-launch policy.

- **Request counts and header presence in authored tests** (LLP 1172.025.000 §1.1). Granted on
  2026-12-18 under the owner's delegation for the backlog run, pending the
  owner's ratification. A hostless test may count HTTP requests by URL
  prefix and optional method from its first launch and check for a header
  name on the last match. The owner waiver of 2026-12-23 also covers
  seeding declared secrets before launch and checking for their removal.
  Request diagnostics identify the secret by name and omit header values.

- **Fixed card insets in inset-grouped lists** (LLP 1245.000 S3 and LLP 1263.004 D6),
  granted 2026-12-18 under the owner's delegation, pending ratification.
  The two-column meal editor in the interactions guide uses a literal
  `cardInset` to keep rounded cards within the panel’s own margins. Automatic
  insets remain the default.

- **Accessible names in hostless tests** (LLP 1172.025.000 §1.3). Granted on
  2026-12-18 under the owner's delegation for the backlog run, pending the
  owner's ratification. `expect name` may check the accessible name of a
  control by test ID in the hostless scene. The check adds no app code.

- **Stored settings in authored tests** (LLP 1172.025.000 §1.1). Granted on
  2026-12-18 under the owner's delegation for the backlog run, pending the
  owner's ratification. A hostless test may supply a declared root `persist`
  setting before its first launch to reproduce a value the app can no
  longer write. The waiver covers only the test driver and its syntax.

- **Press click counts** (LLP 1190 C10, LLP 1252 D3). The owner waiver
  of 2026-12-23 covers `MouseEvent.detail`, `offsetX` and `offsetY` on
  the web, AppKit, UIKit, Android, Linux and Windows. A press without a
  pointer sequence has a click count of zero.

- **What an event was meant for and what sent it** (LLP 1190 C10,
  LLP 1172.011). The owner waiver of 2026-12-23 covers `target`,
  `defaultPrevented` and the lock keys of a `KeyboardEvent` and a
  `MouseEvent`, and `MouseEvent.pointerType`, on the web, macOS, iOS, Android and Linux.
  On Windows the owner waiver also covers `MouseEvent.target` and
  `MouseEvent.defaultPrevented` as a press reaches enclosing buttons.
  On the web and macOS it also covers `target`, `isPrimary`, the contact size, the
  movement and the lock keys of a `PointerEvent`, and a `PointerEvent` after
  the boolean on `hover`. The same waiver covers `PointerEvent.samples` on iOS
  and the web, and `target`, the contact size, the movement, the lock keys
  and the `PointerEvent` of `hover` on Linux. Under the same waiver the owner
  released the pointer record and its fields for `hover` on iOS.
  On Android the owner released the ordinary pointer record for mouse and pen crossings.

- **Recording one process on macOS** (LLP 1172.008.003). The owner waiver
  of 2026-12-23 releases a private process tap and aggregate device for the
  installed `system-audio` provider. The waiver covers a level meter and a
  recording sharing one process tap independently of the microphone.

- **Beta Notes voice notes on iOS and the web** (LLP 1209.003 D1, LLP 1172.008.000 §3.5).
  Granted on 2026-12-18 under the owner's delegation for the backlog run,
  pending the owner's ratification. An app-owned provider on iOS or the web may read,
  retry and discard a finished `@exact/media` recording through the
  session's temporary app files. Speech recognition and persistent storage
  remain outside this waiver. The owner waiver of 2026-12-23 also covers
  iOS and macOS providers that borrow a read-only URL for one async
  operation and release a picked file passed to the call. This includes
  Finder drops on macOS. A macOS provider can also read a finished voice
  note again until the session ends. General temporary writes stay
  unavailable on macOS.

- **Video recording on Android, iOS and macOS** (LLP 1172.008.000 §3.5). The owner waiver of
  2026-12-23 covers `startVideoRecording` and `stopVideoRecording` in an
  Android, iOS or macOS app, with the camera, size, frame rate and length
  the app chooses. The owner released muting on iOS and macOS and still capture
  from a live `Viewfinder` on iOS, Android and the web. This includes
  `object-fit` and `zoom` on the web. The owner also released recording from
  the live preview on both phones and the web, including an attached frame
  analyzer during Android recording. Muting on Android remains outside it.

- **Mouse buttons in other apps on macOS and Windows** (LLP 1172.008.003 D1).
  The owner waiver of 2026-12-23 for requested improvements releases the
  installable `global-pointer` provider for a guide recorder. It can listen
  for presses and releases only after the person starts recording.

- **Shortcut holds on macOS** (LLP 1172.008.003 D1). The owner waiver of
  2026-12-23 releases the installable `shortcut-holds` provider for Fn and
  Control+Fn, including optional Escape cancellation during the hold.

- **Desktop accessibility on macOS** (LLP 1172.008.003 D1). The owner waiver of
  2026-12-23 for requested improvements admits the installable
  `desktop-accessibility` provider for dictation. A shortcut press can
  read up to 32 UTF-16 units before the selection in a verified field.
  The same waiver releases two separate shortcuts. One reads a bounded
  menu and permits one confirmed command. The other authorizes one
  recording to replace selected text or send a separately confirmed
  chord in the original editor.

- **App-owned native modules** (owner waiver 2026-12-14, LLP 1172.008.003).
  Shop item lookup may use app-local packages on web, iOS and Android.
  Under the waiver of 2026-12-23 the owner released Swift provider tests
  and an optional development data directory for Mac providers. The same
  waiver covers Swift setup in a private folder for each named preview
  on macOS and the iOS Simulator (LLP 1258.002 D2, LLP 1199 D3).
  The owner waiver of 2026-12-23 covers simulator development with
  local Swift providers and executable reuse across compatible Contract
  edits, including providers that import one Swift library, alone or
  with pinned dependencies (LLP 1199 D3). The owner also released shared
  Swift packages under `apple/SDK/` and their macros in Swift providers
  for iOS and macOS under that waiver.
  The owner waiver of 2026-12-23 also releases Swift libraries linked from
  the app’s workspace and per-artifact grants and bundle declarations.
  Under the same waiver the owner released checked conversion from
  package rows to Contract records in Swift providers on iOS and macOS.
  The owner released the app-owned circular goal gauge for iOS and macOS
  under the waiver of 2026-12-23.
  Under the same waiver the owner released line bounds and language hints
  in the editable scanner on iOS and macOS, and a separate example of
  choosing a line with the live iOS camera.
  The owner released the app-owned reading editor, including its
  self-sizing form field with a Next key on iOS and macOS, under the same waiver.
  The same waiver covers the app-owned folder outline in
  `apps/apple-list/outline` on iOS and macOS.
  Under the same waiver the owner released push registration callbacks
  for Swift modules in standalone iOS apps with `notifications.push`
  (LLP 1209.003 D2). Other hosts still refuse the requirement.
  Under the same waiver the owner released `app.spotlight` for one Swift
  provider to route selected items in standalone iOS and macOS apps.
  The owner waiver of 2026-12-23 releases one unnamed `slot` for Contract
  children in app-owned views on iOS, macOS and Android (LLP 1172.008.003 D5).
  Under the same waiver the owner released child view controllers in
  app-owned iOS views, including dictionary lookups inside a Contract sheet.
  The owner released Back through a pushed iOS widget’s history under
  the same waiver (LLP 1172.008.003 D5).
  Qualify macOS independently. Keep the standard package roster locked
  and require separate service and view evidence on each app host.

- **Native Windows app host and its checks** ([LLP 1197](../llp/1197-the-windows-host-in-exact3.rfc.md),
  owner waiver 2026-12-14 under LLP 1207 D8). The runner team may build and verify
  Windows in stages beyond the Win32 tally. Start with `apps/hello` and the tally on
  the shared CPU painter. Keep the hardware measurements and W1–W4 qualification
  requirements. The beta platforms and release criteria stay unchanged. Direct3D 12
  remains deferred.

- **Optional layout pan cancellation** (owner waiver, LLP 1215.003 D1). A sheet can restore its
  last settled position when a recognized layout drag is interrupted.

- **Web exits and layout transitions** (LLP 1172.012 E4). The owner waiver of
  2026-12-23 releases finite web exits, including keyed rows, routed pages
  and embedded views, and `-exact-layout-transition` on ordinary web elements.

- **Web dialog backdrop colors** (LLP 1207 D8, LLP 1172.011 E6). The panel
  granted this waiver on 2026-12-19, pending owner ratification. A dialog
  editor can use the panel’s typed colors in `::backdrop`, inline or in a
  reusable style, so a scheme change preserves the open draft.

- **Native dialog backdrops** (LLP 1172.011 E6). The owner waiver of 2026-12-23
  releases `::backdrop` with blur on painted iOS panels, macOS panel previews,
  Android and Windows, and the color on Linux.

- **Sites sharing a web origin** (LLP 1172.011 E6). The panel granted a beta
  waiver on 2026-12-19 and extended it on 2026-12-20 pending owner
  ratification. It covers root-relative links under `web_routes.external_paths`
  or matching `web_routes.external_exact`. Local query rules stay unchanged.

- **Web editor controls** (owner waiver, LLP 1172.011). The web host may draw authored keyboard
  outlines on native checkboxes, ranges and selects, position opt-in tooltips on resize and
  dispatch opt-in shortcuts for collapsed toolbars.
- **Late web game mounts** (owner waiver, LLP 1183.011 B4). A mounted surface may wait for
  its separately built, devices-enabled game. The declared app-local manifest and
  content-addressed publication still govern every file it loads.
- **Sandboxed web previews** (owner waiver, LLP 1241). Editors may embed separately hosted
  preview documents and receive readiness messages from the current document in each frame.

- **Runtime-directed Vulkan creation and borrowed presentation** (owner waiver,
  LLP 1187.003). Each operation is a separate opt-in for the external OpenXR
  host. Exact owns the device and queue, and the host owns the presentation images.

- **UIKit Markdown selection menu** (LLP 1207 D8, LLP 1253.000 D5, waiver granted 2026-12-19).
  Only an already admitted writable Markdown field may offer Format actions
  in the selection menu. These actions use the same edit path as AppKit.

- **UIKit transition choices** (LLP 1207 D8, LLP 1172.012 E1), granted 2026-12-18 under the owner's delegation, pending ratification.
  The food-log voice control fixture selects a duration and easing for each
  property or disables playback with `none`. Active lists share the same
  properties and delays. Adding or removing properties stays deferred.

- **UIKit press haptics and foreground blur** (owner waiver, LLP 1172.012).
  The diary port may request feedback at touch-down and blur the contents of a
  view. Ship press haptics first. Each capability is selected by the app.

- **UIKit length aliases in Forma** (LLP 1190), granted 2026-12-18 under the owner's delegation, pending ratification.
  A length token may name one base length without axes, conditions or a role
  override. The app's definition takes precedence over the host scale.
  Expressions over base lengths remain deferred.

- **Native Contract rotation and layout transitions** (owner waiver 2026-12-13,
  LLP 1172.012 E1 and E4). The diary port uses rotation at eight sites and layout
  transitions at nine. Implement rotation first. Each host admits the declarations
  it presents.

- **Opt-in two-finger input for games in a UIKit world** (owner waiver 2026-12-13,
  LLP 1225.004). A player can steer with one thumb and press or release a game
  action with the other on the same surface. The waiver covers the stock UIKit
  host, the fixed-tick input stream, recording and replay, and cancellation when
  the scene loses focus. Games select this per world. The default is one primary
  pointer. UIKit object identities stay on the device.

- **Multi-touch for games on iOS, Android and the web** (owner waiver of 2026-12-23 for
  requested improvements, LLP 1225.004 D2). A world or page opts in and receives up
  to sixteen contacts, each in its own slot. The default stays one pointer. Other
  hosts refuse the opt-in.

- **A shake of the phone as a game's control on iOS, Android and the web** (owner waiver of
  2026-12-23 for requested improvements, LLP 1183.000 F5). A binding names `Shake`, and
  the host sends one action for each shake. Other hosts refuse the name. Tilt, rotation
  and samples in the world stay out.

- **Declared web SSE and selected Markdown replies** (2026-12-13, LLP 1016.000 and
  LLP 1264.002 D4). The project owner pulled declared streaming HTTP into beta.
  The owner waiver of 2026-12-23 also covers declared web WebSocket streams, and
  arguments, `with` values, `pointer` and `reconnect` on both kinds. It covers
  declared SSE and NDJSON on the web, iOS, macOS, Android, Linux and Windows.
  The same waiver covers declared WebSocket streams on iOS, macOS, Android, Linux and
  Windows.
  Keep ordinary app output unchanged. CRDTs and rich-text editing keep their
  prior milestones.


- **Minimal release fault capture and offline sidecar symbolication**
  ([LLP 1209.004](../llp/1209.004-fault-capture-symbolication-and-telemetry.rfc.md) D1): one
  optional `P9` fault-capture link unit plus `exact symbolicate` over build-time release symbol
  archives (0 B when unconfigured).
- **`exitReasons` in `@exact/device`** (LLP 1209.004 D1, owner waiver of 2026-12-23 for requested
  improvements). An Android app can read how its earlier processes ended, as the system recorded
  it. iOS and macOS read crash and hang reports from MetricKit. Stacks and symbols stay out.
- **`requestPinWidget` in `@exact/device`** (LLP 1126.000 D16, owner waiver of 2026-12-23 for
  requested improvements). An Android app can ask the launcher to offer one of its widgets, with
  its choices. No other platform has such a request.
- **App-owned Sentry reporting** (LLP 1209.004 D3). The owner waiver of
  2026-12-23 covers the [checkout example](../apps/sentry/GUIDE.md) on
  web, iOS, macOS and Android. The app selects the SDK and controls
  consent, tracing, profiling and replay. Shared field telemetry stays
  separate from the example.
- **Table-generated beta editor basics**
  ([LLP 1209.009](../llp/1209.009-authoring-ergonomics-and-ide-tooling.rfc.md) D3): compiler-table
  syntax grammar (`P11`/`P15`), `exact fmt`, and save-time `exact check --json` diagnostics.
  The owner waiver of 2026-12-23 admits `exact lsp` for live Contract checks,
  completion, hover, signature help, symbol navigation, rename, formatting
  and suggested edits, and the VS Code and Zed extensions in `editors/`.
- **Reactive documents, server-driven screens, and streamed widgets**
  ([LLP 1210](../llp/1210-server-driven-ui-and-streamed-widgets.research.md),
  [LLP 1210.000](../llp/1210.000-reactive-documents-and-streamed-widgets.rfc.md) D1–D7; owner
  waiver 2026-12-06): staged `P9` opt-in slices (`S0`–`S5`) for `FirstParty` (`X3RS`) server-driven
  screens, `Sandboxed` (`X3WD`) streamed widgets with standalone `WidgetCellGraph` and runtime
  `VectorScene`, heterogeneous chat-list virtualization, and hardened `@exact/webview` artifacts
  (0 B when unconfigured; each slice gated by W1/W2/W10 checks and hardware measurement in a
  shipping consumer before opening the next slice).
- **Android Beta embedded `SurfaceView` Contract-HUD game hosting (`apps/plant-life`), traded
  against retiring `game/native-ui`**
  ([LLP 1221.000](../llp/1221.000-unified-graphics-gpu-and-game-architecture.rfc.md) D2.3, D4.3;
  owner trade/waiver 2026-12-07, amending LLP 1207 D9): retires `game/native-ui` in Wave 0 (deferring
  macOS desktop Contract-HUD live hot reload post-beta alongside the macOS host and unblocking
  `js/ibex` deletion) and admits embedded `SurfaceView` Contract-HUD hosting on Android Beta strictly
  across the compiled `.so` / Kotlin Activity boundary (`libexact_android.so` + `libexact_surface.so`,
  0 B in UI-only apps, designed ahead of `scene/tables/scene.json` freeze with measured
  `surfaceDestroyed` UI-thread teardown pause while keeping Wave 1 standalone Vulkan game readings
  unblocked).
- **Cross-executor GPU compute, read-write storage, mip views, `ReadBuffer`, and baked compute shaders**
  ([LLP 1232.002](../llp/1232.002-cross-executor-compute-storage-mip-views-and-read-buffer.rfc.md)
  D1–D6; owner waiver 2026-12-08): closes the verified `LLP 1232` G4 compute gap across
  `gpu/manifest`, `gpu/bake`, `game/bake`, `gpu/metal`, `gpu/vulkan`, `gpu/ring`, and mobile
  release WGSL scanners with an opt-in baked compute diagnostics/histogram consumer in
  `game/fixtures/plant-life` (`0 B` when unconfigured, `EXACT_GPU_COMPUTE = false` verified `0 B`
  delta on non-compute web deliveries, Direct3D 12 compute kept deferred per §Platforms, and
  unlinked raw-WGSL crates `game/upscale` and `game/clusters` kept frozen until migrated to baked
  shader keys).
- **Build-time typed static data (`data`) and data-driven static route prerendering (`pages=`)**
  ([LLP 1234](../llp/1234-build-time-typed-static-data-in-contract.rfc.md),
  [LLP 1235](../llp/1235-data-driven-static-route-prerendering.rfc.md); owner waiver 2026-12-09):
  adds zero-opcode build-time typed static `.json`/`.md`/`.txt` data bindings in Contract and pure
  compile-time `pages=` static-web prerendering with closed-domain routing parity and `--previous`
  URL continuity (`0 B` Plan/web cost when unused, `apps/hello == 442 B`, bit-identical Plan format
  digests).
- **Metal bounded `DrawIndexedIndirect`, `gpu/painter` Slice 2 (EXGL glyph atlas + GPU Gaussian blur), and Vector Swarm trial game**
  ([LLP 1239](../llp/1239-metal-indexed-indirect-painter-slice2-and-trial-game.rfc.md) D1–D3;
  owner waiver 2026-12-09, amending LLP 1207 D9): adds safe MSL-clamped `DrawIndexedIndirect` in
  `gpu/metal`, opt-in `EXGL` v1–v3 dual-atlas glyph cache and tiled two-pass separable Gaussian blur
  in `gpu/painter` (`<= 12 MiB` real `MetalMemory`, zero WGSL under `--cfg exact_baked_shaders`),
  and the in-tree `apps/vector-swarm` / `game/fixtures/vector-swarm` hardware trial consumer (`0 B`
  in `apps/hello`, `gpu/` leaf boundary preserved).
- **Prebuilt stampable iOS development hosts, portable unsigned stamping, and signed release catalog**
  ([LLP 1242](../llp/1242-prebuilt-stampable-ios-hosts-and-release-catalog.rfc.md) D1–D6, waived
  2026-12-06): target-neutral `ios-dev-host` / `ios-sim-host` parts, clean-Linux/macOS development-flavor
  unsigned stamping (`LocalStampPrebuiltHost`, amending `LLP 1209.002` D1) with an explicit `P9`
  development-preview exception for Ad Hoc / AppDrop tester previews (keeping all `--release` builds on
  per-app Mac catalogue linking), a thin Tier-1 + `URLSession` `dev-device` walking skeleton on
  `engine/core`, and an immutable per-head hash-chained signed release catalog (`trust/catalog.txt`)
  verified in `toolchain/src/catalog.rs`.
- **Session-scoped OS-font `GlyphRasterizer` bridge (`exact-game-os-text`) and WPT CSS Layout `O4` solver expansion**
  ([LLP 1244](../llp/1244-os-glyph-bridge-and-wpt-o4-layout-solvers.rfc.md) D1–D2; owner waiver
  2026-12-09): adds zero-root-dep Apple CoreText/CoreGraphics and Android `TextRunShaper`/`Canvas`
  OS glyph shaping & rasterization (`Alpha8` + premultiplied `Rgba8` color emoji) into
  `gpu/painter` Slice 2 for `apps/vector-swarm` (`0 B` in `apps/hello` and non-text worlds, `P12`
  session-scoped caches), and expands production `layout/{api,block,flex,grid}` solvers with
  vertical writing modes (`vertical-rl`/`vertical-lr`), orthogonal items, native `min-content`/
  `max-content`/`fit-content`/`stretch`, `LastBaseline`, clearing `<br>`, `display: flow-root`,
  multi-occurrence/unknown named grid lines, and abspos self-alignment (`49 -> 345 / 1,056` WPT
  matches, `0` differs against pinned `HeadlessChrome/156.0.8078.4`). The owner waiver of
  2026-12-23 admits `min-content`, `max-content` and `fit-content` as Contract bounds
  on width and height on every host. Contract still refuses `stretch` as a size.
- **Option B `exact2` parity recovery, session `LayoutEnv`/foldable posture, multiline `textarea`, and `apps/duo-lab` / `apps/caltrain` parity**
  ([LLP 1245](../llp/1245-exact2-regression-recovery-and-defect-verification.rfc.md),
  [LLP 1245.000](../llp/1245.000-content-owners-local-safe-areas-and-duo-posture.rfc.md) `S1`–`S4`;
  owner waiver 2026-12-09): promotes `apps/duo-lab` and `apps/caltrain` parity into cutover scope
  through four thin `P9` vertical slices (session-owned `LayoutEnv` + single `ViewportFold` +
  `FoldHost.swift`, multiline `textarea` via shared `TextInputView`, atomic owner clearance +
  unified scroll-inset writer, and HTML menu popovers + opt-in iOS 27.1 `ArrangementHost.swift`),
  leaving desktop scope to §Platforms, `SCHEMA_DIGEST` unchanged, and `apps/hello` at `+0 B`.
- **Contract Slate v1 single-syntax cutover and Plan Format-7 sparse-directory container**
  ([LLP 1248](../llp/1248-contract-slate-and-format7-cutover.rfc.md) D1–D5; owner waiver
  2026-12-10): amends `LLP 1172.013` §6 Q6 and `LLP 1209.009` D2, supersedes `LLP 1223.000`, and
  supersedes the Format-6 bit-identical-digest pin in `LLP 1234`/`1235` while keeping `LLP 1243.002`'s
  framed component ABI and Lean `Binary64`/UTF-16 semantics intact. Migrates Exact 3 pre-1.0 onto
  one authored syntax (Contract Slate v1 inside `contract-syntax` over `grammar_table.rs`) and one
  Plan wire container (Format-7 sparse directory + fail-closed `decode_admitted::<MASK>` + sparse
  `EXCL` reader + host/OTA admission), retiring the legacy lexer, parser, formatter, and Format-6
  wire codec (`P17`, `W5`).
- **Native macOS AppKit host (`host/macos/`)**
  ([LLP 1252](../llp/1252-native-macos-appkit-host.rfc.md) D1–D5; owner waiver 2026-12-10): lifts
  the macOS app-host deferral and the "no check is added that only they read" clause for
  `host/macos/` tests. Builds
  native `aarch64-apple-darwin` AppKit `.app` bundles over `exact-apple-session` and `exact-scene`
  in hardware-measured vertical slices (`1a` -> `1b` -> `1c` -> `2` -> `3`), keeping `apple/swift/`
  ratchets and iOS `apps/hello` bytes at `+0 B` (`P9`). The owner waiver of
  2026-12-23 releases `exact push macos` for signed updates of direct Mac releases.
- **App-owned native views and modules (`LLP 1024`) and Web `<video>` / `<audio>` playback (`LLP 1042`)**
  (owner waiver 2026-12-11): enables app-owned custom hyphenated elements declared in `app.json`
  `"modules"` backed by `modules/web/index.js` on Web and `modules/apple/*.swift` on iOS/Apple
  (`ExactModule` / `ExactNativeInstance` / `NativeViewHost`), plus pay-for-use Web `<video>` /
  `<audio>` playback, media events, local asset hashing, and gallery/route transition pause/cleanup,
  preserving `+0 B` on `apps/hello` (`P9`) and session-scoped isolation (`P12`). The owner waiver of 2026-12-23
  also releases standalone macOS `audio` with the same controls, ranges, seeks and
  playback events as foreground iOS `audio`. It covers `audio_session` for foreground
  iOS playback too. Standalone iOS
  `audio` reports `play`, `pause`, `ended`, `error`, `timeupdate` and `durationchange`, and moves with
  `currentTime` and `fastSeek`. A `video` in a standalone iOS or Mac app reports the same events, and
  so do both elements in an Android app. A standalone iOS or Mac app can also listen for
  `ratechange` on a `video`. `fastSeek` moves a `video` or `audio` on the Web and on
  Android and a video of a standalone iOS or Mac app. Videos in those standalone apps and on Android
  can float above other apps (picture in picture). The owner waiver of 2026-12-23 also covers playing
  a part of a video with `startTime` and `endTime` on the web and in standalone iOS, macOS and
  Android apps, and in Linux apps, whose windows play a `video` from the app's own files or an https address. The same waiver covers these times on standalone iOS `audio`.
  It also covers `currentTime` on Android `audio` and `playing` with its position on each player.
  On standalone iOS `audio` it covers `waiting` and Now Playing seeks for background audio with
  `currentTime`. The same waiver covers `seeked` and a resolution limit
  based on the displayed picture for HLS video in standalone iOS and macOS apps.
  The owner waiver of 2026-12-23 covers `-exact-video-start="best"` for HLS recordings in those apps, on Android and on Linux.
  The owner released automatic picture in picture for inline video in standalone iOS apps and on Android under the same waiver.
- **Cross-platform background tasks (`@exact/background`, `background_tasks` manifest, and host adapters)**
  ([LLP 1266.003](../llp/1266.003-background-launch-and-ownership.rfc.md) D1–D5; owner waiver
  2026-12-18): extends `@exact/background` beyond the Notes durable outbox wake (`LLP 1209.003` D2)
  with single-source `background_tasks` manifest declarations, opt-in iOS pre-scene
  `BGTaskScheduler` registration and bundled zero-argument handler dispatch, Android `WorkManager`
  scheduling, macOS `NSBackgroundActivityScheduler` coordination, and the Windows/Linux
  `AppBackgroundScheduler` / `DesktopBackgroundHost` state machine. The owner waiver of 2026-12-23
  also covers scheduling and stopping these tasks from Contract on iOS. All of it preserves `+0 B` and zero
  background plist keys or symbols on plain apps (`P9`, `P12`).

## Named debt carried past M2

These are known, measured and recorded where they were decided; none is built before the M2
decision record.

- Derives pulled on demand (LLP 1177 section 5).
- The eleven later-phase refusal entries of a seek's document (LLP 1177 section 5).
- Owner pause for child-owned work, and the other contracted differences the explorer records
  (LLP 1177 section 5; `explore-engine/findings.toml`).
- Durable carriers: reload with pending durable work, and restore from a durable checkpoint
  (LLP 1177 section 5).
