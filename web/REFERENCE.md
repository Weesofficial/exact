<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Web emitter

See the [website guide](AUTHORING.md) to build an app with the installed `exact` tool.

The static web build compiles Contract, boots each literal build route in the
runner, and projects its settled nodes to HTML.
The browser owns layout. No kernel geometry enters the output. Static release
routes ship no script except for the focus helper on applicable tab lists.
The element, property and style tables state what can publish and name
unsupported rows before publication. The counter entry adds
only its reachable scalar state, action parameters and text/value bindings.

These commands build two example apps from the root of an Exact checkout:

```sh
exact --static-web build apps/hello --out target/site/hello --dev --json
exact --static-web build apps/web-fixture/counter --out target/site/counter --json
exact --static-web build apps/hello --out target/site/left --fragment left --json
```

The output destination must be new, or a directory that an earlier build
from the same app folder wrote there. An added or edited file makes the
build refuse, and so can a removed one. The build also needs the hidden
`.exact-build-*.json` record left beside the directory by that build. Any
other existing path is refused, so a build does not replace unrelated files.
A build stages all its files beside the destination and renames the complete
directory into place. A rebuild first moves the old site aside, and tries to
move it back if the new one cannot be put in place.
`/` becomes `index.html`; a literal route `/about` becomes `about/index.html`.
Unknown URLs use the emitted `404.html`, under the static host's 404 convention.
An authored `notfound render=build` route is settled at an unmatched URL and
rendered into that file. Its view must pass the same admission and projection
checks as other routes. If you omit `notfound`, the build normally writes a
default 404 page.

The compiler adds the missing route when the app's root element has a
`navigationKey` and a `for` over `stack(nav)` or a tab's `stack` declares an
element with its own `navigationKey`. An element in an `if` or `match` branch
of the loop counts. One inside a child component does not. If the static
build says the added route needs build-time rendering, add
`notfound render=build` to the `routes` table and draw a screen for the
entry named `notfound`.

`--fragment left` writes content for an existing element with `id="left"`.
Insert `index.html` inside that element. The fragment omits the host element,
head and document shell. Its host typography is scoped with `@scope (#left)`.
Authored styles belong to the emitted elements. Build each mount with a
different root id so generated login form ids stay unique.

For a browser test, build a standalone page with `--dev --test-hooks`.
The page exposes its data and lets the runner replace replies. Serve it only
to the test. Omit both flags when publishing. The build refuses this option
with `--fragment`, `--embed` or `--agent-manifest`.

- `globalThis.__exactTest.has(name)` checks for a root state, settled derive
  or resource. `read(name)` returns a copy with named record fields or
  `undefined` for an unknown name. A loading resource can hold a placeholder.
- `pending()` counts resources awaiting a reply, including additional pages.
  `persistKeys` maps persisted state names to the keys the page uses.
- Before opening the page, install `globalThis.__exactSourceCall(name, args, run)`
  to answer browser app source calls, including pages and saves. Return a
  replacement value or promise, or return `run()` to call the app. Use the
  browser's request controls for HTTP sources.

The manifest supplies `name` and optional `lang`. The initial `<html lang>`
defaults to the base `strings` table's locale, or `en` without tables. A live
page with a `setLocale` picker always starts in the base language. A
right-to-left base adds `dir="rtl"` even when the manifest overrides its
language tag. A generated 404 page uses `lang` or `en` and omits `dir`.
The compiler also requires its normal `app.id` and `app.name`. The document
leaves colour scheme to the browser and uses system typography. The empty
data favicon prevents a second network request without shipping an icon.

For a badge pinned to a picture or two overlapping items that both set the size, see the
[corner overlay and one-cell grid recipes](../contract/reference/docs/recipes/corner-overlay.md).

This reference covers:

