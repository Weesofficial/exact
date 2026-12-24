# LLP 1199: Interactive development launcher and human simulator targets

**Type:** RFC
**Status:** Accepted (implemented), 2026-11-25
**Systems:** `cli/`, `diag/`, `apple/tool/`, `apple/swift/`, `apple/development/`
**Related:** LLP 1172.010, LLP 1172.025, LLP 1177, LLP 1185.005
**Governs:** `cli/tables/operations.toml`, `cli/src/ops/`, `apple/tool/src/`, `apple/swift/App.swift`, `apple/development/Listener.swift`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1199/dev-table` | `exact dev` is declared in the operation table with optional non-engine host semantics, passes schema validation under `--once`, and refuses unsupported registered hosts by name | `cargo test -p exact-cli --test table` | holds |
| `1199/human-simulator` | Human simulator selection excludes pool-owned and `exact3-*` devices, enforces iOS 16+ eligibility, supports exact and platform-scoped substring matching, persists `.exact/simulator`, and refuses ambiguity when non-interactive | `cargo test -p exact-apple-tool interactive` | holds |
| `1199/resident-interactive` | Under `#if RESIDENT` with `--interactive` and no `--host-socket`, the iOS development host sizes the opening viewport, opens the location, sets `hostStarted`, lends the live wall clock after open, and presents frames | `cargo test -p exact-apple-tool --test resident_sources resident_interactive_launches_and_presents -- --ignored` | holds |
| `1199/interactive-http` | The interactive iOS host sends an app's HTTP requests and runs its `app.ts`, and a deterministic session's host links neither (D3). | `cargo test -p exact-apple-tool --lib only_hosts_a_person_runs_link_live_transport && cargo test -p exact-apple-tool --test resident_sources prebuilt_interactive_host_sends_requests_and_runs_app_code -- --ignored` | holds |
| `1199/interactive-split` | When the prebuilt iOS host omits a declared split, interactive preflight warns with the standalone build command and refuses a read of `splitCollapsed` (D3). | `cargo test -p exact-cli --lib ios_preflight_warns_when_the_resident_omits_a_split` | holds |
| `1199/web-dev-server` | The local web dev server serves built static pages and `routes.json` entries on loopback by default and on private IPv4 networks with `--lan`, uses run-unique generation directories, advances build revisions on both passes and failures, and injects reload markup only in dev server responses | `cargo test -p exact-cli dev_` | holds |
| `1199/web-replacement` | Replacing a watched file with one of equal length and write time refreshes the web preview, including an import outside the directory walk (D4). | `cargo test -p exact-cli --lib ops::dev::` | holds |
| `1199/mac-imports` | On macOS a change in an imported package, its entry metadata or a missing dependency triggers a rebuild without scanning unrelated packages (D4). | `cargo test -p exact-cli --lib dev_watch` | holds |
| `1199/zero-release-bytes` | Shipped static web byte ratchets are unchanged by `exact dev` | `cargo test -p exact-static-web` | holds |

## Summary

`exact3` currently optimizes its CLI and simulator pool for deterministic sessions and automated verification: every verb returns a single envelope, and the iOS host boots headless simulators locked to a single OS and device type (`apple/tool/simulator-pin.json`), cleaning and reusing pooled devices and deleting idle or disposable ones (`session/ios/src/pool.rs:610`). There is no single-command interactive development workflow for a person iterating on an app across web and iOS.

This RFC adds `exact dev` to `cli/tables/operations.toml` and separates human interactive iOS simulator targets from the deterministic verification pool:

