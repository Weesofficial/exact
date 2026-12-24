<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Data on the web

## Data layers and `app.ts`

Author app logic on the `Contract -> .ts -> Rust` ladder:

- **Declared HTTP reads and mutations:** write `source` blocks (`url`, `method`, `body json`, `header`) in Contract and call them from `resource` and `mutation` (`send`).
- **Reads that stay up to date:** add `live` to a `source` to [show other people's changes](../docs/site/pages/contract.md#keep-a-resource-up-to-date). A page asks from the browser, so a source on another origin needs CORS as any read does. A hidden tab stops asking and asks at once when it returns.
- **Durable local rows** on hosts with an origin collection port use Contract `collection` and `write`. For static publication, see [Offline data on the web](#offline-data-on-the-web).
- **TypeScript (`app.ts`)** exports one named function per Contract source. Declare [clock and UUID grants](../docs/site/pages/typescript.md#what-a-function-can-use) in the entry module to use those operations in a function. Share helpers with named relative imports such as `import { label } from "./effects/label"`, which the web resolves to `effects/label.ts` or else `effects/label/index.ts`. Static web checks every imported `.ts` file inside the app, up to 256 KiB per file, and publishes the group as browser ES modules. A relative file reached only through type imports, such as `import type { Name } from "./types"` or `import("./types").Name`, joins the signature check and is not published. Use declared Contract sources for HTTP mutations and authenticated requests. A keyed resource can call the same export for each item. For example, `resource answers = read(id) for id in ids as shape string` calls `read(id)` and returns answers in the order of `ids`.

With the TypeScript tools installed, `exact check web` and static publication check the selected `app.ts` files against the same generated source declarations as `contract build`. A call such as `greet(name)` cannot use an export requiring both `name` and `suffix`. Supply the second argument or make it optional in the export. Editor checks use the supplied Contract buffers.

When the installed toolchain pins the TypeScript tools, Exact fetches them on first use and stops if it cannot verify them. With a source build or a release without that pin, [install the tools locally](../docs/site/pages/start.md#typescript-tools). If the local tools are unavailable, `web.ts-check-skipped` reports the missing signature check. The publisher still checks imports, exports and purity.

### Calling an API after web sign-in

For a page at `https://app.example.org` whose API requires a bearer token, expose the API through a backend on `https://app.example.org`. Configure `auth.web.kind` as `cookie-session` and set its `session`, `signIn` and `signOut` paths. The backend holds the token and sets an `HttpOnly`, `Secure`, `SameSite=Lax` session cookie. For a static site, set `auth.web.origin` to a separate HTTPS backend such as `https://api.example.org`, configure credentialed CORS there and change the source URL to that origin. The backend checks the session and adds the bearer header when it calls the upstream API.

```contract
type Profile = { name: string }

source me() -> Profile:
  url "https://app.example.org/api/me"
```

Read `exactAccount()` in a resource named `account` and gate the `me()` resource on `account.state == "signed-in"`. The manifest alone leaves requests anonymous. Send writes to the same backend using a declared source and mutation. The web publisher refuses a `{secret:…}` source header.

All routes in a live, whole document share the session. A routed account page keeps drafts in memory and refuses `persist`. Use the [login middleware](tests/auth-cookie/login.mjs) on every source on the account origin and both account POSTs. It checks the reserved `Exact-Login` header against the cookie before calling the API and confirms the same login on every accepted answer. Follow the [backend contract](../contract/reference/APP-JSON.md#web-cookie-sessions) even on pages without routes. See the [account manifest](tests/auth-cookie/app.json), [Contract reads and writes](tests/auth-cookie/app.contract) and [two-route example](tests/auth-cookie/routed.contract).

Until the session check commits, Exact holds declared HTTP and app source reads and refuses sends. A login change clears their answers and discards late replies. A confirmed signed-out visitor can still run public sources.

An account page with app sources needs the TypeScript tools, even for a default-mode `app.ts`. Exact fetches them if the installed toolchain pins them. Otherwise, [install the tools locally](../docs/site/pages/start.md#typescript-tools). Use literal import paths. Exact bundles the source entry and its helpers, including lazy imports, into one factory. Calls share an instance until the login ends. The first call after the next confirmation creates a fresh instance, even if the same person signs in again.

The web publisher refuses app-owned views, game surfaces and package providers alongside account operations. Their instances can outlive a login. This includes local package imports in `app.ts`, standard package operations and the clipboard adapter for `copyText`. Use built-in elements and declared HTTP or app sources on these pages.

On every standalone account page, persisted root state belongs to the signed-in subject for the app and issuer. This applies with or without TypeScript, including window settings. While signed out, changes stay in memory.

**Upgrading an account page.** Files and settings saved under shared keys have no known owner. The browser leaves them on disk and never opens or imports them on the account page. Each account starts with an empty file store and the declared defaults.

### Porting an Exact 2 data module

Give each Contract source a named export in `app.ts`. For example, a call to `hello(n)` selects `export function hello(n: number)`. Move shared computation into local TypeScript modules. On the web those modules become ESM. The mobile TypeScript toolchain compiles app logic to `.ibc` for ibex3.

A mutation can also request a pure result from a named TypeScript export. For example, `send saved = formatDraft(draft)` calls `export function formatDraft(draft)` after the action commits. The reply must match the mutation’s declared shape. On success the mutation refreshes its resources and runs its `then` action.

Use `on failed(e)` to act once per accepted failure. The handler gets that send's error even if a retry has already finished. Inside the handler, `saved = none` clears only that failure. Cancelled or superseded requests and replies to a retired component never call the handler.

```contract
  state note = ""
  mutation saved as shape bool then done
    on failed(e):
      saved = none
      note = "Couldn't save."
  action done:
    note = "Saved."
```

When a resource's or mutation's TypeScript export throws or rejects, the `code` of its `Failure` is the error's `code` data property, such as `"E_CONFLICT"`, if that is a string of 1 to 64 printable ASCII characters without spaces. Otherwise the code is `"error"`. Read it with `match failure(saved) { case some(x) => x.code, case none => "" }`.

On an HTTP status outside 200–299, Exact checks the JSON object's own top-level `reason` first, then the field named by `refusal` on the source or its `api`. The first nonempty string supplies both `Failure.code` and `Failure.reason`. For example, with `refusal "error"`, a 409 with `{"error":"duplicate_post"}` gives `"duplicate_post"` for both. If neither field qualifies, `code` is `"error"` and `reason` is `""`. Only successful replies use `pointer`.

Move each authenticated write from the old `answer` dispatcher to a declared HTTP source. The source owns the method, URL, headers and body. The action sends the mutation and its `refreshes` clause names the reads to reload. Express an optimistic local change on the web as a Contract state write and handle the mutation's pending and failure states in the UI.

A keyed read can use a declared HTTP source or a pure TypeScript export. Members retain their identity across reordering. Removing a key releases that member, and a late answer cannot replace a value after the key returns. File access and native operations need their own host capabilities.

On a page without account operations, a web action can keep `copyText(value)` when `app.json` declares the `clipboard.write` grant.

Use `openURL(url)` to open a new tab or `share(title=, text=, url=)` to ask the browser to share a link. Both need an active user gesture. URLs must use HTTP or HTTPS, or start with a single `/`. The web host rejects credentials in URLs, file shares, and completion handlers for `openURL`.

### Trusted browser sources

If a source needs browser APIs, opt in with `"modules": ["app-sources"]` in `app.json`. This gives the module the page's full origin privileges. Publish only trusted code and keep secrets out of the module and its assets.

Without a `modules/web` directory, export a function for each source from `app.ts`. The publisher checks the signatures with the TypeScript tools and bundles the selected exports with esbuild. Functions can share module state and call a helper with `await import('./helper')`. Declare public settings in `app.json` with `"env": ["API_BASE_URL"]` and read them directly as `import.meta.env.API_BASE_URL`. The build takes the first value from the environment, `.env.local` or `.env` beside `app.json`. A missing value is `undefined`.

In this mode, named TypeScript sources can read `import.meta.storage.fs` in the entry or an imported helper. The publisher includes this adapter only when selected. The browser stores bytes in IndexedDB under the site's origin and `app.id`. On an account page the database also depends on the configured issuer and the signed-in subject. File calls fail while signed out. Returning to an account reopens its files.

Trusted code runs in the page’s realm. A login change retires Exact’s requests, streams and file handles. It cannot clear browser globals or direct browser storage, stop your timers and workers, remove your event listeners or cancel your own network calls. These can retain the previous login’s data. Use declared HTTP sources for account requests. Only they get the host’s `Exact-Login` check on the account origin.

On account pages, avoid the name `then` for trusted sources. JavaScript calls that method when resolving the module promise. In `modules/web`, reserve `destroy` and `dispose` for cleanup. The publisher refuses source declarations that collide with those hooks.

Avoid background work that outlives a named `app.ts` call. Named exports have no cleanup hook. If a source needs one, return a `destroy()` method from `implementation()` in `modules/web/index.mjs`. Use it to clear timers, unregister listeners, terminate workers and abort pending work when Exact retires the instance.

```ts
export async function queueNote(text: string) {
  const { fs } = import.meta.storage
  const queue = fs.directories.data + "/pending"
  const row = JSON.stringify({ text }) + "\n"
  await fs.appendFile(queue, new TextEncoder().encode(row))
  return true
}
```

Use one filename directly under `fs.directories.data` or `fs.directories.cache`. Both directories persist across reloads. To read an attachment, call `await fs.readFile(path)` for an `ArrayBuffer`. A missing file rejects with `NotFoundError`. Use `readdir(directory)` for sorted names and `rm(path)` to remove a file.

`writeFile` and `atomicWriteFile` replace one file. `appendFile` creates it if absent and serializes concurrent appends. Each accepts an `ArrayBuffer` or `Uint8Array` and resolves after its transaction commits. Keep queues bounded because appending copies the current file. Handle quota and permission failures before reporting success. Browser storage can be cleared or evicted. Keep credentials out of them.

To supply a separate web implementation, export `implementation()` from `modules/web/index.mjs` and return an object with a method for each app source. The presence of `modules/web` disables the `app.ts` bundle. An `index.js` page module alone cannot provide app sources. Return any `pickFiles` and `saveFile` handlers on the same object as the source methods. To use the TypeScript bundle instead, move `modules/web` outside the app and export the handlers and sources by name from `app.ts`.

To receive each choice, bind `change=receive` to an `input type="file"` and declare `action receive(files: Picked[])`. The picker clears after each choice so a person can choose the same file twice. The browser then says that no file is chosen. Show the file name in the app.

For a file drop, bind `drop=receive` to the target and declare `action receive(e: DragEvent)`. The browser passes the dropped files to `pickFiles` as an array of `File` objects. Return one picked record per file in order. The action receives each record’s `path` in `e.files`. If the action takes no event, it needs no picker. Text drops keep their browser behavior.

To preview a picked file, return `URL.createObjectURL(file)` as its `path` and bind that value to an `image`, `video` or `audio` source. For streaming playback, the module can return `URL.createObjectURL(mediaSource)` for a `video` or `audio` element. Call `URL.revokeObjectURL(url)` when the app no longer needs the URL. Links and literal sources in Contract refuse `blob:` URLs.

Set `fn.pure = true` on a source method only if it computes its result from its arguments and has no side effects. Once the app module loads, the host can run an ordinary marked read before commit and discard its result on rollback. Paged reads and mutations still start after commit. For all three calls the host rejects streams and promises from marked methods before decoding the reply. Unmarked methods may return promises.

Methods take positional arguments and may return promises. Contract checks the reply shape. An ordinary read may also return a `ReadableStream` of replies. Its reader stays live until the stream ends, the request changes, its gate closes or the page retires. Implement `cancel()` to release the underlying connection. `current(read)` stays true while refreshing the same arguments, including changes to trailing `with` values.

A committed reply can feed a new read, even when the two reads change roles after navigation. Exact checks each key again before dispatch. Include the team or grant in the request key and check `current(read)` and the grant in the reply before using private data. Keep each chain of requests finite. A cycle through pending flags, page gates or derives still fails the order check. See [the stream and file tests](tests/app-data-browser.test.mjs).

### Offline data on the web

Run `exact check web app.contract --json` in the app directory before porting a collection. The unqualified check accepts both Notes declarations. Host admission depends on where the rows live.

| Target | [Local fixture](../apps/notes/fixtures/local/app.contract) (local rows) | [Notes release](../apps/notes/release/app.contract) (account rows) |
| --- | --- | --- |
| Static web | Refused | Refused |
| Android | Refused | Refused |
| iOS | Qualification build only | Admitted by the account build |
| macOS | Admitted by the native host | Refused |
| Linux | Admitted by the native host | Admitted by the account build |

A static web build cannot open a collection. Both `exact check web` and `exact --static-web build` report `web.input-invalid` at the collection's declaration, and the build publishes no site.

For a small preference or draft, declare a root slot such as `state draft = "" persist`. Its default storage key includes the plan digest and its JSON save limit is 65,536 UTF-16 code units. To carry it across publications on the same origin, list `"draft": {}` in `web_settings.slots` and keep the namespace, version and slot name stable. To keep a choice in the current tab across reloads, use `"draft": {"scope": "window"}`. This reads and writes sessionStorage. Each stable value must fit in 16 KiB of UTF-8 JSON. Both forms support scalars, optional scalars and scalar lists.

Open tabs that share a localStorage key pick up each other's changes without reloading. Removing the key or clearing localStorage restores the declared default in the other tabs. Invalid values leave the current setting alone. A page saves only values that differ from what it loaded, last saved or received from another tab. The page retries a failed save on its next accepted turn.

```json
{
  "web_settings": {
    "version": 1,
    "slots": {
      "draft": {},
      "units": { "from": [{ "key": "editor:prefs", "path": ["units"] }] }
    }
  }
}
```

`namespace` defaults to the app's `app.id`. Each slot names a root state declared `persist`. On pages without account operations, a `from` entry imports a value that an older page saved under another key, and its `path` selects a field of that JSON value.

For an offline web editor without account operations, store rows in IndexedDB from an app-owned view. Declare the view tag (for example, `"modules": ["diary-editor"]`) in `app.json` and mount `diary-editor` in Contract. Implement the view in `modules/web/index.js` and keep shared calculations in pure TypeScript. The module exports `abi = 1` and the functions `create`, `setProps` and `destroy`.

Open a database with a stable app-specific name and create an object store with `keyPath: "id"` during its version upgrade. Read an entry with `get(id)`. Save an insert or edit with `put(record)` in a `readwrite` transaction, keeping the same ID on edits. Report success when the transaction completes, surface open or transaction failures to the editor, and close the database when the view is destroyed. The same browser profile and serving origin can reopen those rows after publication. The view owns schema upgrades. If it syncs edits, store each pending edit with its retry ID and reuse that ID on retry. Local writes work offline once the page has loaded. An offline launch also needs a cached page and assets.

### Reads and saves in a routed form

Use the declarative `outlet` when a screen owns the request. A fixed child of a route can declare a resource with arguments supplied by that route. In [the visits example](tests/routes/visits.contract) two copies of the section own different reads. Back restores the surviving visit's values. A conditional section, a hand-written loop or a child-local state key needs a different owner. Put that read on a stable ancestor and pass its result down.

Keep drafts in the editor. For a save that can outlive Back, pass in an action from the root. The [settings example](tests/routes/settings.contract) has four independent edits, one operation in flight and an explicit reload. It sends the loaded revision with each edit. Reload updates the saved snapshot and leaves drafts alone. A forced refresh covers the whole lifted resource family, so this example opens one editor at a time.

Losing a response leaves the write outcome unknown. Prefer retrying with the same operation key and payload if the endpoint supports idempotency. The example exercises a non-idempotent append instead. Its service scopes operation numbers to a single session and can atomically reject a still unseen request. Only use Resolve with that guarantee. A new tab or a page reload needs a new namespace. A durable outbox requires persistence before dispatch.

### Formatted replies and ordered history

Use plain `text` for live editable content. For a formatted response after publication, a service can send ordered runs of `{ text: string, strong: bool, code: bool }`. A Rust producer can call [`exact_markdown::reply_runs`](../markdown/src/reply.rs) on one complete message. It returns literal text for unsupported formatting and declines messages over 2,048 bytes. Render each run as text. Keep the choice of font and weight in the view. A link in a reply grants no action.

The [history example](tests/routes/replies.contract) fetches a page on demand and keeps eight entries. It validates the echoed feed and cursor, sequence order and run bounds before replacing visible state. More fetches the next page. Snapshot explicitly replaces history after expiry. This requires a history API. It cannot subscribe to a server that only sends events. The [browser tests](tests/routed-input-mutation-browser.test.mjs) supply example service responses for all three screens.

For an editor buffer, `exact check --strict --stdin` checks preview admission against that buffer and saved imports. For a web release, also run `exact --static-web build APP --out NEW_DIRECTORY`. A strict preview check alone cannot establish publishability.


## Follow a declared stream

The [reply viewer](tests/fixtures/live-replies/app.contract) follows a same-origin GET. In [app.json](tests/fixtures/live-replies/app.json), `event_streams.event.on_event` names the root action that runs once per decoded event. Set `idle_ms` to the longest expected gap between bytes. Send a comment heartbeat to keep an otherwise quiet connection open. This standalone web beta needs an unkeyed resource without arguments, a pointer, an Accept override or `keep`. Optional `on_open` and `on_end` callbacks take no arguments. Callbacks cannot refresh resources. To fetch paginated history alongside a stream, declare a separate resource with `pages`.

For the example, send HTTP 200 with Content-Type `text/event-stream`. End each record with a blank line.

```text
data: {"snapshot":true,"text":"Build started"}

data: {"snapshot":false,"text":"**Tests passed**"}

```

A malformed event stops this reader. Earlier commits remain visible. Refresh explicitly to reconnect. Use a new snapshot or a separate history request to recover a gap. The example preserves order within one connection. It offers no replay guarantee. Other targets refuse the stream declaration. Use the static web build to check this entry.

## Preview a selected Markdown document

Turn on `"web_live_markdown": true` in the manifest and use `text event.text markup="markdown"` for a single reply. For a transcript, read a list field directly from a live resource or pass the field to a component as a list prop. The resource can wait for startup with a `when` gate.

```contract
for entry in reply.entries key=entry.id:
  column gap=4:
    text entry.id
    if entry.assistant:
      text entry.text markup="markdown" testId=entry.id
    else:
      text entry.text
```

Use a stable row field as the key. The reader formats only the selected text, so a user message like `**hello**` stays literal. Moving a reply preserves its formatting without parsing it again.

A row can use a `column` or `row` with numeric `gap` and `padding`. Keep a single Markdown binding across all branches. Beside it or in either arm of a row condition, you can show plain text from a literal or row field, offer a button or list files. For example, a change card can use these children in the `else` arm when the app tracks a selected ID and each entry carries a list of files.

```contract
button (selected == entry.id ? "Hide" : "Review") press=choose(entry.id) aria-expanded=(selected == entry.id)
for file in entry.files key=file.name:
  text file.name
```

A button takes one row field as its action argument. Its label, `aria-expanded` and `disabled` can read state. Read a nested list directly from the row and key it by a field of its own items. Each item can show plain text from literals or its own fields. Keep handlers off the Markdown text and leave the outer list unfiltered and unwindowed. A precomputed row still requires a single unconditional Markdown text with constant properties.

A client-routed page can read a transcript from a serving source, even with no buttons or editor. Use a resource gate to wait for startup. Keep event streams in a standalone entry. Snapshots, fragments and static page enumeration still exclude the live reader.

The publisher includes the shared Rust reader only for a changing binding. The bundled server uses the recorded script digests and `'wasm-unsafe-eval'` on this page. On an external host use its recorded `reader_policies` header. If the reader is unavailable the original text stays visible. Links, images and values above 16 KiB or 512 pieces also stay literal. Use typed runs for feeds.

### Quote across a Markdown preview

An app can draw a card or a grid between paragraphs and still receive one selection in the original Markdown. Declare `"data": ["markdown-source"]` in `app.json`. Give the preview column the full source and a `selectionchange` handler. Give each block the exact source it replaces, including any fence markers, attributes and link destinations.

```contract
component App:
  state quote = ""
  state grid = "```ui:grid columns=2\n[Runs](ref:page/d3)\n[Notes](ref:page/d5)\n```"
  derive source = "**Before**\n\n" + grid + "\n\nAfter."
  action pick(s: Selection):
    quote = s.text
  view:
    column gap=16:
      column user-select="text" data-markdown-source=source selectionchange=pick:
        text "**Before**" markup="markdown"
        column data-markdown-source=grid display="grid" grid-template-columns="1fr 1fr":
          text "Total runs"
          text "Weekly notes"
        text "After."
      text quote
```

Use direct children in source order. Write Markdown paragraphs directly in the column. Reusing a paragraph component at several sites can lose its source offsets. Each child is a plain or Markdown paragraph, or a block with its own `data-markdown-source`. Keep any line breaks between pieces in the full source. The app chooses which blocks to draw and what their controls do. Leave unrecognized input in a paragraph.

`Selection.start` and `end` are UTF-16 offsets with an exclusive end. `text` is the corresponding source slice. Selecting part of a card includes the whole block. Starting at the end of a card or stopping at its start leaves it out. The browser keeps its own highlight and Copy behavior.

Clearing a selection, changing the source, replacing literal text with formatted paragraphs or supplying mismatched pieces clears a previous quote once. A new selection made during the update stays active. With no previous quote, a click or a selection that cannot be mapped sends no action.

## Edit plain text with mentions

Declare a prefix and supply a face keyed by the full source token. A prefix token becomes a pill when it starts a word, ends in whitespace and has a matching face. The field keeps the original text, including any Markdown punctuation.

```contract
atom mention prefix="@" role="none"

component Recipients:
  state draft = "*word* for @ada there\n# not a heading"
  state faces: AtomFace[] = []
  action edit(v: string):
    draft = v
    faces = [AtomFace(source="@ada", label="Ada", icon="", title="Ada", color="", backgroundColor="", direction="", ariaLabel="")]
  view:
    column:
      textarea aria-label="Message" value=draft input=edit atoms="mention" atomFaces=faces
      text draft
```

Here the first edit draws `@ada` as “Ada”. With `role="none"` the label reads inline. Pressing the pill selects its source. Copying that selection writes `@ada` as plain text. The field's `select` handler receives a `MarkdownSelection` with that source in `atom` and all formatting commands unavailable.

For a Markdown field, add `markup="markdown"`. This also allows link atoms. Both kinds of field use the styled editor automatically on the web. Keep the source, declarations and face keys within 128 KiB combined. If the editor cannot load, the field shows the source. Use `color` and `backgroundColor` on each face to style the label and pill. The web field draws text labels only.

## Edit a Markdown document

Use `textarea markup="markdown"` for source edits. The field's `selectionchange` handler receives an `InputEvent` with UTF-16 offsets. Its `select` handler receives a `MarkdownSelection`. To apply a toolbar command, use `format("draft", "bold")` with the field's ID. The editor needs WebAssembly and accepts up to 128 KiB of source and command text per edit. Without WebAssembly, the field still accepts plain text. An editor can share a publication with routed pages and static page enumeration; snapshots and fragments exclude it.

To move one block in a focused, writable field on the web, call `format("draft", "moveBlockUp")` or `format("draft", "moveBlockDown")`. Write the command as a string literal so the publisher includes block moves only when needed. Your app chooses the keys. This example uses Control+Shift+Up and Control+Shift+Down.

```contract
component App:
  state body = "# Weekly review\n\nTwo runs failed on Tuesday.\n\nOnboarding plan"
  action reorder(key: string, e: KeyboardEvent):
    if !e.isComposing && e.ctrlKey && e.shiftKey && !e.altKey && !e.metaKey:
      if key == "ArrowUp":
        preventDefault()
        format("draft", "moveBlockUp")
      elif key == "ArrowDown":
        preventDefault()
        format("draft", "moveBlockDown")
  view:
    textarea id="draft" aria-label="Draft" bind=body markup="markdown" keydown=reorder
```

The block containing the caret or selection trades places with one neighbor. Lists, quotes and fenced code move whole. The selection follows the block, and one Undo restores the previous text. Nothing moves during composition, across multiple selected blocks, on a blank separator or past either end of the document.

Set `"web_styled_markdown": true` to hide Markdown syntax in fields mounted on the client. Each field uses the reader's styles, keeps Markdown in its value and reports source offsets. Undo and redo stay with that field and reset when a new value replaces the draft. Server-rendered fields and browsers without plaintext editing support retain a native textarea.

A styled field with `maxlength` refuses an edit, `format` or `setRangeText` command that leaves the source above the limit, counted in UTF-16 code units, unless the result is shorter. A draft saved above the limit therefore accepts only edits or commands that shorten it, while undo and redo can still restore a saved state above the limit. In a native Markdown textarea, a `format` or `setRangeText` command whose result exceeds `maxlength` leaves the field unchanged, even when the result is shorter than the current draft. A refused `format` or `setRangeText` command does not move focus in either field.

Declare `markdown-paragraphs` in the manifest's `data` list and set `data-markdown-paragraphs="true"` on the field to start a new paragraph with Enter. Shift+Enter inserts a line break. In a list or quote, both keys continue the block.

With `web_live_markdown` enabled and no static page enumeration, an editor page can also preview changing text in keyed rows and routes. The reader accepts up to 64 KiB and 512 pieces when one of the options below is active. Its `selectionchange` handler receives UTF-16 source offsets, even inside a table cell.

Declare any of the following data keys in the app manifest and set the attribute to `"true"` on the Markdown text.

- `data-markdown-links` enables HTTP, HTTPS and root-relative links. They open in a new tab without an opener or referrer.
- `data-markdown-tables` draws pipe tables with column headers.
- `data-markdown-source-selection` reports a caret on click or tap and a range after a mouse drag. Use it to open the editor at the selected text. Links keep their own actions.
- `data-markdown-preview` shows only the first line as plain text. It overrides links and reduces a table to its headings.