- [Height drags and springs](#height-drags-and-springs): resize an element by dragging, and settle it.
- [Build output](#build-output): deploying, the build report and source maps.
- [Refusals](#refusals): each `web.*` diagnostic and its fix.
- [Lists and regions](#lists-and-regions): grouped lists, live rows and the script a page ships.
- [Routes and URLs](#routes-and-urls): escaped and overlapping paths, URL snapshots and history.
- [Elements and input](#elements-and-input): text input, focus, ID references and data attributes.
- [Requests and sign-in](#requests-and-sign-in): account sessions, request bodies and refused turns.
- [Viewport](#viewport): sizes, preferences and posture that a page can read.
- [Lengths and paint](#lengths-and-paint): bound lengths, patterns, shadows and browser defaults.

## Height drags and springs

Give each height-drag target a quoted `id` and an inline `height`
bound to numeric state. Omit `transition` to settle immediately. To animate,
write a CSS transition or select one with a binding such as
`transition=(animated ? "height 160ms ease" : "none")`. The publisher checks
each choice and uses the one active when the handle releases.
Place the handle inside the target, with `heightDragFor` set to the same quoted
id and `heightrelease` set to an action of `(height: number, velocity: number)`.
A handle in a keyed row or route visit operates on its own mounted ancestor. Each
target uses its own transition. Removing a row cancels its active drag.

The target defaults to border-box sizing. Explicit content-box sizing disables
the drag. A shared iOS and web sheet can use immediate settling or a timed
transition such as `transition="height 250ms ease-out"`. See the
[shared style and photo handle examples](../apple/README.md#styles-and-handles-shared-with-web).
In a tab’s stack, bind the pane’s `navigationKey` to the visit ID. The route root
binds its own `navigationKey` to the active visit, and its `navigationBack`
names the Back control’s ID. By default
the handle reserves vertical motion and allows horizontal pan and pinch zoom.

A primary pointer with the main button takes over after more than four CSS
pixels of predominantly vertical movement. The browser applies min-height and
max-height to the dragged height. A tap can still press the surrounding
control. A recognized drag consumes its click. Pointer cancellation, mouse
movement without a button, capture loss, or an ineligible handle or target
ends the contact. Cancellation settles to the bound height with zero velocity and delivers no
release.

At pointer-up, the web reads the displayed height and adds it to the velocity
samples. The release carries that height and velocity in CSS pixels per second.
Positive velocity increases height. The velocity is a recency-weighted
regression over up to 16 samples in the last 100 ms. The `heightrelease` turn
runs synchronously in the pointer-up task. The settle starts in that task from
the displayed release height, with the measured velocity, toward the height
the turn committed. When the turn refuses or keeps the same value, the settle
returns to the existing bound height. A timed transition uses its declared
easing. A spring uses the release velocity. The holder suspends the height
transition during contact and restores it in the release task. Other properties
keep their own transitions.

Timed declarations use CSS property names, durations, easing and delays.
The last matching declaration governs. A property without a single projected
animatable CSS value is refused by name. An unconditional author declaration
keeps its timing under a reduced-motion preference, as it does in the motion
engine.

A spring from rest is a damped harmonic oscillator over a unit displacement. The
duration is the first 240 Hz sample where displacement and speed are both below
0.001 in magnitude, capped at 10 seconds. The build emits CSS `linear()` stops.
It spaces them so the acceleration bound gives at most 0.5 CSS pixels of
interpolation error over 400 pixels of travel, with a last stop at the exact
destination. A curve requiring more than 8,192 segments is refused.

A height release uses the same oscillator with the displayed displacement and
measured velocity in CSS pixels. Only a document with a spring on a potential
height-drag target includes the sampler. It starts one Web Animation with at
most 2,401 keyframes and makes zero script writes per animation frame. A new
contact takes over the height currently shown. A later write to the bound height
restarts the settle from the displayed height with zero velocity. [CSS Transitions Level 1](https://www.w3.org/TR/css-transitions-1/), [CSS Easing Level 2](https://www.w3.org/TR/css-easing-2/#the-linear-easing-function), [Web Animations Level 1](https://www.w3.org/TR/web-animations-1/)

## Build output

### Deployment

Publish content-hashed files before publishing documents that reference them.
Keep each hash available while any document that references it can still be
served, including from a cache. An older document otherwise points to a file
it can no longer load.

### Results and provenance

With `--json`, the build lists each file's raw and Brotli sizes in
`result.files` and its SHA-256 revision in `artifacts`. The input hash in
`receipt.input.inputs_sha256` covers the sources, manifest, compiled plan and
options that affect the output. Changing only the output directory leaves
this hash unchanged.

With `--dev`, the build also writes `provenance.json`. Its `elements` table
maps each element to the source range of its declaration, including its
children. A key starts with the route URL and `#`, followed by zero-based
child indices from the route root. For example, `/#0` identifies the first
child on the home page. Release builds omit this file.

#### Private TypeScript source maps

To look up a browser stack frame offline, keep the build report outside
the directory you serve.

```sh
exact --static-web build APP --out dist --map --json > build.json
```

Look up the published module path in `result.app_source_maps`. Check that
the downloaded file's SHA-256 matches the entry's `sha256`, then use its
version 3 `map` with a source map reader. The report omits source text,
but can reveal original paths and names. Keep it with the matching source
revision. The flag leaves the published files and their hashes unchanged.

This covers app TypeScript emitted as individual modules, grouped modules,
and bundles for local calls or account access. Code evaluated entirely at
build time and chunks emitted by the separate `app-sources` bundler have
no entries. If no modules qualify, the table is empty.

## Refusals

| Id | What must change |
|---|---|
| `web.static-required`: active lowering | Use a supported operation for the expression named in the diagnostic. |
| `web.static-required`: effects | For a build-time resource snapshot, declare its answers in app.json and keep its inputs independent of handler-written state. Use a supported live resource or deadline when the inputs can change. For an unsupported effect, use the alternative named in the diagnostic. |
| `web.static-required`: URL inputs | Declare finite `web.url_states` for build-time query snapshots. Live URL bindings can read queries and fragments at activation. |
| `web.static-required`: element projection | Use an admitted element or property. |
| `web.static-required`: style projection | Use an admitted style and value form. |
| `web.static-required`: settlement and provenance | Repair a runner settlement failure or restore a node's plan site and compiler source range before projection. |
| `web.static-required`: route enumeration | Declare supported build routes. A parameterized route can publish to a host configured to match patterns. |
| `web.repeated-active-site` | For a repeated active site without per-instance lowering, move the named site outside its loop. Routed and live-resource rows can use keyed instances. The refusal carries the active site’s source range. |
| `web.credential-in-address` | Give password, payment card and one-time-code fields their own actions and slots. Send them in request bodies and keep them out of route addresses, request URLs and URL-valued node properties. The refusal points to both the address and the credential field. |
| `web.input-invalid` | Give every declared snapshot URL a matching route pattern besides notfound. Repair malformed JSON, a missing name, invalid lang, Contract source, unresolved source graph, an input outside the app tree or duplicate route output. Restore source text needed for development provenance. |
| `web.input-invalid` (local image) | An `image` element’s local `assets/` URL in the initial HTML must reach a published asset, directly or through a redirect. [Choose among complete literal paths](ELEMENTS-AND-STYLES.md#text-dates-images-and-lists) so the publisher can include every file. |
| `web.input-invalid` (image alternative) | Describe the image with `alt` or `aria-label`. Both can read state. Whitespace alone does not count. To use a caption, set `aria-labelledby` to its fixed `id`. The caption text can change. For decoration, use `alt=""` or `aria-hidden=true`. A named control hides a bare symbol such as `image "symbol:add"` from assistive technology. An empty `alt` or `aria-label` conflicts with `role="img"`, `aria-hidden=false` or `tabindex`. |
| `web.input-invalid` (unnamed dialog) | Give each `dialog` element and each element with a literal `dialog` or `alertdialog` role a nonblank `aria-labelledby`, `aria-label` or `title`. You can bind `aria-label` or `title` to state. To use a heading, reference its fixed `id` with `aria-labelledby`. A `dialog role="alertdialog"` with just `text "Discard changes?"` followed by `button "Cancel"` takes its name from the literal title. A blank `aria-label`, a `gap` on the dialog or a message after the button disables that fallback. |
| `web.url-continuity` | Restore the removed page, or declare `redirect "<url>" -> <route>` for it in `routes`. A build with `--previous DIRECTORY` refuses a `pages=` URL the earlier build published unless this build publishes it, a literal route matches it or a declared redirect covers it. |
| `web.environment`: inputs | Supply an existing readable app, manifest and source inputs. |
| `web.environment`: output | Move or delete the existing output, or choose a new destination; restore parent-directory write access or disk space for staging, artifact writes and publication. Correct a system clock before the Unix epoch. |
| `web.environment`: measurement | Restore Brotli measurement as named by the failing step. |
| `web.environment`: provenance encoding | Rebuild if development-table serialization fails. |
| `toolchain.*` | A tool that the app needs, such as the TypeScript checker, cannot be installed or started on this computer. The finding says what failed. Repair that, then run the command again. |
| `web.rust-bake-type` | Match the Rust answer's field names and order to its declared shapes, and supply values of the declared types. |
| `web.rust-bake-plan` | Check that the plan selects a Rust data source, that the build can fold resource reads into the plan and that the initial render settles. The message identifies which step failed. |
| `web.rust-bake-carrier` | Give each Rust resource arguments known when the site is built. Resources that refresh or take runtime arguments need a runtime carrier, as do app mutations. |
| `web.rust-bake-tool` | Build `exact-web-bake` beside `exact` (`cargo build --release -p exact-web-bake`) or point `EXACT_WEB_BAKE` at it. A release installs it as the `web-bake` part when the app selects a Rust source for publication. |
| `web.rust-bake-protocol` | Check the reported failure in the exchange with `exact-web-bake`, such as a missing or malformed reply. |
| `web.rust-bake-dispatch` | Declare the data source once with an unconditional `exact_logic_abi::export!` that names the data type's unit constructor. Define the type in the app's Cargo package or a direct path dependency inside the app. The query must match on the source name and return a plan value. A snapshot needs a stateless export in `rust/src/lib.rs` that reads no external input. |
| `web.rust-bake-build` | Fix the reported error building the generated Wasm crate. |
| `web.rust-bake-wasm` | The compiled data module must be valid WebAssembly of at most 16 MiB. |
| `web.rust-bake-imports` | The compiled data module must import nothing. The message names its imports. |
| `web.rust-bake-start` | The compiled data module must have no start function. |
| `web.rust-bake-table` | Give each table of the compiled data module a declared maximum, at most 1,048,576 elements in total, and make none shared or 64-bit. |
| `web.rust-bake-memory` | The compiled data module needs exactly one private 32-bit memory with a declared maximum of at most 64 MiB. |
| `web.rust-bake-execution` | Check the reported failure while loading or running the data module. It may lack a required export, trap or exhaust its evaluation budget. |
| `web.rust-bake-reply` | Answer each query with exactly one plan value. Arguments and replies are bounded at 16 MiB. |
| `web.rust-bake-history` | Answer the same query with the same reply every time. The build asks a fresh instance and a retained one and refuses when their replies differ. |
| `web.usage` | Use `exact --static-web build APP --out DIRECTORY`. Start fragment ids with an ASCII letter or `_`, then use ASCII letters, digits, `_` or `-`. |
| `web.region-fallback` (warning) | The build published the full route session. To publish active regions, fix the reason given for refusing the region build. |
| `web.share-target-get` (warning) | The static site receives shares by GET. Use distinct query parameter names for the shared title, text and URL. The web manifest omits file fields. |
| `web.motion-ignored` (warning) | The browser skips a layout transition or an exit without independent scale factors. The change takes effect immediately. The notice gives each style's count in the source. See [elements and styles](ELEMENTS-AND-STYLES.md). |
| `web.ts-check-skipped` (warning) | The build skipped checking `app.ts` against its Contract source signatures. Set `EXACT_TS_TOOLS_DIR` to the directory containing the TypeScript tools (esbuild and `tsc`), or install them in the versioned folder in `exact/ts-tools` under `$XDG_CACHE_HOME` or `$HOME/.cache`. |
| `web.control-readonly` (warning) | The text field defaults to read-only because it has a bound `value`, no `input=` or `change=` handler and no `readonly=`. To allow edits, add one of those handlers or set `readonly=false`. |
| `web.kept-values-disabled` (warning) | A routed publication with a sensitive field keeps no component values in browser history entries. The build checks for `type="password"` and for `autocomplete` tokens starting with `cc-` or matching `one-time-code`, `current-password`, `new-password`, `off`, `transaction-currency` or `transaction-amount`. It also treats a field as sensitive if it cannot rule out those values. |

Requirement refusals carry their declaration or dependent node's compiler
range. Tables without a mapped declaration or dependent node carry no range.
An unrelated node's range is never substituted.

For web publication, a Rust query whose answer type contains records returns
`Value::record(vec![orders, answer])`. `orders` is a `Value::List` with one list
of field-name strings per record in the answer type. List the enclosing record
first, then follow its fields in order. Follow a list or option's element type
once, including for an empty list or `none`. Use the order in which the Rust
query constructs its positional values. The bake checks these names before it
passes the original value to the runner.

## Lists and regions

### Grouped lists

Contract's grouped sheet supplies the section and action layout. Publication
reads its neutral metrics for `inset-grouped`, `grouped` and `plain`. Authored
styles take precedence.

On an `inset-grouped` list, set `cardInset` to a nonnegative number literal
to fix both side margins of each card. Header and footer padding defaults
to the row inset plus the card margin on each side. With `cardInset=8`,
the 16 px row inset and 8 px margin give 24 px of padding on each side.
You can override either side independently. Omit `cardInset` or write
`cardInset="automatic"` for automatic margins. The `grouped` style keeps its
platform margins.

Each document carries the sheet for the list sites it can render.
The development session can open any declared route in place.
A list-free development page may carry the grouped sheet needed for an
in-place open.

A row background draws the one-pixel separator from the
leading content edge to the trailing padding edge. A shown unsized leading
symbol moves the line to the title's edge using the row's fixed column gap.
Publication refuses a bound or themed gap as `groupedListSeparatorGap`.
Give the row a literal column gap or an authored bottom edge.
Inset cards use the browser's surface curve when it is available. The last
shown row and cardless sections have no separator. An authored bottom edge
or background image owns that row's edge. An authored top edge owns the edge above its row.
An inset card with hidden rows keeps its border. An empty card has no border.

A card can contain any number of hidden rows when the next shown row has no
authored top edge. The selectors can reach an authored top edge across zero,
one or two hidden rows. Publication refuses `groupedListNextShownEdge` if
three or more potentially hidden rows can lie between a separating row and
an authored top edge. Give the edge to the row above, or show the rows in a
separate section. Keyed additions, removals and display changes use the same
stylesheet as the first paint. Publication refuses
`groupedListMediaVisibility` when a pointer media rule can hide a row.
Move the pointer condition to a separate section. A raster image that needs
a separator receives `groupedListReplacedRow`. Wrap the image in a row.
`groupedListSeparatorPadding` asks for a fixed bottom inset when a separator
would need to follow a changing or percentage bottom inset.

Release includes baked Markdown row data only in documents that can mount the reader, and development ships the plan's reader data once in each document.

Reader documents block workers by default. An app that declares `app-sources`
can set `web_source_worker` to a module name such as `sqlite.mjs`. The
publisher checks that `modules/web` supplies the named file. The recorded
policy allows workers from the same origin. This grant covers the origin,
so only use it with trusted app code and assets.

### Asynchronous list resources

`apps/web-fixture/feed` declares one source and two resources. The first shows
an empty list and count at first paint and has a Refresh button. The second
is gated by a toggled state. Both expose pending, failed and failure code.
The first document already contains the placeholder, count zero and pending
state; it needs no response to paint. The inline script releases the first
request, adopts the document nodes and updates list rows by their declared key.
No scene, engine or loader code ships. Pages with no live resource include none
of the resource runtime. Build snapshots keep their document-only path.

The feed uses unseeded list resources with an empty placeholder, scalar
record fields and constant string arguments. A press can pass scalar arguments
to an action that assigns a value or refreshes a resource. You can match
`failure(feed)` inside a keyed loop or put the loop inside a match arm.
Show the failure's `code` and the list's `length`. The build refuses the
host-specific failure message and a whole list interpolated as text.
The build omits unused state, actions and sources.

The page keeps at most the last 64 entries of each diagnostic list.
Use a capability's ticket for its identity, as positions in the list change.
The request table holds capability keys weakly. A caller that retained a
capability can still check a duplicate or late reply after it leaves the list.

Each issued capability is a frozen, session-local object carrying session,
generation, owner, ticket and one-shot kind. Metadata alone is not authority.
One door validates identity and status before changing a resource. It returns
Accepted, Cancelled, Consumed, UnknownCapability or WrongSession. Only Accepted
changes resource state. Refresh cancels prior pending authority; a closed gate
also clears failure and pending state while preserving the last value. Each
capability owns an AbortController. Cancellation aborts that request; every
fetch outcome, including abort and network rejection, calls the same door.
Abort maps to Refused because Reply's failure vocabulary has no separate abort
kind. Status and JSON decoding yield error; shape refusal yields shape.

A resource's prior gate state distinguishes first evaluation from waking.
The state is absent before its first settlement, false after a closed gate,
and true after an open gate. An initially open ask is unforced. Opening a
previously closed gate is forced, including a gate closed at boot: the engine
records that resource as asleep even before its first network request.
Explicit refresh of an open resource is forced. The carrier uses reload for
forced requests and default mode otherwise.

### Active keyed rows

A live resource row may carry a press handler. Its action arguments come from
the row's current item. Child nodes retain their plan arm during projection.
The keyed patch preserves a surviving row's DOM identity and updates its handler.
A saved callback goes through the row's door: after removal it returns Dropped
without running the action. The callback reads the row's current handler.
Plans without a repeated handler retain their existing script bytes.

### Active regions

Only instantiated nodes supply roots. Press bodies determine the state that
can change, and only text bindings reading that state are printed. Unused
actions and other routes ship no code. Static nodes have no activation marker.
Each mount's script captures its own slots and its parent root; selectors stay
inside that root. A press writes the existing text node's data. Activation
creates no replacement DOM and does not rewrite initial text.

## Routes and URLs

### Loading client routes

Keep the default route documents when each link should show its own markup
before JavaScript arrives. With `"web_routes": {"client_shell": true}` in
`app.json`, client routes share the root page's initial markup. A URL with
its own document for a page head or a `web_entries` entry keeps that document.

On eligible release builds, the shell requests the linked view and the
shared runtime together. A stack can also load views for earlier visits.
Other large views load on first use, so opening an unvisited screen can
require a connection. A failed download can be retried on the next press.
Direct comparisons such as `if top(nav).name == "item":` let the build
identify a route's view without rendering it. A derived condition can
leave that view in the shared script. Shells with extra documents, route
guards, declared tabs or no qualifying views keep their cached scripts.
To see which modules a build produced, inspect
`result.regions` in the output of `exact --static-web build APP --out dist --json`.

### Escaped paths and redirects

The default `location` reader requires each literal to be an identifier.
The publisher, browser and static host split paths at slashes, decode each
segment once as UTF-8 and match literals case-sensitively. For example,
`/%2B/:id` matches both `/+/x` and `/%2b/x`. Capturing `%252F` gives `%2F`.

The web build rejects route literals with an escaped slash (`%2F`), backslash
(`%5C`), NUL (`%00`), a malformed escape or invalid UTF-8.

When neither `web_routes.client_shell` nor `web.snapshots` is set, the build
includes a fully escaped spelling of each non-root literal path in `routes.json`.
It uses uppercase hex for every byte except `/`. If that spelling differs from
the canonical path, the static host redirects to the canonical path with HTTP
308. For example, `/%61%20%62/%78` redirects to `/a%20b/x`. A route declared
as `/%2B` needs no redirect.

The static host preserves the query when it matches a redirect in `routes.json`.
Whether it decodes the path first depends on the redirect source.

- **Without parameters**, the host matches the raw path before decoding segments.
  The build escapes characters such as `|` and keeps existing escapes verbatim.
  With `redirect "/old%2Fpath" -> home`, `/old%2Fpath` returns 302. An unmatched
  invalid path such as `/old%2fpath` returns 404. Redirects from `/old%00path`
  and `/old%5Cpath` also default to 302. The `location` reader in `exact check web`
  rejects all three sources.
- **With parameters**, the host matches after decoding segments. The build
  checks each escaped literal and keeps empty segments, so `/a%20b//:id`
  matches `/a%20b//book`. To match a literal `%zz` before a parameter, write
  `/%25zz/:id`.

### Overlapping routes

You can use `web_routes.reserved_literals` in a route table with or without
tabs if it has no typed parameters or redirects. An earlier literal path
reserves that URL. Keep the same route for links you have already published.

You can include static pages if no two patterns with captures overlap. For
example, `/shop/bookmarks` before `/shop/:category` can coexist with
`/guide/:slug` and its list of pages.

For two patterns with captures to share URLs, omit static pages and use only
ASCII letters, digits and `-._~` in every literal segment in the table. Find
the first position where one pattern has a literal and the other has a capture.
Declare the pattern with the literal first. It owns the shared URLs. For
example, put `/studio/:id` before `/:ws/search` and `/:ws/studio/reports`
before `/:ws/studio/:id`. Patterns that differ only in parameter names still fail.

Both `exact check web` and the web build reject `path("search", "studio")`
because `/studio/search` opens the studio route. `path("search", "acme")`
needs no check.

If only fully literal paths are reserved, both commands reject dynamic
arguments that could name one. With `/items/new` before `/items/:id`, they
reject `path("item", code)` because `code` could be `"new"`. If any two
patterns with captures overlap, the app checks dynamic values when it builds
the path, even for fully literal reservations.

### Request rendering

A Rust server can send an anonymous `render=request` page with its HTTP data already visible.
Use [the request fixture](tests/route-requests/app.contract) for a detail page with two reads
and a link back to the list. Publish the static files as usual. Call
`exact_static_web::request::prepare` once with the app directory. Pass that server, the encoded
path and query, `Limits` and a fetch function to `request::render_compiled` for each page request.

- The function receives a single `Get` and returns an `Upstream` with status, headers and a readable body. Send only the supplied headers. Disable redirects and cookies. Apply `Get::deadline` to connection setup and each read. Independent GETs can run concurrently. A fetch timeout gives the page a failure with code `timeout`. The server returns 504 if the whole render runs out of time.
- For `Some(answer)`, send `answer.status`, `answer.headers()` and `answer.html`. Keep `answer.refusal` in server logs. For `None`, use the published route, including the shell for a guard that needs browser state.
- Request documents contain no activation script. Use ordinary links. A request view with button handlers needs the published shell. A guard that reads persisted state or an account runs in the browser. The renderer refuses a request graph with app calls, account data, persisted state, timers, viewport or clock reads even when the page does not display them.
- Handle an unavailable answer on the page you send with `failed(first) ? "Unavailable" : first.value` to keep the page status. For details, match `failure(first)` and read its `code` and `reason` fields. If only a covered page or an unselected tab handles the failure, the server returns 502.

### URL snapshots

`apps/web-fixture/products` keeps the product list and filters, excluding cart
and detail. It uses the build-time mode: `app.json` declares the finite
`web.url_states` and `web.snapshots`, mapping request URLs to response files.
The runner boots each URL, consumes the declared GET replies and evaluates the
plan's filter and keyed loop. Invalid, missing or repeated requests refuse the
build. Snapshot bytes participate in the receipt's input hash. The browser supplies fragments to live URL bindings after the build-time snapshot.

Read a query value with `searchParam(top(nav), "category")`. If the products
route declares `?category: string = ""`, you can build a link to
`/products?category=storage` with `path("products", category="storage")`.

`routes.json` maps each complete URL, including its query, to its emitted file.
A static host must use this mapping when selecting a document and serve the
emitted 404 for unknown states. The browser fetches only the selected document;
it does not fetch this map or the snapshot data. Because the route's finite
states and fixed data are known at build, the build renders documents upfront
rather than per request.

Links use the router's canonical spelling of their settled plan href. A link
outside the emitted URL set is refused at its source range. Fragment links are refused by `web.static-required` before canonicalization.
The native navigation
action is admitted only when its body is exactly `nav = push(nav, url)` and the
press argument is exactly the href expression and the element table projects it
to an anchor. A matching press on a view or button is refused. The root's Navigate relay has the
same body. The browser owns document navigation and Back; neither handler ships.
The native root's identity and empty Back metadata need no HTML attribute.

### Route histories

The routed page keeps the runner's list of visits ahead by the runner's rule:
Forward goes to the nearest, a push to it traverses forward, and Forward with
nothing ahead changes nothing. A retired request's abort completes through the door as
Cancelled. A literal route segment is printed in the spelling of the engine's
path serializer. A stateless routed document ships script only where its URL
can differ from the one the build settled. A resource holds its declared
placeholder until its reply. A link in a routed page is refused at its href.

A browser reload opens the current URL in a fresh app session because the new
document initializes transient app state and starts its resource requests.
Compatible visit history comes from the browser's entries, including visit
slots on scalar routes.

### Slide between pages in one document

For a web app with a single stack, set `web_routes` in the web app’s `app.json`.

```json
{
  "app": {"id": "dev.exact.pages", "name": "Pages"},
  "web_routes": {"client_shell": true, "transition": "slide"}
}
```

Serve the generated `index.html` at every route and serve the files under `assets/` at their own paths. Bind the button’s `press` directly to an action on `App` that only writes the router. Pass the current router to `push` or `back`. A shared component’s action prop can have different effects at each use, so the publisher cannot always select a slide for it.

This example slides Detail in from the right and slides its snapshot out on Back. The browser can show the snapshot even after the app releases the visit.

```contract
routes nav:
  home "/":
    detail "/detail"

component App:
  action showDetail(url: string):
    nav = push(nav, url)
  action returnHome:
    nav = back(nav)
  view:
    main navigationKey=top(nav).id.toString() width="100%" height="100%":
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=entry.id.toString() position="absolute" inset=0 background-color="light-dark(#114488, #113355)":
            h1 "Home"
            button "Open" press=showDetail("/detail")
        if entry.name == "detail":
          column navigationKey=entry.id.toString() position="absolute" inset=0 background-color="light-dark(#ffaa33, #774400)" testId="detail":
            h1 "Detail"
            button "Return" press=returnHome
```

Browser Back and Forward play the same 280 ms slide when they remove or add one visit. A new navigation can interrupt it. The browser suspends pointer hits on the captured page during the slide. Turning on reduced motion ends a running slide and skips new ones. Browsers without typed view transitions change pages immediately.

Use one standalone client stack without tabs, splits or modal routes. Document loads, links and actions that also change other state keep their usual behavior. Omit `transition` for native targets or to publish without the slide script and CSS.

## Elements and input

### Element references

The publisher resolves ARIA and native button ID references against the plan.
A reference can name one unconditional target or a target in its own keyed row.
The `aria-controls` of a `role="tab"` button can also name a `role="tabpanel"`
drawn by a separate loop. Both loops walk the same router's `tabs` directly,
outside any conditional, filter or other loop. Both use the tab name as the key
and build the ID from the same literal prefix and suffix around the name, such
as `` aria-controls=`pane-${tab.name}` `` and `` id=`pane-${panel.name}` ``.
No other declaration may take any of the resulting IDs.
Each constant result of an admitted finite reference must name a target.
A button inside its own dialog may also use the same constant string template
as the dialog's ID. The compiler expands the component's arguments at each
call. Give each copy its own constant ID, free of collisions with other
declarations. The browser receives the authored ID and handles the command.
An alert's implicit label uses the ID of its own title.

Outside grouped lists, a button's `destructive=true` selects the system-red
role from the kernel's neutral column. The document selects the rule for
buttons that can use it. An authored button color supplies its own ink.

### Committed input and action parameters

Text input events carry committed text. The platform owns marked text:
compositionstart takes ownership, composing input does not invoke an action,
and compositionend invokes it with the final value. A trailing
input reconciles bindings without invoking the action again. The next beforeinput
or compositionstart begins a new edit. Value projections preserve marked text.
After every action the field reconciles with its binding, including bindings whose
state the action never writes. Value and text setters run only when their values
differ, so an unchanged assignment makes no DOM write. Event adaptation is
platform glue; action bodies and binding expressions are printed from the plan.

#### Focus commands and textareas

`focus(id)` looks up the target inside the owning mount after the turn
accepts its DOM and route writes. A target in the caller's keyed row takes
precedence. Otherwise the id must name a single mounted target. Publication
refuses known ambiguity. Development warns once with the id and reason
when the target is missing, outside the mount, ambiguous, inert or inside
an `aria-hidden` subtree. Disabled and unrendered controls follow the
browser's native focus rules. The browser also controls scrolling and the
focus ring.

`selectText(id)` uses the same mount and keyed row lookup as `focus(id)`.
Call it from a focus action to select the current contents of an input or
textarea once. A later click can position the caret. For decimal editing
in browsers that limit selection on number inputs, use `type="text"` with
`inputmode="decimal"` and parse the entered text in the app.

`blur()` releases the current focus inside the mount, and `blur(id)`
releases it if the active element has that id. Focus, blur and dialog
commands run in source order in the accepted turn's task. Native focus and
blur handlers run in browser order. Commands queued by a refused turn have
no effect.

Set `retainFocus=true` on a button or on a container such as a toolbar.
A mouse or touch press on the element or any descendant keeps the editor's
focus and selection. Inputs, textareas, selects and editable text inside
the container still take focus. Buttons keep their Tab order and respond
to Enter and Space when focused.

A plain `textarea` bakes its initial value as text and uses the text
control's value, input, focus and blur paths. While a composition is open,
the browser owns the marked text and selection. The app hears edits through
the input door, and a pending projection waits for composition to end.
A model rewrite in a focused textarea replaces the changed span and carries
the selection through it. Back into a recreated document offers the native
textarea's restored value to its input handler. These helpers are selected
from the plan.

### Pressables and the keyboard

A pressable is the platform's button: role `button`, pressable and
focusable. Both the static projection and the live templates emit
`<button type="button">`; one with a destination stays an anchor.
`appearance="none"` clears the background, border and padding and inherits
the font and color. Authored styles override these defaults. The browser
still handles Tab, Enter, Space, focus and the button role.
A button with `disabled=(count == 0)` has the HTML `disabled` attribute
while the count is zero. When the count changes, the browser adds or removes
the attribute on the same button.

A covered entry's content is `inert`. Its
navigation key differs from its outlet's. Only documents with entries carry the
patch's `inert` assignment.

The reset stylesheet supplies zero block margins to promoted headings and
content-box sizing to pressable buttons that need those defaults. Each rule
is selected by emitted nodes and live templates. A fully authored margin
or an authored box-sizing row needs no marker for that property.

### Double taps and the motion module

To read where the last tap of `gesture="tap(taps=2)"` lifted, end the
`dblclick` action's parameters with a `TapEvent`, as in
`action zoom(e: TapEvent)`, and write `gesture` as a literal string.
`e.offsetX` and `e.offsetY` are in CSS pixels from the top left of the
control, before translation, rotation and scale. See
[gestures](../docs/site/pages/motion.md#gestures) for a photo that zooms at
the tapped point.

A standalone publisher reads the motion module from the path in
`EXACT_WEB_MOTION_WASM`. To build that module, run this command in the
matching checkout. Add `--features tap-position` only if a `dblclick`
action takes a `TapEvent`.

```sh
cargo rustc --release --target wasm32-unknown-unknown -p exact-web-motion --lib --crate-type cdylib
```

### Authored data attributes

Declare each `data-*` word in the manifest's `data` list. Contract accepts
lowercase words separated by hyphens. The web also reserves the names it
uses for browser bookkeeping, including `data-k` and the route markers.
Strings, enum values, numbers and booleans print as HTML attribute text.
An absent option removes its attribute; an empty string leaves it present.
A live binding writes only when the attribute's presented value changes.
On a route published through `web.url_states`, every data attribute must
have a constant value. Make the value constant there or remove that
route from `web.url_states` to use a live binding.

### Access hatches

When the manifest lists a hatch's adapters only for other hosts, the web
publishes the element's authored tag, properties and children. A hatch
that lists the web needs a web adapter and the static publisher refuses
it by name. Native adapter property rows stay with their adapter. Authored
data attributes on the same element still appear in the document.

## Requests and sign-in

### Account sign-in

Configure `auth.web` in `app.json` with `kind: "cookie-session"`, `session`,
`signIn` and `signOut` paths on one account origin and a valid `auth.issuer`.
Declare `exactAccount()`, `exactSignIn()` or `exactSignOut()` in Contract to
enable the account runtime. The manifest alone leaves requests anonymous.

The three paths resolve against the page's origin by default. To use a
separate account server, set `auth.web.origin` to an HTTPS origin without a
path or query. HTTP works only on loopback. On that server, enable
[credentialed CORS](../docs/site/pages/sign-in.md#sign-in-on-the-web) for
the exact page origin and expose `Exact-Login`. Use absolute URLs on the
account origin for sources that need the session.

One live document shares its account across all visits. The router cancels
requests when their visit ends. On direct entry, even a read whose arguments
come entirely from the URL waits for session confirmation. A backend on the
account origin holds the tokens and sets an `HttpOnly` session cookie. The
page asks `session` for the public account record and posts to `signIn` and
`signOut` with an `X-Exact-Account` header. A successful sign-in may return a
`location` on the account origin or the issuer's origin. The page follows it
only over HTTPS or loopback HTTP. A successful sign-out may return a
`location` on the account origin alone. After confirming sign-out and
notifying the other tabs, only the initiating tab opens it. See
[Continue sign-out at the provider](../docs/site/pages/sign-in.md#continue-sign-out-at-the-provider)
for the server requirements.

Requests to the account origin use `credentials: 'same-origin'` when the page
shares that origin and `credentials: 'include'` otherwise. Declared requests
to other origins omit credentials. GETs use `cache: 'no-store'`.

When the login changes in this tab or another, readers show signed out,
account-scoped answers and sends reset, requests in flight stop and the
partition closes. Those sources wait for the session to confirm the login.
Tabs announce login changes on a channel named for the app and the configured
issuer. While signing out, a tab ignores messages from other tabs and sends
no session or account-scoped requests.

Each signed-in account opens its own directory in the origin private file
system. Its name combines `account-` with a prefix of the SHA-256 hash of
the app, configured issuer and subject. The root's `exactAccount` handle
provides `partition`, `list`, `read` and `write`. A listing or read checks
the login again after its I/O. A write moves the staged file into place
only while the login holds and checks again afterward. If the directory
cannot open, the handle reports storage unavailable.

The publisher refuses account endpoints off the account origin, `{secret:…}`
headers, snapshots, split regions, fragments, embedding, `keep`,
`event_streams` and a source that declares `Exact-Login`. Pages without
account operations carry none of this runtime.

All cookie sessions use Web Locks and BroadcastChannel to coordinate the
account POSTs. The session GET establishes an in-memory `Exact-Login` value.
Every source on the account origin and both account POSTs must confirm it in
both directions. See the [backend contract](../contract/reference/APP-JSON.md#web-cookie-sessions)
and [reference middleware](tests/auth-cookie/login.mjs). A mismatch clears
drafts and answers, fails queued writes and triggers a session check. A tab
that hears a new document confirm the same subject reads the session again
and clears nothing unless the generation changed.
Routed pages omit visit values from history and refuse root `persist` state.

### Request bodies

Declared request bodies use JavaScript finite-number text on web and native
hosts: `24`, `24.5`, `0` for negative zero, fixed decimal below `1e21` down to
`1e-6`, and exponents outside that range. Large numbers carry the rounded IEEE
double value. Request keys remain sorted and `none` remains `null`, including
inside records and lists. URL placeholders and argument headers use the same
number text. The request-only native writer calls the existing number formatter;
the general seam JSON codec retains its format.

`body json` leaves out a parameter that a `header` line names and the `url`
does not. For example, a login token that only the `Authorization` header
names stays out of the body. GraphQL variables keep every parameter.

A `graphql` source posts `{"query": <document>, "variables": <arguments>}`, the
bytes the runner sends. In an HTTP 2xx reply, a nonempty `errors` list fails
the read or write even if the reply includes `data`. The failure message names
the source and includes the first error's `message`. Exact checks that error's
`extensions.code` and then `extensions.errorCode`. The first nonempty string
supplies both `reason` and `code`. Otherwise `reason` is empty and `code` is
`"error"`
([GraphQL response format](https://spec.graphql.org/October2021/#sec-Response-Format)).
A page with a GraphQL read runs the transactional turn. The document's
operation is not parsed or named here: it holds one operation, and a mutation
named by a `resource` is sent as written.

### Arithmetic and refused turns

Arithmetic can produce `Infinity`, `-Infinity` or `NaN` without refusing a turn.
Converting the result to text can print any of these values. Numeric equality
in a condition follows IEEE 754.

The engine refuses non-finite numbers in state writes, numeric derives, keys
and request arguments. An action also checks the numbers inside records, lists
and options it receives or stores. If `count` is zero, the assignment
`stats = Stats(average=total / count, label="")` rolls back the whole turn.
If the average should be zero in that case, use `count == 0 ? 0 : total / count`.

On a page without routes, Exact can skip checks on state writes, numeric
derives and numbers inside action arguments. This can happen if `sum`
overflows and the page uses no arithmetic operator, or if the only arithmetic
is in props or action arguments passed to a component used more than once.
In the latter case, Exact still checks a calculation bound directly to a
numeric action parameter.

If a reply is refused, the resource keeps its old rows, clears the pending
flag and reports failure. If a continuation is refused, delivery returns
`CommitRefused` and the continuation cannot run again.

If a press appears to do nothing, check the browser console in a development
build. When a turn rolls back, Exact prints `exact: refused turn, changes undone.`
followed by the error. For example, `path("item", id)` reports `PathParameter`
when `id` is empty. Exact skips this message if the length check already
reports the error.

Exact evaluates a link's `href` when the view opens, before anyone presses
the link. If a reply supplies the item ID, wait for it before building the
path. Keep the controls that request the item outside the guard.

```contract
if id != "":
  link "Open item" href=path("item", id)
```

## Viewport

A standalone document can read `width`, `height`, `pointer`, `devicePosture`,
`horizontalViewportSegments` and `verticalViewportSegments` from `exactViewport()`.
`accessibilityTextSize: bool` is always false. Browsers have no native text size categories.
`arrangementAvailable: bool` is false. Use the authored pane layout in a browser.
`screenReader: string` is always `"unknown"`. A browser document does not
report whether a screen reader is running.
The baked size is 390 × 844 CSS pixels, from the runner's default viewport.
A read of `prefersReducedMotion: bool` follows the browser’s
`(prefers-reduced-motion: reduce)` media query. Contract’s
`when env.reducedMotion` reads the same preference. Changing it updates
mounted consumers. A page with no read installs no preference listener.

Declare `prefersContrast: string` to read the browser’s `prefers-contrast`
media feature. It reports `"more"`, `"less"`, `"custom"` or `"no-preference"`
and updates when the preference changes. The snapshot and browsers without
support use `"no-preference"`. Under `"custom"`, Badge uses the system
highlight and text colours for role tints and keeps literal fills.

The baked posture and segment counts are `continuous`, 1 and 1. Browsers
without posture or segment primitives report those same undivided viewport facts.
Posture follows the Device Posture API or the `device-posture` media feature.
Segment counts follow the columns and rows in `window.viewport.segments` or the
corresponding viewport segment media features. A document selects readers from
the union of its viewport reads. A component mounted in several places shares
its declaration's answer across those copies. Each declaration keeps its shape.
A coalesced frame samples the union once. When the sample changes, the carrier
projects its facts into the enabled declarations' shapes.
A new copy starts with the current document facts and removal leaves the
document readers available until the document retires. A viewport with the
rectangle API alone checks its segment
counts on resize, including when the API starts with a null answer. On restore
from the back-forward cache the active watchers refresh before the carrier
samples the resource.
Activation carries the runner's settled resource values, including dormant
placeholders, so adoption reproduces the snapshot before the first measured
observation enters through the subscription door.

Before the mount, a small script compares viewport facts read by mounted
bodies, their state initializers and active membership expressions with their
baked answers. Membership includes active regions with no rendered descendants.
The guard includes resource gates reached through derives and other resources.
CSS still answers pointer style selections, and the guard watches pointer answers used as text.
If a viewport change opens such a gate, the guard hides the dormant snapshot until
activation settles the current value. A fact used only in constant comparisons
is compared by those answers. A whole-value read compares the fact itself.
The carrier keys each delivery by the reads of its declaration.
A shared fact change can update a declaration that reads the whole value while
leaving a comparison-only declaration undelivered when its answers stay equal.
An opening gate or explicit refresh stages its observation and key with the row's turn.
A committed refresh reconciles with the next frame even if the platform returns
to its last sampled facts.
Adoption names the baked DOM. Viewport-dependent state starts from the first
accepted observation and keeps its value on later viewport changes.
If the host inserts an element before a retained list, the element stays
before the list through edits and viewport changes.
The screen-only rule uses visibility:hidden and preserves the snapshot's box. Its
style lives in the head, outside the patcher's children. The first turn's return,
an activation error, or a 1,000 ms timer removes the rule. Without script and in
print the snapshot remains visible. Equal answers show the snapshot immediately.

## Lengths and paint

### Lengths and insets

Dimension properties read the kernel's length grammar, including percentages,
`calc()`, `min()`, `max()`, `clamp()` and `env()`. The browser resolves the
printed CSS against its own geometry. Indexed `viewport-segment-*` variables
keep their CSS names and indices.

Exact's corner-safe-area, layout-margin and readable-content variables,
including the corner variants of layout margins and readable content, read
the browser's `env(safe-area-inset-*)` for the named edge. This is the kernel's
fallback on a host that supplies safe-area insets without separate regions.

A document that reads a local inset defines all four
`--exact-safe-area-inset-*` properties from the browser's corresponding
`env(safe-area-inset-*)` values. An embedded publication defines them on its
root. Authored content-owner overrides are refused by custom property name.

A bound length can choose between finite string alternatives and interpolate
them into a calculation. Shared Boolean tests keep the same value throughout
the interpolation. With K distinct tests, at most 2^K alternatives reach the
length grammar, and each distinct reachable string is checked once.

A string field of a live record has no finite alternatives. The publisher
follows it through a derive, an option, nested list rows and list
operations such as `filter`, `slice`, `map`, `concat`, `flat`, `sortBy`,
`first`, `at` and `find`. `web.static-required` refuses that length at its
property, even when a press first mounts the element. For a changing
percentage, bind a numeric field with a fixed unit, as in
`` width=`${item.percent}%` ``.

For lengths that accept a number, the publisher rules out a row's string
field if it can prove the list is empty. For example, in
`width=(first(items.slice(0, 0))?.size ?? "50%")` it checks only the
fallback `"50%"`. It also accepts `width=row.size` in a `for` loop over
`items.filter(i => false)` or in the `some(row)` arm of a `match` on
that list's first item. It still checks other lengths in the body and
ignores conditions on enclosing views, even when an `if` would guarantee
an empty list.

The publisher keeps up to 16 distinct numeric stops for a bound length.
Offsets, box dimensions, flex basis, flex factors and scale can also read
continuous numbers. Each number must be finite. Offsets and scale allow
negative values. Sizes and flex factors must be nonnegative.

A line height must be nonnegative. Use `line-height=n` to multiply the font
size by `n`, or `` line-height=`${n}px` `` for a length. Write `aspect-ratio=n`
for a ratio of `n` to 1 or `` aspect-ratio=`${w} / ${h}` `` for two nonnegative
terms. A transform origin takes one or two signed pixel lengths, as in
`` transform-origin=`${x}px ${y}px` ``. SVG positions (`x`, `y`, `cx`, `cy`) can
be negative. SVG radii (`r`, `rx`, `ry`) must be nonnegative.

A length may interpolate one number followed by `px`, `%`, `em`, `rem`, `vw`,
`vh`, `vmin`, `vmax`, `svw`, `svh`, `lvw`, `lvh`, `dvw` or `dvh`. The property
must accept that unit as a literal. For example, `` width=`${size}em` ``
scales with the element's font size, and `width=pct(progress)` can use a
function that returns `` `${round(progress)}%` ``. The page checks the number
before applying the unit.

In `calc()`, `min()`, `max()` and `clamp()`, each slot supplies a complete
number before `px` or `%`, or a unitless factor or divisor. For example,
`` width=`calc(${span} * (100% - ${gap}px) / ${columns})` `` sizes a grid
item and `` left=`calc(${at}% - 2px)` `` positions a slider thumb.

Write a divisor as a nonzero number or one slot. To divide by a computed
value, put the calculation inside the slot, as in `` width=`calc(100% / ${n + 1})` ``.
The publisher checks the expression with a sample value in each slot.
The page accepts fractions and keeps the last valid length if a slot is
negative or nonfinite, or if a divisor is zero.

Use `translate` with one or two pixel lengths and `scale` with a number. Grid rows
and columns accept up to 16 tracks in `px` or `fr`. Write the units in the
template and interpolate only the numbers.

The page publishes its initial lengths in markup. In an accepted turn the
shared style writer assigns the `style` attribute once per node with at least
one changed bound declaration. Every other node and every turn without a
changed declaration receives zero style assignments. Refused and dropped turns
write zero. A frame, scroll, resize or browser inset change evaluates zero
bound lengths and makes zero style assignments. On a turn that changes a
binding input the retained evaluator can visit each length that reads it.

### Repeating tiles

An SVG `pattern` repeats a single drawing. Bind `x` and `y` to the pan offset
and bind `width` and `height` to the tile spacing. With
`patternUnits="userSpaceOnUse"`, these lengths use the SVG’s coordinate system.
A ruler and its rows can share the same pattern by using the same `fill` URL.

```text
svg width="100%" height=48:
  defs:
    pattern id="ticks" x=origin width=spacing height=8 patternUnits="userSpaceOnUse":
      rect width=1 height=8 fill="#ffffff"
  rect width="100%" height=8 fill="url(#ticks)"
  rect y=16 width="100%" height=8 fill="url(#ticks)"
```

### Box shadows

The snapshot and live binding use the kernel's CSS writer for up to eight
shadows, including inset shadows. The first shadow paints on top. Each layer
accepts pixel offsets, nonnegative blur, signed spread and a fixed or
`light-dark` colour. Invalid lengths keep the runner's grammar refusal.

A constant shadow ships CSS and no script in release. A state-bound shadow
selects a transaction when its site is in the document's settled tree. A local
shadow toggle uses the transport-free transaction runtime, including in
literal build routes whose activated view and actions leave the router unread.
The development property map includes `box_shadow` when the plan uses it.

A mounted paired shadow, including a finite alternative of a mounted live
binding, enables `color-scheme` on the document or the fragment mount. The
automatic scheme declares `light dark`; the manifest's `userInterfaceStyle`
declares just `light` or `dark` from first paint, even on a plain page or a
page with a single palette. An authored subtree scheme takes precedence.
Fixed and empty shadows leave the page's scheme alone.

Development can apply edits to the fixed style table. A token edit that
changes a live shadow alternative requires a rebuild. Source and token edits
that change which documents declare a paired shadow scheme also require a
rebuild. The edit checks the emitted scheme and alternatives before returning
a style table.

### Browser layout and style defaults

| Case | Current behaviour |
| --- | --- |
| Adjacent images and outer SVGs in a plain block | Inline baseline alignment leaves the text descent below them. |
| A link with an href in a plain block | The browser supplies inline flow and an underline. |
| A horizontal rule | The browser supplies its margins and inset border. |
| A padded search field with an explicit width | Native search input keeps border-box sizing. |