1. **`exact dev` (D1)** serves the app on loopback HTTP by default and reloads the browser after edits. A terminal accepts single-key commands for web, iOS, macOS, reload, logs and quit. Use `exact dev web` or `exact dev ios` for immediate launch. Live status goes to stderr so stdout carries only the result envelope. Use `--once` for a single build.
2. **Human simulator targets separate from the verification pool (D2):** Interactive iOS launches discover any available iOS 16+ simulator on the machine, exclude pool-owned and `exact3-*` devices, support exact and platform-scoped substring `--sim` matching, persist per-app selection in `.exact/simulator`, offer an interactive TTY picker when ambiguous or requested via `--pick`, raise the simulator window, and never erase or delete the simulator.
3. **Interactive live mode on the prebuilt iOS development host (D3):** Stamping the cached prebuilt resident host (`apple/tool/src/build/resident.rs`) into rotating generation directories and launching with `--interactive` runs the app on the live wall clock after opening and sizing the first scene, reusing the warm prebuilt host cache without recompiling Exact on every app edit. The interactive host sends the app's HTTP requests and runs its `app.ts`.
4. **Zero release overhead (D4)** follows from injecting the reload hook only in HTTP responses from `exact dev`. The static web build and its shipped byte counts stay unchanged (P9, LLP 1172.011 E1).

## Current friction

1. **No human-facing dev loop verb.** `cli/tables/operations.toml` has 41 verbs covering verification, session driving, static web builds (`--static-web`), and toolchain management, but no `dev` verb that serves an app locally with file watching and live reload.
2. **Pinned, headless iOS pool.** `session/ios/src/pool.rs` and `apple/tool/src/simulator.rs` create `exact3-session-pool-v1-*` and `exact3-<session>` devices locked to `apple/tool/simulator-pin.json`, keep them headless, clean app state between runs, and delete disposable or idle devices. That isolation is right for `exact test`, `exact verify`, and `exact open ios`, but wrong for a person who wants to open their own simulator window on whatever iOS 16+ runtime they have installed and keep app state across launches.
3. **Resident host assumes a deterministic socket driver.** In `apple/swift/App.swift`, `#if RESIDENT` skips `session.open(location)` and waits for `--host-socket <path>` (`Listener.swift`), while `SessionView.hostStarted` starts `false` (`Applier.swift:375`) and blocks `take()` and `resize()` until set. Launching the stamped prebuilt bundle directly without an interactive startup path renders a blank screen.

## Design

### D1 — `exact dev` in `cli/tables/operations.toml` and `diag/tables/diagnostics.toml`

In `cli/tables/operations.toml`, `without_host` makes the host optional and describes what the verb does when the host is omitted. Session verbs use `engine = true` to default to the session's engine. A row can set only one of these fields.

For `dev`, the table drives all four uses of the optional host.

- `OpSpec::usage()` prints `exact dev [host] ...`.
- `help.rs` appends `optional (with none, serves the app interactively).` to the list of hosts.
- `schema.rs` allows the listed hosts and `null`. Its description reads “When the host is null, the command serves the app interactively.”
- `parse.rs` accepts omitted host (`request.host == None`), refuses unsupported registered host names (e.g. `exact dev android`) with `cli.host-unsupported` and a fix suggesting `exact help dev` (never `"Run it on the session's engine"`), and leaves arbitrary non-host words refused by `cli.unexpected-argument`.

Add two `dev.*` diagnostic IDs (with fixtures in `diag/fixtures/`) to `diag/tables/diagnostics.toml` (raising `budget.ids` by 2):

- `dev.no-app` (`class = "usage"`): no `app.contract` in the current directory.
- `dev.refused` (`class = "environment"`): the dev server or target host could not build, bind, select a simulator, or launch.

Using `dev.*` rather than `session.*` ensures `cli/tests/table.rs:157-168` does **not** silently exempt `dev` from automatic passing-envelope schema coverage, and a real `exact dev --once` case is added to `cli/tests/table.rs`.

Row in `cli/tables/operations.toml` (raising `budget.verbs` from 41 to 42, raising `budget.help_bytes` by the exact rendered delta, and regenerating `cli/REFERENCE.md`):

