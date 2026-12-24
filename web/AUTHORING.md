<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Build a website

A website is an app directory with `app.json` and `app.contract`. Exact builds an HTML document for each route and adds script only where a page needs it. For a game, see [Package a game and its Contract HUD](#package-a-game-and-its-contract-hud).

To have a coding agent build the site, replace the first line of this prompt with your idea.

```prompt Build a website with Exact
Build this website with Exact: <describe the site and its pages>.

Read https://exact.expo.dev/docs/start.md to install `exact`, then https://exact.expo.dev/docs/start-site.md for routes, page metadata and static builds. Ask before installing any missing tools. Look up Contract's functions and tags in https://exact.expo.dev/docs/agents/contract-card.md.

Write `app.json` and `app.contract` in a new directory:
- Declare each page under `routes nav:` with its path and `render=build`, and add `notfound render=build`.
- Give each page one `h1` and a `head` with its own `title` and `description`.
- Link to a page by its route's name, as in `link "About" href=path("about")`.
- Give each heading and link that a test reads a `testId`.

After each page, run `exact check web` and fix every error. For an example of an error, find its ID's prefix, such as `type-`, in https://exact.expo.dev/docs/reference/compiler-diagnostics.md. On macOS or Linux, add a test to `app.test.contract` that opens the page at its own path (for example, `at "/about"`) and checks its heading, then run `exact test`.

At the end, run `exact fmt --canonical` (and `exact verify` on macOS or Linux), then `exact --static-web build . --out dist`. To rebuild after you edit the app, run the same build command again. Do not add, change or remove files in `dist`, or the build can refuse. Confirm that each page's HTML in `dist` holds its text, title and description. Report what each command printed, and show me the files to open and edit.
```

## Start with one page

Write `app.json`. The top-level `name` supplies the document title, and `lang` sets its initial language unless the live page uses `setLocale`. The default is the language of the base `strings` table, or `en` without tables. The compiler reads `app.id` and `app.name` for the app's identity.

```json
{
  "name": "Field Notes", "lang": "en",
  "app": { "id": "com.example.fieldnotes", "name": "Field Notes" }
}
```

Write `app.contract`. Exact builds an HTML document for each route with a literal path and `render=build`. It writes the document for `/` to `index.html`.

```contract
routes nav:
  home "/" render=build

component App:
  view:
    text "Welcome"
```

Run `exact --static-web build . --out dist` beside `app.json` and `app.contract`. `dist` must not exist before the first build. After the build succeeds, open `dist/index.html`. Run the same command again after an edit to replace `dist`. Do not add, change or remove files there, or the build can refuse. While you edit, `exact dev web` serves a development build on loopback HTTP, opens it in your browser and rebuilds after each saved change. To open it from another device on a trusted private IPv4 network, run `exact dev web --lan` and replace `127.0.0.1` in the printed URL with this computer's LAN IPv4 address.

## Add pages

Replace `app.contract` with this example to publish `/about` at `about/index.html`. The `notfound render=build` route supplies the content for `404.html`. If you omit that route, Exact writes a default 404 page.

```contract
routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build

component App:
  view:
    column:
      if top(nav).name == "about":
        head title="About" description="Who keeps the field guide" image="/about.png" canonical="https://example.com/about" robots="noindex"
        h1 "About"
        text "## The field guide" markup="markdown"
      elif top(nav).name == "notfound":
        h1 "Page missing"
      else:
        h1 "Field Notes" line-height=1.5
        link href=path("about"):
          text "About this site"
        column role="list":
          text "One entry" role="listitem"
        text#email-label "Email"
        input type="email" aria-labelledby="email-label"
        input type="text" aria-label="Short message"
        text "Open daily at 12:30" color="light-dark(#18202a, #eaeef2)"
```

Place a `head` node in a page's view to set its `title`, `description`, `image` (the `og:image` preview), `canonical` and `robots` fields. Exact prints them in the page's HTML and updates them when state or navigation changes a value or shows a different `head`. If several heads are visible, the deepest one wins for each field. At the same depth, the later one wins. If no head sets a title, Exact uses `name` from `app.json`. It removes other metadata tags when their fields disappear. `image` and `canonical` accept the same URLs as `image` and `link href`. A relative URL stays relative.

Keep route paths, redirect sources and `web_entries` outside the directories and root files Exact generates. The build names the reserved prefix if a URL conflicts. For example, `/regions/map` would share a directory with scripts, while `/regions-map` is available.

## Routes with parameters

A parameterized route without static `pages=` publishes one HTML shell for the entire pattern. For a matching address such as `/entries/one`, use `routes.json` to find the shell and serve it with HTTP status 200. The browser uses the requested address to render the route. If one document serves every path, a single stack can [slide between pages](REFERENCE.md#slide-between-pages-in-one-document) on push, Back and Forward. A Rust server can instead [send an anonymous page with its HTTP data already visible](REFERENCE.md#request-rendering).

```contract
routes nav:
  home "/" render=build
  entry "/entries/:id" render=request

component App:
  view:
    column:
      text top(nav).url
      link href=path("entry", "one"):
        text "First entry"
```

- **Names.** A `routes` declaration reserves the type name `Entry`. Common helpers include `parseNumber`, `toFixed`, `sum`, `first`, `round`, `min`, `max`, `slice`, `split`, `filter`, `map`, `concat`, `includes`, `trim`, `toLowerCase`.
- **Path segments.** One escaped literal disables `path()` for the whole table. See how the [publisher and static host handle escapes and redirects](REFERENCE.md#escaped-paths-and-redirects).
- **Sites sharing an origin.** If another site serves everything under `/docs` and the single path `/de`, add `"web_routes": {"external_paths": ["/docs"], "external_exact": ["/de"]}` to `app.json`. Serve those requests before the app's fallback. The browser loads `link href="/docs"`, `` link href=`/docs/${slug}?from=home#start` `` and `link href="/de?from=app#top"` as documents. The publisher skips these links. Only root-relative links qualify. A prefix must end before a slash, query, fragment or the end of the link. Write that boundary before any interpolation. An exact path must equal the link's path up to its query or fragment, so `/de/` and `/de/whois-lookup` stay local. Relative links, full URLs, `/docstore` and `/d%6Fcs` keep their usual checks. A backslash, percent sign, ASCII space or control character, or a `.` or `..` segment anywhere in the path also keeps the link local. Queries and fragments pass through unchanged. Use nonempty segments made of ASCII letters, digits and `-._~`, excluding `.` and `..`. Only `external_exact` accepts `/`. Exact refuses reserved paths, entries that overlap each other and any path that a local route, redirect or published file serves. See [paths another site serves](../contract/reference/APP-JSON.md#paths-another-site-serves) for page lists and redirects.
- **Addresses that no route matches.** Without a `notfound` route, a link whose address comes from state or a response can point outside the table, for example `/files/report.pdf`. The browser opens it as a document. With a `notfound` route, that page opens instead, so also declare the files in `web_routes.external_paths`.
- **Reserved literals.** See [overlapping routes](REFERENCE.md#overlapping-routes) for when to set `web_routes.reserved_literals`, how to order the routes and which arguments `path()` accepts.
- **Static page sets.** To prerender one document per slug, declare `render=build pages=<expr>` on a route with one parameter. The expression returns a `string[]` at build time. For example, load `data items: Item[] from "./items.json"` and write `pages=items.map(i => i.slug)`. The app can list up to 32,768 pages on one route or across several routes. Literal routes do not count. Pages that need no live bindings ship without script. Unlisted slugs fall through to `404.html`, and `--previous` builds require a `redirect` before removing a published slug. The `"web_host": "exact-path"` setting accepts static page sets and refuses external `pages=source(...)` calls and open parameterized routes.
- **Build-time data.** Declare a finite list of URLs in `web.url_states` and map request URLs to response files in `web.snapshots`. See the [snapshot example](../apps/web-fixture/products) and the [URL snapshots guide](REFERENCE.md#url-snapshots).

## When a page ships script

- **Static pages.** Links and browser controls can work without app script. A tab list can still need script for keyboard focus. Measure a release build because `--dev` can add inspection code.
- **Interactive regions.** Exact puts the initial text or field value in the HTML and updates the existing DOM after activation. In the [counter example](../apps/web-fixture/counter), a press updates `/counter` while `/` stays static. From the checkout, run `exact --static-web build apps/web-fixture/counter --out dist-counter --json`. Compare the `raw` and `brotli` byte counts for `index.html` and `counter/index.html` in `result.files`.
- **Browser sessions.** Parameterized routes, live URL bindings and navigation actions use a session to track the route. Supported visit state, live resources and controls can share it. Bindings and actions determine which code ships. Build errors point to the source when available. See [browser interactions](INTERACTIONS.md) for early input, editor shortcuts, dialog dismissal, [tooltips](INTERACTIONS.md#show-a-tooltip) and [embedded app previews](INTERACTIONS.md#preview-another-app) (fixed and interactive iframes and the readiness callback).
- **Translated text.** In the [texts example](../apps/web-fixture/texts), the HTML carries the base table's text. The page tries `navigator.languages` in order, matching each tag before moving on to the next. For example, it tries `de-AT` and then `de` before considering a second language. When a different `strings/<locale>.json` table matches, the page fetches `/exact-texts/<locale>.json` from the site root and updates the labels. By default the page follows `languagechange`. To [add a language picker](../docs/site/pages/contract.md#translated-text) to a live standalone page, call `setLocale("de")` in an action. This choice overrides the browser language until `setLocale("")` clears it. The page saves the choice for this app when local storage is available. A page that uses only `exactTime().resolvedLocale` to choose its text follows the same selection without fetching messages. The document's `lang` changes with the labels. If any table reads right to left, `dir` follows the selected table. An embedded page or fragment that switches tables sets both attributes on its own root. With one table, set them on the mount element. A key the selected table lacks shows the base text, so a `de-AT` browser shows `Add`. Deploy the `exact-texts/` files with the pages.
- **Data layers and `app.ts`.** The [web data guide](DATA.md) covers declared sources, porting TypeScript logic, routed saves and recovery. Use [typed runs for a feed](DATA.md#formatted-replies-and-ordered-history) or [live Markdown for a selected document or a keyed transcript](DATA.md#preview-a-selected-markdown-document). The [streaming example](DATA.md#follow-a-declared-stream) receives ordered events on one connection.

## Read the browser clock and color scheme

- **Clock (`exactTime()`).** Declare `resource clock = exactTime()` in a standalone page. In an action, `clock.epochAtZero + performanceNow()` gives the current Unix time in milliseconds (one elapsed sample per action). The clock also provides `utcOffset` (minutes east of UTC), `locale`, `formatLocale`, `resolvedLocale` (the selected strings table, or the browser’s language without tables), `timeZone` and a random `seed` shared by the page’s clock declarations. For a heading such as “Tomorrow”, use `formatDay(then, now, clock.utcOffset, "section")`. It applies the same offset to both Unix timestamps in milliseconds. The web supports all [four day label styles](../docs/site/pages/contract.md#the-date) in the default locale (en-US).
- **Viewport (`exactViewport()`).** Declare `prefersColorScheme: string` (`"light"` or `"dark"`, updating on change) and `devicePixelRatio: number` (which can be fractional and can change at the same CSS width). The viewport also reports `width`, `height`, `pointer`, `displayMode`, `prefersReducedMotion`, `prefersReducedTransparency`, `prefersContrast`, `devicePosture`, `horizontalViewportSegments`, `verticalViewportSegments` and `keyboardHeight` (in CSS pixels, estimated from the visual viewport at normal zoom when keyboard geometry is absent). The web always reports `"unknown"` for `screenReader` and `false` for `accessibilityTextSize` and `arrangementAvailable`. The `number` fields `safeAreaTop`, `safeAreaRight`, `safeAreaBottom` and `safeAreaLeft` follow the document’s CSS `env()` values in CSS pixels even at a fixed window size. Inside a sheet, use `var(--exact-safe-area-inset-top)` and the matching edge variables for the sheet’s own clearance.
- **Page (`exactPage()`).** Use an unconditional `exactPage()` resource for `platform`, `navigationType`, `canShare`, [`pictureInPictureEnabled`](INTERACTIONS.md#float-a-video), `visibilityState`, `hasFocus` and `onLine`. The web refuses the other [page fields](../modules/BUILTINS.md#page-fields). `visibilityState`, `hasFocus` and `onLine` follow browser events, and `onLine` cannot tell whether your service is reachable. Gate a read on `current(page)` to wait for the first browser sample. The same check works for the viewport and clock.

## Elements and styles

The [element and style reference](ELEMENTS-AND-STYLES.md) lists the HTML and CSS for each Contract spelling. See [text, dates, images and lists](ELEMENTS-AND-STYLES.md#text-dates-images-and-lists) for examples. Some properties, values and interactions have further limits. Omit unsupported CSS such as `text-underline-offset`. For build errors, see the [refusal codes](REFERENCE.md#refusals).

### Forms

Use `input type="text"` for one line and `textarea` for several. See [form controls](ELEMENTS-AND-STYLES.md#form-controls) to label fields, bind dates and times, and style color wells and sliders.

### Colors, themes and animation

Use `light-dark(light, dark)` to follow the color scheme. See [themes and animation](ELEMENTS-AND-STYLES.md#themes-and-animation) for theme switches, dialog backdrops, selection and hover colors, font smoothing and keyframes.

### Publish gestures

Bind `dblclick` to a control with `gesture="tap(taps=2)"` to handle its second tap (tracked per mounted control, including in `if` branches and keyed rows). The action can [read where the tap lifted](REFERENCE.md#double-taps-and-the-motion-module). Gesture builds include `exact-motion.mjs` and `motion.wasm`. The publisher builds missing WebAssembly offline. From a checkout, install the `wasm32-unknown-unknown` Rust target and fetch the locked crates first. For a standalone publisher, set `EXACT_WEB_MOTION_WASM` to the path of `exact_web_motion.wasm` from the matching checkout. The reference gives [the command that builds it](REFERENCE.md#double-taps-and-the-motion-module).

## Serve and deploy

Run `exact --static-web build APP --out dist` again after an edit to replace the last build in `dist`. The build refuses if you added or changed a file there, so keep your own files outside `dist`. For links with literal paths, serve `dist` over HTTP and return `404.html` with status 404 for unknown paths. Serve the shell of a [route with a parameter](#routes-with-parameters) with status 200. Publish content-hashed files before the documents that reference them, as [deployment](REFERENCE.md#deployment) describes. From an [Exact checkout](../README.md#install), run `exact --static-web build APP --out dist --json > dist.json` and then `bun web/serve/serve.mjs --publication dist`. The server reads the build record in `dist.json` and sends each document’s Content Security Policy. Only this device can connect by default. Pass `--lan` to listen on all IPv4 interfaces. To open pages with their data, add `--page-data https://example.com` with the origin visitors use. For a page with routes, the server makes the `GET` requests the page would make first and adds the JSON to the page, which saves the visitor a round trip. It asks without the visitor's cookies, on every visit, and waits at most 250 ms. Use it only where that data is the same for every visitor who isn't signed in, whatever their language or place. The browser makes any request the server couldn't answer.

## Package a game and its Contract HUD

Package a game and its Contract HUD from a checkout with the [game toolchain](../game/GUIDE.md) installed. The command builds a release by default; add `--check` to enforce the page's recorded size and tier, `--development` for a debug build, or `--serve --port 8088` to play locally. Choose a new directory or the previous game publication; a failed build leaves the publication in place.

```sh
bun install --frozen-lockfile
bun web/game/build.mjs apps/plant-life --toolchain stable --out target/garden
bun web/game/build.mjs apps/vector-swarm --toolchain stable --out target/swarm
```

An app declares one surface in `app.json`, for example `"worlds": {"arena": "exact-game-example"}`. Use the same surface in `canvas surface=arena()`, `exactSurface("arena")` and `postMessage(text, "arena")`. Give the game workspace one embedded page whose package is `exact-game-example-contract-web`. Its `page.mjs` supplies the page name, `embed.command`, key bindings and any asset bake. The game accepts text on the command topic and publishes the HUD as a `hud_json` string. The app needs no packaging script.

### Mount a built game

Put the game’s built directory inside the app and declare the name used by the Contract canvas in `app.json`. The directory must contain the game builder’s `bridge.json`, `embed.mjs` and the files listed in the manifest. The publisher copies those files together under a content address. Changing any listed file changes the import URL. A standalone live page runs the app-local bundle as supplied.

```json
{"web_worlds":{"world":{"dir":"worlds/preview"}}}
```

- **Subpath hosting (`url_prefix`).** If you serve the publication under `/games/vfx/`, set `"url_prefix": "/games/vfx"` beside `dir`. The canvas loads its module and readiness file from `/games/vfx/worlds/` even on nested routes while the output directory still contains `worlds/`. Omit the prefix for origin-root hosting. Use a leading slash and ASCII segments (`a-z`, `A-Z`, `0-9`, `-`, `_`, `.`, `~`); a trailing slash is optional, while empty segments, `.` and `..` are invalid.
- **Waiting for a build (`wait_for_bundle`).** To open an editor during a game build, add `"wait_for_bundle": true` beside `dir` and put the declared `bridge.json` there first. When the game finishes, republish to a fresh directory at the same origin (deploying content-addressed files before `worlds/ready/`): an open editor picks up the bundle without a reload unless the manifest’s input shapes or file list changed.
- **Whole-game pages.** A whole-game page may combine `devices: true` and `embed` in `page.mjs` so the game gets device bindings while Contract keeps its shortcuts and HUD. In a development build, listen for the bubbling `exactgameframe` event on the canvas to read `event.detail`.

```contract
type Count = { count: number }
type Hud = { count: Count }
component App:
  resource hud = exactSurface("world") as shape Hud
  state problem = ""
  action startupError(reason: string):
    problem = reason
  action add:
    postMessage("add 7", "world")
  view:
    column:
      canvas surface=world(every=1) width=320 height=180 aria-label="Preview" error=startupError:
        button "Add" press=add
      text hud.count.count.toString()
      text problem
```

This example uses the bridge fixture’s `count` publication and text command. A canvas `message=` action takes one string containing a JSON object with the game’s `topic` and `payload`. The HUD inside the canvas takes input after the first record arrives. Removing the canvas closes its game. Put controls that must work during startup outside the canvas.

Use `sendGameMessage("world", "topic", value)` for a named input. The publisher checks the topic and the Contract payload type against the bundle’s `bridge.json`. Record fields match by name, including nested records and lists. For the counter game, these two messages add 12 and emit two `added` edits in order.

```contract
type Delta = { amount: number }
component App:
  action addBoth:
    sendGameMessage("world", "commands", "add 7")
    sendGameMessage("world", "add", Delta(amount=5))
  view:
    canvas surface=world() width=320 height=180:
      button "Add both" press=addBoth
```

- **Delivery and errors.** An accepted action sends captured values in statement order. Game-side value refusals (such as an integer outside range) reach the canvas’s `error=` handler; `message=` receives game edits as JSON with `topic` and `payload` (nonfinite floats or 64-bit integers outside the safe range raise a canvas error, and later edits still arrive). Older bundles still accept text through `postMessage`; rebuild with input declarations for named sends.
- **Retries.** For [app-controlled retries](GAME-INPUT.md), pass a fourth string argument such as `sendGameMessage("world", "edit", patch, revision.toString())`. The canvas reports a blocked send by topic and ID, then sends `inputReady` when space returns so the app can choose what to retry.
- **Backing buffer scale.** Bind `canvas surface=world(renderScale=scale)` to numeric state such as `state scale = 1` (finite, `> 0` and `<= 4`; invalid values trigger `error=`). Changing `scale` resizes the backing buffer without restarting the worker or changing CSS size, and new mounts start at the current scale. Read the buffer size with `resource pixels = exactCanvasPerformance("world") as shape Size` (`pixelWidth: number?`, `pixelHeight: number?`), which are absent until ready and after retirement; other optional performance fields have no samples in this publisher.