- **Verb:** `dev`
- **Hosts:** `["web", "ios", "macos", "linux"]`, `without_host = "serves the app interactively"`
- **Flags:**
  - `--pick`: open an interactive iOS Simulator picker on a TTY before launching iOS (refused with `dev.refused` when non-interactive, `--once`, `--json`, or `host = web`).
  - `--no-interactive`: disable TTY single-key controls and interactive pickers.
  - `--lan` shares the web preview with devices on a trusted private IPv4 network. The local browser still opens the loopback URL. On another device, replace `127.0.0.1` with the development computer's private IPv4 address. The native Linux host has no web server and refuses this flag.
  - `--once` builds once for the selected host, defaulting to web. For iOS, run interactive preflight, resolve the simulator and build the app in a temporary directory. Save an explicit simulator choice and report success only after the build succeeds. Discard the bundle on exit. Skip the web build, simulator boot, installation and launch.
- **Named arguments:**
  - `--port` accepts an HTTP port from 0 to 65535. Omit it to scan `8765..=8864` for the first free port or pass 0 for an OS-assigned port.
  - `--sim` (`string`): iOS Simulator selector (UDID, exact name, or unambiguous case-insensitive iOS substring; overrides `EXACT_SIM` and `.exact/simulator`).
- **Side effects, progress, cancellation, refusals:**
  - `side_effects = ["writes-files", "network", "spawns", "device"]`
  - `progress = "events"` (all live human progress, keybar, rebuild timing, and log lines go strictly to **stderr** so stdout remains exclusively the final JSON/text envelope)
  - `cancellation = "instant"` (note: stopping `exact dev` leaves web build cache directories and leaves any booted user simulator running)
  - `refusals = ["dev.no-app", "dev.refused"]`
- **Output schema (`result`):**
  - `url`: string or null (`http://127.0.0.1:<port>/`, or `null` under `--once`)
  - `host` names the requested host or is `null` when omitted.
  - `rebuilds` counts completed builds. A successful `--once` reports one.
  - `simulator`: `{ "udid": string, "name": string, "runtime": string }` or `null`
  - `interactive`: boolean
- The installed toolchain prepares `Use::WebBuild` for the web preview, including interactive `exact dev ios`. The iOS one-shot build skips that preparation. Neither path requires a browser.
- **Crate dependency (`cli/Cargo.toml`):** Add workspace dependency `exact-apple-tool = { path = "../apple/tool" }` so `cli/src/ops/dev/` calls `exact_apple_tool::interactive` and `Resident` directly without adding any third-party crate. Pure simulator selection compiles cross-platform; macOS-only `xcrun simctl` / `open` execution refuses cleanly on non-macOS hosts.
- **Interactive TTY controls and signal-safe cleanup (`#[cfg(unix)]`):**
  - Enabled only when stdin and stdout are terminals, `--no-interactive`, `--once`, and `--json` are absent, and `CI` is unset.
  - Every `stty` command opens `/dev/tty` or passes `.stdin(Stdio::inherit())` explicitly (because Rust's `Command::output()` defaults stdin to `Stdio::null()`).
  - Saves exact prior settings via `stty -g` and sets `stty -icanon -echo -isig min 0 time 1`:
    - Disabling `isig` delivers `Ctrl+C` as byte `0x03` directly to the main event loop rather than terminating via default `SIGINT`, guaranteeing orderly teardown (restoring saved `stty` mode, shutting down the HTTP server, killing and reaping any log tail child, and emitting the clean final envelope through normal return).
    - Zero-byte reads from `min 0 time 1` are treated as poll timeouts, not EOF.
    - Terminal restoration also runs in a panic-safe wrapper before `cli/src/lib.rs:271`'s panic hook calls `process::exit` (without introducing global mutable state that violates P12, e.g., catching unwind around the interactive loop body so the local guard's `Drop` always executes before unwinding out to `main`). `SIGKILL` cannot be intercepted by any process.
  - Keybindings (all prompts/status printed to stderr):
    - `w`: open the served web URL in the system browser (`open` on macOS, `xdg-open` on Linux).
    - `i`: build/stamp, install, raise Simulator, and launch on the selected human iOS Simulator; activates automatic iOS reload on source edits.
    - `I` (`Shift+I`): temporarily restore canonical terminal mode, run the interactive iOS Simulator picker, persist selection in `.exact/simulator`, re-enter raw mode, and launch.
    - `r`: rebuild the web bundle and reload browser clients (and re-stamp/relaunch iOS if active).
    - `l`: toggle streaming iOS Simulator logs filtered by the launched PID.
    - `q` or `Ctrl+C` (`0x03`): restore terminal mode, stop server/log tail, return passing envelope.

### D2 — Human simulator target resolution (`apple/tool/src/interactive.rs`)

Add a dedicated interactive simulator module in `exact-apple-tool`, keeping `apple/tool/src/simulator.rs`'s `SimulatorPin` and `session/ios/src/pool.rs` untouched for deterministic sessions.

- **Discovery and eligibility:**
  - Runs `xcrun simctl list devices available -j`.
  - Keeps only `com.apple.CoreSimulator.SimRuntime.iOS-*` runtimes with version ≥ 16.0 (matching `prebuilt.rs:44`'s `arm64-apple-ios16.0-simulator` deployment target), parsed and compared as integer tuples `(major, minor, patch)`.
  - Excludes all pool-owned UDIDs recorded under the user cache directory (`.cache/exact3/simulator-pool-v1`) **and** any device whose name starts with `exact3-` (covering both `exact3-session-pool-v1-*` pool devices and `apple/tool/src/simulator.rs:438`'s `exact3-<session>` tool devices).
- **Selection precedence (pure cross-platform function `select_simulator`):**
  1. Explicit query (`--sim` or `EXACT_SIM`):
     - Exact UDID match among eligible iOS simulators.
     - Exact name match (if duplicated across runtimes, prefer booted, then highest iOS version tuple).
     - Case-insensitive substring match on device name strictly among eligible iOS simulators (if one match, or identical names across runtimes with booted/newest tie-break, select it; if multiple distinct names match, return `Selection::Ambiguous(matches)`).
     - Otherwise return `Selection::NotFound`.
  2. No explicit query, among eligible iPhones (`deviceTypeIdentifier` containing `iPhone`, falling back to any eligible iOS device if no iPhone exists):
     - If 1 iPhone is booted, select it.
     - If ≥ 2 iPhones are booted:
       - If an installed bundle identifier is provided and exactly 1 booted device has it installed, select it.
       - Else if `.exact/simulator` names one of the booted candidates, select it.
       - Else return `Selection::Ambiguous(booted)`: on a TTY, `exact dev` opens the interactive picker; non-interactive callers receive `dev.refused` listing each booted simulator and `--sim <udid|name>`.
     - If 0 iPhones are booted: prefer the UDID remembered in `.exact/simulator` if still eligible, else the newest iOS runtime's `iPhone-*-Pro` model, else the newest available iPhone.
- Interactive launches save the device selected by `--sim`, `EXACT_SIM` or the picker. Write `<udid>\n` to `<app>/.exact/simulator` atomically by renaming a temporary file.
- **Lifecycle, window raising, and launch:**
  - Boot shut-down simulator via `simctl boot <udid>` + `simctl bootstatus <udid> -b`.
  - Raise the simulator window (`open -a Simulator --args -CurrentDeviceUDID <udid>`, falling back to `open devices://device/open?id=<udid>` when Simulator.app is absent; skipped when `EXACT_SHOW_SIMULATOR=0`).
  - Launch with `xcrun simctl launch --terminate-running-process <udid> <publication.identifier> --interactive --url exact3:///` (parsing `<bundle-id>: <pid>` from stdout for PID-scoped log filtering). Note: the stamped bundle ID is `Publication.identifier` (`org.exact.skeleton.<manifest-id>.development.dev-interactive`), not the raw manifest ID.
  - **Never erase, shut down, or delete** a human simulator on exit.

### D3 — Interactive live mode on the prebuilt iOS development host

- The Core and Calls residents share one clock policy. On interactive launch or `exact open ios <url> --live`, a plan that reads `exactTime()` samples the device date, time zone and locale before the first frame. An ordinary socket-driven launch keeps the fixed epoch, UTC and default locale so the same drive gives the same result on every simulator (LLP 1172.005 E13).
- **Shared opening sequence in `apple/swift/App.swift` and `apple/development/Listener.swift`:**
  - Interactive launch and the socket listener share `sizeOpeningScene`. A root that declares cover uses its mounted view directly. For other routed plans, a temporary navigation controller measures the space below the bar.
  - On a covered launch, call `prepareOpeningViewport()` just before the engine opens the URL, including when the socket waits for its first command. For a computed fit or a later URL, sample after the engine resolves the route. Refuse a failed sample before publishing a frame. Check both launch paths with `resident_opening_child_reads_the_window_insets` (LLP 1245.000).
  - `SessionView.openInteractive` follows these steps.
    1. Require a live session.
    2. Run `sizeOpeningScene`. For a covered launch, prepare the viewport now.
    3. Open the location. On failure, show the session diagnostic and return.
    4. Prepare the viewport if the launch still needs a measurement.
    5. Set `hostStarted` once opening and sizing succeed.
    6. Lend the live clock once after opening. Refuse a clock failure.
    7. Pump the transport and call `take()` to present the first frame and arm live wakes.
  - In `ScreenController.viewDidLayoutSubviews()` under `#if RESIDENT`:
    - If `--host-socket <path>` is present, run the listener. For `OpenLive`, lend the monotonic clock before opening so mount timers and `performanceNow()` share a time base. Refuse a failed clock setup. Presenting the opening frame arms the native wake. The listener and its clock choice belong to the development build.
    - Else if `--interactive` is in `CommandLine.arguments`, call `first.openInteractive(location)` (where `location` defaults to `"exact3:///"`).
- **Scope and honest capability boundaries:**
  - Before stamping a launch or reload, `exact dev` runs `Resident::preflight_interactive("dev-interactive", app)`. An initial `exact dev ios` refusal returns `dev.refused`. A shortcut or reload reports the error on standard error. If preflight refuses a reload, the current app keeps running. The next edit repeats the check.
    - On macOS, a selected Swift provider routes the launch to the simulator module SDK when the standalone plan admits that link. An app with associated domains or background audio is still refused. Use the same path for `--once`. The installed toolchain supplies the pinned simulator part. A source checkout prepares the pack once per invocation. Use the development bundle identifier to keep the app separate from a standalone installation.
    - Reclassify every edit before considering reuse. An image, for example, can rule out the module host while leaving the provider receipt unchanged. Keep one executable in memory before bundle signing. Compare the verified SDK objects, target, SDK and toolchain identities, entitlements, selected Swift paths and contents, generated bindings, registration and module receipt. Compile from the compared bytes. Name the first changed input on a miss. Use a full link for toolchain providers, Swift packages, frameworks and provider resources. After a successful full link for any of these inputs, discard the previous executable.
    - A hit skips compilation and linking. Generate the current plan, sites, receipt and resources and sign the new bundle before installation. Launch a fresh session so each event runs only the current handler.
    - The prebuilt host lacks the split presenter (LLP 1212.000 D2). For a plan with split routes, warn on standard error and give the standalone `core` build command. Include `--once` and the first edit that adds a split. Keep later reloads quiet until the app drops all splits and adds one again. Reading `splitCollapsed` still requires a standalone build. A compact window on a host with a split presenter needs no warning.
    - The interactive host links the URLSession transport (LLP 1162.000) and the in-process `app.ts` carrier of a standalone build. Every app without a canvas or its own Swift uses this host, so adding the first HTTP source or `app.ts` to an app only stamps it again. Each stamp compiles `app.ts` to `app.ibc` in the bundle. A source answered only by the app's Rust data crate stops the launch, because this host cannot link the crate. App Transport Security applies: a loopback server can use plain HTTP, and other plain HTTP needs `host.ios.appTransportSecurity`.
    - The Canvas engine and the simulator module SDK link no transport and no runtime for `app.ts`. For an app with a canvas or its own Swift, preflight refuses both, names the first HTTP source without its URL, and points to a standalone build. No iOS build sends requests from a canvas app, so that refusal says to remove the canvas or the source.
    - The interactive host keeps root `persist` state in the app's preferences (LLP 1172.009 E4), so an edit does not sign a person out.
    - A deterministic session's host links no transport and no carrier. Its client answers both over the socket. `prebuilt::Recipe` keeps the two hosts under separate cache keys, so the first `exact dev ios` and the first `exact open ios` each build one.
    - Warm Core cache hits stamp without recompiling Exact's Rust or Swift. The first run after editing `App.swift` or Swift host sources rebuilds the resident cache once (or surfaces the publisher error when `cache:apple-resident` is declared absent); `ResidentKind::Canvas` compiles a per-app binary per `prebuilt.rs:851-879`.
    - In a source checkout, Cargo resolves the locked workspace graph for the Simulator catalogue and the Core and Calls development hosts. During metadata resolution, Cargo may fetch missing packages unless configured for offline use. Preserve Cargo’s error and suggest `cargo fetch --locked` for missing dependencies.
- **Development cache locations.** For apps under the checkout’s `apps/`, use `target/dev-<platform>/<checkout-relative app path>/host` for web, iOS and macOS. This keeps generated files outside the source paths the gate fingerprints. Other apps use `<app>/.exact/dev-<platform>`.
- **Rotating generation directories for re-stamping (no `Publication` lock deadlock):**
  - Each `Publication` holds an exclusive lock on its output directory (`apple/tool/src/build/publication.rs:25-55`). `exact dev` therefore stamps into invocation-unique rotating generation directories `<iOS cache>/run-<pid>-<ms>/gen-<n>/`, retaining the previous `Publication` until the new generation stamps and installs cleanly, then dropping and pruning older generations.
  - Serializes watch-triggered and key-triggered stamps so concurrent edits coalesce into one follow-up stamp.
- **PID-scoped simulator log streaming:**
  - Pressing `l` spawns `xcrun simctl spawn <udid> log stream --style compact --predicate 'processID == <pid> OR eventMessage BEGINSWITH "Exact refused"'` using the exact PID returned by `simctl launch` (never filtering on the shared resident executable name `"Hello"` or `#if OBSERVATION`-gated `org.exact.skeleton`), and automatically restarts the stream with the new PID after each edit-triggered relaunch.

### D4 — Local web dev server, input watching, and zero-overhead reload

Implemented in `cli/src/ops/dev/` using Rust standard library `std::net::TcpListener` (no new external Cargo crates, no process-wide mutable state per P12).

- **Run-unique generation directories and verdict handling:**
  - Creates a run-unique root `<web cache>/run-<pid>-<ms>/` (cleaning stale directories from dead prior runs on start) and builds each generation into `gen-<n>/` (always a fresh non-existent directory, satisfying `web/src/output.rs:77`).
  - Calls `exact_static_web::build(&Build { app, out, development: true, fragment: None })`.
  - Serve builds with `envelope.verdict == Verdict::Pass` and print warnings to standard error. Label the web build result so that a web refusal during `exact dev ios` is distinct from an iOS build failure.
  - Retains the current and previous generation directories while active HTTP connections finish, pruning older generations safely.
  - Advances a run-unique revision token (`"<run-id>-<gen>"`) on **both** successful builds and failed builds (so restarting `exact dev` or introducing/fixing a compile error always notifies open browser tabs).
- **Serving and `routes.json` resolution:**
  - Bind to `127.0.0.1` by default. With `--lan`, listen on all IPv4 interfaces and accept connections only from loopback, private (RFC 1918) and link-local IPv4 addresses.
  - Accept `localhost`, `127.0.0.1` and `[::1]` as loopback aliases. With `--lan`, also accept private and link-local IPv4 literals in `Host`. Using literals avoids DNS rebinding. Any `Origin` must use HTTP and match the host. Both headers must name the bound port, which browsers may omit on port 80.
  - Development pages use `crypto.getRandomValues` for route and request IDs when plain HTTP lacks `crypto.randomUUID`. Account sessions keep their own ID provider. The fallback changes neither the browser APIs available to app code nor the release scripts. Check the Notes preview with `cargo test -p exact-web-routes-check --test routes routes_notes_hostless_emitted`.
  - Serve documents and assets from the active generation. A document can request its inspector table, activation or recovery script after a rebuild. If the active build lacks the script or failed, serve it from either of the two most recent successful builds when its bytes match the digest in its `/regions/` URL. Keep exact routes and redirects ahead of file lookup.
  - Stream active files from the open handle so a large film or page needs only a bounded buffer. For a successful asset GET, serve one byte range with 206 and `Content-Range` so playback can seek before the download finishes. Return 416 with the file size for an unsatisfiable range. Ignore malformed, multiple and conditional ranges. HEAD reports the full length without a body. HTML always includes the reload script in its length.
  - Reads `routes.json` (`[{ pattern, document, status?, redirect? }]`, per `web/src/routes.rs:555-593`) from the active generation:
    1. Match an exact route or redirect first.
    2. Serve an existing asset before a parameter route so `/:id` cannot capture `routes.json` or a script. For file lookup, exclude the query and percent-decode the path once as UTF-8. Keep a literal `+` intact and reject parent segments.
    3. Match parameter routes on the original path. They take precedence over HTML files (`.htm` and `.html`, ignoring case) and paths containing an escaped slash. Both exact and parameter routes use the declared document or redirect and its status.
    4. If nothing matches, try the requested file or directory index, then `404.html` with status 404 or a plain 404 response.
  - When the latest build failed (`verdict != Pass`), serves an HTML diagnostic error page (status 500) carrying the formatted diagnostics and the same reload polling script so saving a fix automatically recovers the tab.
  - Exposes `/__exact_dev/version` (`text/plain`, `cache-control: no-store`) returning the current `"<run-id>-<gen>"` revision token.
  - For all `text/html` responses served by `exact dev` (including `404.html` and the error page), injects a script that reloads when the token changes. A visible page polls `/__exact_dev/version?<token>`. If the token still matches, the server waits up to 400 ms for a new revision. Hidden pages poll without holding a connection open.
  - Because `exact-static-web` itself is unmodified, shipped release builds carry zero dev-server bytes (P9, LLP 1172.011 E1).
- **App input watching:**
  - When the Mac host is active and an idle input scan takes at most 1 ms, check for saves every 100 ms. Keep the 300 ms interval for slower scans and other hosts. Measure the clean scan after a rebuild separately from compilation.
  - Compares sorted file paths and metadata across polls (walking files under `<app>` excluding `.exact/`, `target/`, `node_modules/`, and VCS `.git/` — covering `app.contract`, imported `.contract` files, `app.forma`, `app.json`, `strings/`, `assets/`, `packages/`, and `app.ts`), plus tracking missing optional files so newly created files trigger a rebuild. On Windows the watcher reads the volume serial number and file index from the same handle as the size and write time. If the handle cannot be opened, the watcher still compares size and write time.
  - Web and macOS watch the SVG files that icon tokens name in app and package designs. A failed read still records the path so creating or repairing the file rebuilds the preview.
  - Starting macOS directly or pressing `m` enables TypeScript dependency tracking. On startup and each rebuild the TypeScript resolver records the files, package manifests and missing candidates it checks for `app.ts`. For each package, the Mac build uses the nearest `node_modules` installation containing that package in the app or an ancestor. Installing a local version shadows the shared package until the local copy is removed. Idle polls check metadata at those paths. They skip recursive walks of dependency directories.
  - Sample the root `strings/` directory and `.shells/surfaces.json` before startup. An empty locale directory requires a base table. The surface declaration affects admission even though the app walk skips hidden directories.
  - Web and native macOS builds each report the Contract files and package lookups they visit. Web publication also reports `app.ts`, its relative TypeScript imports, local assets, response snapshots, reached Wasm drawers and provider entries by their authored paths. A failed build adds its lookups to that target’s watch list so a repair can trigger a rebuild. A successful build replaces the list. An absent implicit package design stays on the watch list and contributes no bytes to the publication.
  - Recheck inputs after each build. A change during the build triggers an immediate follow-up. Retire paths once both targets stop using them.
  - A new path outside the walk needs a follow-up unless the watcher can establish that it was stable before the build. On Unix, check the change time of the file and each directory and link along the path, including links in a link target. For a missing entry, check its parent. Allow two seconds for timestamp rounding. Compare the identities of directories shared with the app so that creating the build cache leaves the preview alone but replacing the workspace triggers a rebuild. On Windows, keep the follow-up for every new path.

### D5 — Governance, budgets, and non-goals

- **Operation table and reference page:** Update `cli/tables/operations.toml` (`budget.verbs = 42`, updated `budget.help_bytes`), `diag/tables/diagnostics.toml` (`budget.ids` +2 for `dev.no-app` and `dev.refused` + fixtures), and regenerate `cli/REFERENCE.md` and `diag/REFERENCE.md`.
- **Ownership and piece ceilings:** New files live under `cli/src/ops/` (owned by `cli`) and `apple/tool/src/` (owned by `apple`), both already covered by `owners.toml`. Append measured `grow` pairs to `pieces.toml` for `cli` and `apple` if required by the repository check.
- **No global mutable state (P12):** All server, watcher, simulator, terminal-guard, and child-process state lives in explicit structs owned by the `dev` invocation.
- **Non-goals for this slice:**
  - Replacing `session/ios/src/pool.rs` for `exact test`, `exact verify`, or `exact open ios`.
  - Physical iPhone signing/provisioning or Android/desktop hosts in `exact dev`.

## Verification

1. `cargo test -p exact-apple-tool interactive`: unit tests for `select_simulator`, pool/`exact3-*` exclusion, iOS 16+ filtering, integer-tuple version ordering, exact/substring matching, ambiguity reporting, `.exact/simulator` atomic persistence, and `simctl launch` PID parsing.
2. `cargo test -p exact-cli`: operation table budgets, regenerated `cli/REFERENCE.md`, `exact dev --once` passing envelope + schema validation, unsupported registered host refusal (without session-engine wording), `--pick` refusals, and HTTP dev server tests (`routes.json` parametric/redirect/404 handling, run-unique generations, warning-bearing Pass builds, compile-error recovery page, reload script injection, and file-change rebuilds).
3. `cargo test -p exact-diag --test fixtures`: validates `dev.no-app` and `dev.refused` fixtures.
4. `cargo test -p exact-governs --test record`: verifies LLP 1199 header syntax, `Governs:` trailing-slash directories, `0000-exact3.explainer.md` entry, and properties checks.
5. `cargo test -p exact-static-web`: confirms shipped web byte ratchets are unchanged.
6. `scripts/gate`: full blocking gate passes, including privacy checks, formatting, governance, and all affected units.
