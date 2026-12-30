<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Data on the web

## Data layers and `app.ts`

Author app logic on the `Contract -> .ts -> Rust` ladder:

- **Declared HTTP reads and mutations:** write `source` blocks (`url`, `method`, `body json`, `header`) in Contract and call them from `resource` and `mutation` (`send`).
- **Reads that stay up to date:** add `live` to a `source` to [show other people's changes](../docs/site/pages/contract.md#keep-a-resource-up-to-date). A page asks from the browser, so a source on another origin needs CORS as any read does. A hidden tab stops asking and asks at once when it returns.
- **Pictures that need a header:** declare a source that [answers an `Image`](../docs/site/pages/contract.md#show-a-picture-that-needs-a-header). The page fetches it and gives `image` a `blob:` address, which it revokes when the resource lets go. If `host.web.csp` names `img-src`, the build adds `blob:` to it for such an app only.
- **Requests that never end:** a browser sets no limit on a request. Add [`timeout`](../docs/site/pages/contract.md#limit-how-long-a-request-may-take) to a `source` or an `api`.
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

All routes in a live, whole document share the session. A routed account page keeps drafts in memory and refuses `persist` and `restore`. Use the [login middleware](tests/auth-cookie/login.mjs) on every source on the account origin and both account POSTs. It checks the reserved `Exact-Login` header against the cookie before calling the API and confirms the same login on every accepted answer. Follow the [backend contract](../contract/reference/APP-JSON.md#web-cookie-sessions) even on pages without routes. See the [account manifest](tests/auth-cookie/app.json), [Contract reads and writes](tests/auth-cookie/app.contract) and [two-route example](tests/auth-cookie/routed.contract).

Until the session check commits, Exact holds declared HTTP and app source reads and refuses sends. A login change clears their answers and discards late replies. A confirmed signed-out visitor can still run public sources.

An account page with app sources needs the TypeScript tools, even for a default-mode `app.ts`. Exact fetches them if the installed toolchain pins them. Otherwise, [install the tools locally](../docs/site/pages/start.md#typescript-tools). Use literal import paths. Exact bundles the source entry and its helpers, including lazy imports, into one factory. Calls share an instance until the login ends. The first call after the next confirmation creates a fresh instance, even if the same person signs in again.

An account page can import `writeText` and `writeHtml` from the [clipboard package](../modules/PACKAGES.md#exactclipboard) in Contract or in a default `app.ts` source. The web publisher refuses other package operations, local package imports in `app.ts`, app-owned views and game surfaces because their state and callbacks can outlive a login. Use built-in elements and declared HTTP or app sources on these pages.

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

On an HTTP status outside 200–299, Exact checks the JSON object's own top-level `reason` first, then the member that `refusal` names on the source or its `api`, or the nested one at its JSON Pointer. The first nonempty string supplies both `Failure.code` and `Failure.reason`. For example, with `refusal "error"`, a 409 with `{"error":"duplicate_post"}` gives `"duplicate_post"` for both. If neither field qualifies, `code` is `"error"` and `reason` is `""`. Only successful replies use `pointer`.

Move each authenticated write from the old `answer` dispatcher to a declared HTTP source. The source owns the method, URL, headers and body. The action sends the mutation and its `refreshes` clause names the reads to reload. Express an optimistic local change on the web as a Contract state write and handle the mutation's pending and failure states in the UI.

A keyed read can use a declared HTTP source or a pure TypeScript export. Members retain their identity across reordering. Removing a key releases that member, and a late answer cannot replace a value after the key returns. File access and native operations need their own host capabilities.

To copy plain text from a button press, call `copyText(value)` and declare the `clipboard.write` grant in `app.json`. On account pages the same grant also allows `writeText` and `writeHtml` from the [clipboard package](../modules/PACKAGES.md#exactclipboard). In Contract, `writeText` has no reply. Send `writeHtml` to a string mutation to check whether the browser allowed the copy. When the login changes, Exact drops queued writes and ignores late answers. It cannot undo a write already handed to the browser.

Use `openURL(url)` to open a new tab or `share(title=, text=, url=)` to ask the browser to share a link. Both need an active user gesture. URLs must use HTTP or HTTPS, or start with a single `/`. The web host rejects credentials in URLs and completion handlers for `openURL`.

### Trusted browser sources

If a source needs browser APIs, opt in with `"modules": ["app-sources"]` in `app.json`. This gives the module the page's full origin privileges. Publish only trusted code and keep secrets out of the module and its assets.

Without a `modules/web` directory, export a function for each source from `app.ts`. The publisher checks the signatures with the TypeScript tools and bundles the selected exports with esbuild. Functions can share module state and call a helper with `await import('./helper')`. Declare public settings in `app.json` with `"env": ["API_BASE_URL"]` and read them directly as `import.meta.env.API_BASE_URL`. The build takes the first value from the environment, `.env.local` or `.env` beside `app.json`. A missing value is `undefined`.

In this mode, named TypeScript sources can read `import.meta.storage.fs` in the entry or an imported helper. The publisher includes this adapter only when selected. The browser stores bytes in IndexedDB under the site's origin and `app.id`. On an account page the database also depends on the configured issuer and the signed-in subject. File calls fail while signed out. Returning to an account reopens its files.

Trusted code runs in the page’s realm. A login change retires Exact’s requests, streams and file handles. It cannot clear browser globals or direct browser storage, stop your timers and workers, remove your event listeners or cancel your own network calls. These can retain the previous login’s data. Use declared HTTP sources for account requests. Only they get the host’s `Exact-Login` check on the account origin.

On account pages, avoid the name `then` for trusted sources. JavaScript calls that method when resolving the module promise. In `modules/web`, reserve `destroy` and `dispose` for cleanup. The publisher refuses source declarations that collide with those hooks.

Avoid background work that outlives a named `app.ts` call. Named exports have no cleanup hook. If a source needs one, return a `destroy()` method from `implementation()` in `modules/web/index.mjs`. Use it to clear timers, unregister listeners, terminate workers and abort pending work when Exact retires the instance.

To keep a client with sockets and timers between calls, name its sources in [`dataActor`](../docs/site/pages/typescript.md#keep-a-client-on-the-web). A navigation reset then ends the client.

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

`writeFile` and `atomicWriteFile` replace one file. `appendFile` creates it if absent and serializes concurrent appends. Each accepts a `Blob` (including a picked `File`), `ArrayBuffer` or `Uint8Array` and resolves after its transaction commits. Handle quota and permission failures before reporting success. Browser storage can be cleared or evicted, and a private window drops its files when it closes. If a write fails, the call rejects. Catch the error in `pickFiles` to tell the person, because no change event follows a `pickFiles` that throws. Keep credentials out of them.

To upload a file in parts, save the `File` directly in `pickFiles`. This example keeps one file. Give each upload its own path if several can run at once.

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch self\nfs.read app:/data/clip"

export async function pickFiles(files: File[]) {
  const path = "app:/data/clip"
  const [file] = files
  if (!file) return []
  await import.meta.storage.fs.writeFile(path, file)
  return [{path, name: file.name, type: file.type, size: file.size}]
}

export async function sendPart(path: string, start: number, end: number) {
  const reply = await fetch("/part?start=" + start, {
    method: "PUT", exactBodyFrom: {path, start, end}
  })
  return reply.status
}
```

Call `sendPart` from a mutation. The browser sends bytes from `start` up to but excluding `end`. Omit `end` for the rest of the file or pass just the path for the whole file. The browser sets the length. Supply a `Content-Type` header if needed. After a failed part, repeat that call. To resume after reload, keep the upload ID and the first unacknowledged offset or ask the server for them.

The web import supports file uploads and returns a browser `Response`. It sends no cookies. Grant `net.fetch self` for the page origin or name an exact HTTP or HTTPS origin per line. The browser follows redirects and replays the part on 307 and 308. Exact checks the initial and final origins. Use a trusted endpoint because the browser can send the body before Exact sees the final URL.

#### Send the parts from Rust

A [Rust data crate](../docs/site/pages/rust-data.md) can answer sources in the same app. Keep `"modules": ["app-sources"]` in `app.json`, name the crate with `"rust": {"module": {"package": "upload-logic"}}` and put it in `logic/`. The sources that `app.ts` exports by name stay in TypeScript, and the crate answers the others. The build refuses `export *` in `app.ts` then, because it hides the names. It compiles the crate to a WebAssembly module. The page loads it at the first call to a Rust source and runs it in a worker, so a slow source leaves the page responsive.

`app.ts` keeps `pickFiles`, which needs the browser, and the `grants` for both languages:

```ts
export const grants = "net.fetch self\nfs.read app:/data/clip"

export async function pickFiles(files: File[]) {
  const path = "app:/data/clip"
  const [file] = files
  if (!file) return []
  await import.meta.storage.fs.writeFile(path, file)
  return [{path, name: file.name, type: file.type, size: file.size}]
}
```

`logic/Cargo.toml` takes two crates from a clone of the Exact repository, here beside the app:

```toml
[package]
name = "upload-logic"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
exact-data-seam = { path = "../../exact/data/seam" }
exact-logic-abi = { path = "../../exact/logic/abi" }
```

`logic/src/lib.rs` returns the request from `answer` and reads the reply in `parse`:

```rust
use exact_data_seam::{Answer, DataError, DataSource, Outcome, Request, Store, Value};

struct Upload;

impl DataSource for Upload {
    fn query(&mut self, source: &str, _args: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, _: &mut Store, source: &str, args: &[Value]) -> Result<Answer, DataError> {
        let ("sendPart", [path, start, end]) = (source, args) else {
            return self.query(source, args).map(Answer::Now);
        };
        let (Some(path), Some(start), Some(end)) = (path.as_str(), start.as_number(), end.as_number()) else {
            return Err(DataError::BadArguments("expected a path and two offsets".into()));
        };
        let mut request = Request::post_json(&format!("/part?start={start}"), "")
            .body_from(path)
            .body_range(start as u64, end as u64);
        request.method = "PUT".into();
        request.headers.clear();
        Ok(Answer::Later(request))
    }

    fn parse(&mut self, _: &mut Store, _: &str, _: &[Value], outcome: Outcome) -> Result<Answer, DataError> {
        match outcome {
            Outcome::Response(reply) => Ok(Answer::Now(Value::Number(reply.status.into()))),
            Outcome::Failed { message, .. } => Err(DataError::Unavailable(message)),
            _ => Err(DataError::Unavailable("unexpected reply".into())),
        }
    }
}

exact_logic_abi::export!(Upload, Upload);
```

Declare it in Contract as you would a TypeScript source: `mutation sent as shape number`, then `send sent = sendPart(path, start, end)`. The checks, the redirects and the retry are those of the TypeScript sender above. A path without a grant or a range past the end of the file reaches `parse` as `Outcome::Failed`. A range that ends before it starts or a path outside `app:/` fails the call before `parse`. Neither sends anything.

- **Use the compiler of the clone.** Run `cp ../exact/rust-toolchain.toml .` in the app folder. It also names the `wasm32-unknown-unknown` target, which the build needs. The build runs `cargo` in `logic/`. The code can be in that crate, as here, or in one that it depends on, as in [live queries](../docs/site/pages/rust-data.md#live-queries).
- **A Rust source can answer at once or ask for an ordinary HTTP request.** `Request::get` and a body in memory work too. `CacheMode::OnlyIfCached` finds replies from the page's own origin. A stream, a WebSocket, a long poll, storage, a kept secret, a preload and an upload's progress fail with a message that names them.
- **Requests go out one at a time** in the order that they were asked. To send parts side by side, set `request.http` to `HttpScheduling::Independent` with the largest reply to accept, from 1 byte to 64 MiB.
- **A reply holds up to 16 MiB,** less its headers and the source's arguments. A larger one reaches `parse` as `Outcome::Failed`.
- **Exact calls `activate`, `answer` and `parse`,** one call at a time. It never calls `bind`. It calls `grants` before `answer` and `parse`, but the page takes its permissions from `app.ts`. The source keeps its fields until the page reloads.
- **A panic ends the module,** and so does an error from `activate` or a call that takes 60 seconds while the page shows. That call and the later ones fail until the page reloads. Return a `DataError` for a problem that the app can recover from.
- **The crate gets no browser functions** and at most 256 MiB of memory. The build refuses a module that imports anything, so turn off a dependency's `js` feature.
- **Test it with `exact test web`.** `exact test` runs without a page and needs every source in `app.ts`.
- **On the web only.** Android, iOS, Linux, macOS and Windows do not make the HTTP requests of a Rust source. Send the part there with [`exactBodyFrom` in `app.ts`](../docs/site/pages/typescript.md#send-an-app-file).

To supply a separate web implementation, export `implementation()` from `modules/web/index.mjs` and return an object with a method for each app source. The presence of `modules/web` disables the `app.ts` bundle. An `index.js` page module alone cannot provide app sources. Return any `pickFiles`, `saveFile` and `shareFiles` handlers on the same object as the source methods. To use the TypeScript bundle instead, move `modules/web` outside the app and export the handlers and sources by name from `app.ts`.

To receive each choice, bind `change=receive` to an `input type="file"` and declare `action receive(files: Picked[])`. The browser passes the chosen files to `pickFiles` as an array of `File` objects. Return one picked record per file in order, or a promise of them. The picker clears after each choice so a person can choose the same file twice. The browser then says that no file is chosen. Show the file name in the app.

For a folder, add `webkitdirectory=true` to the input. `pickFiles` receives every file that `accept` takes, in the order of their paths. Return `relativePath: file.webkitRelativePath` in each record. The property is empty for a file that was not chosen with a folder. When more than 10,000 files match, `pickFiles` is not called and the input's `error` action receives `"too-many-files"`.

For a file drop, bind `drop=receive` to the target and declare `action receive(e: DragEvent)`. The dropped files go to `pickFiles` as chosen files do. The action receives the returned records in `e.files`. If the action takes no event, or `dropAccept` names only `text/plain` or `text/uri-list`, it needs no picker.

For pasted files and pictures, bind `paste=pasted` to a `textarea`, a text `input` or an element with `tabindex`, and declare `action pasted(e: ClipboardEvent)`. The files go to `pickFiles` as dropped files do, and their `Picked` records arrive in `e.files`. Use `e.files.map(f => f.path)` for just the paths. An action that reads only `e.text` or `e.html` needs no picker.

While the promise from `pickFiles` is pending, the action has not run. It never runs if its element leaves the page or the login changes first.

To preview a picked file, return `URL.createObjectURL(file)` as its `path` and bind that value to an `image`, `video` or `audio` source. If `pickFiles` in `app.ts` stored the file with `import.meta.storage.fs`, it can return the `app:` path instead. The page then shows the stored file until it closes or the login changes. A page opened later refuses that path. For streaming playback, the module can return `URL.createObjectURL(mediaSource)` for a `video` or `audio` element. Call `URL.revokeObjectURL(url)` when the app no longer needs the URL. Links and literal sources in Contract refuse `blob:` URLs.

Set `fn.pure = true` on a source method only if it computes its result from its arguments and has no side effects. Once the app module loads, the host can run an ordinary marked read before commit and discard its result on rollback. Paged reads and mutations still start after commit. For all three calls the host rejects streams and promises from marked methods before decoding the reply. Unmarked methods may return promises.

Methods take positional arguments and may return promises. Contract checks the reply shape. An ordinary read may also return a `ReadableStream` of replies. Its reader stays live until the stream ends, the request changes, its gate closes or the page retires. Implement `cancel()` to release the underlying connection. `current(read)` stays true while refreshing the same arguments, including changes to trailing `with` values.

A committed reply can feed a new read, even when the two reads change roles after navigation. Exact checks each key again before dispatch. Include the team or grant in the request key and check `current(read)` and the grant in the reply before using private data. Keep each chain of requests finite. A cycle through pending flags, page gates or derives still fails the order check. See [the stream and file tests](tests/app-data-browser.test.mjs).

### Read how a share ended

Send `share` to a mutation of a string when the app has something to do afterwards. It takes the same arguments as the command, by name.

```contract
type Page = { canShare: bool }
component App:
  state link = "https://example.com/word"
  resource page = exactPage() as shape Page
  mutation outcome as shape string
  action send:
    send outcome = share(title="Word of the day", url=link)
  view:
    column:
      if page.canShare:
        button "Share" press=send disabled=pending(outcome)
      if failed(outcome):
        text "The link was not shared."
      elif (outcome ?? "") == "cancelled":
        text "You closed the share sheet."
```

| Answer | Meaning |
| --- | --- |
| `"handoff"` | The browser gave the data to an app that the person picked. It does not say whether that app sent it. |
| `"cancelled"` | The browser said that the person closed the sheet. |
| `failed(outcome)` | The browser has no share sheet, refused the address or the data, or did not say why the share ended. A share sent outside a press fails too. |

A browser reports a closed sheet and some of its own failures as the same [`AbortError`](https://www.w3.org/TR/web-share/#share-method). Exact answers `"cancelled"` only when the error's message says that the share was cancelled, so a browser that words it otherwise gives a failure. Firefox can translate that message, and a closed sheet then counts as a failure. The web never answers `"completed"`, which is for a host that knows the share was finished.

Keep `disabled=pending(outcome)` on the button: a second share fails while a sheet is open, and the mutation then follows the second. In a test, `answer call "share" with "cancelled"` stands for the person, and `fail call "share" as unavailable` for a browser that refuses. On iOS and macOS the activity or service can report `"completed"` or `"cancelled"`. Android, Linux and Windows refuse a share sent to a mutation.

### Share a file

Export `shareFiles(paths)` from `app.ts` to answer `share(files=[path])`. Return a `File` for each path, in order. The receiver sees the `name` of the `File`. The other fields of `share` go with the files.

```contract
type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  resource report = openReport("7") as shape string
  action send:
    if page.canShareFiles:
      share(title="Report", files=[report])
    else:
      saveFile("report", report, "Report.pdf")
  view:
    column:
      if current(report):
        button (page.canShareFiles ? "Share" : "Download") press=send
```

```ts
const held = new Map<string, File>()

export async function openReport(id: string) {
  const reply = await fetch(`/reports/${id}.pdf`)
  if (!reply.ok) throw Error(`Report ${id}: ${reply.status}`)
  const path = `app:/data/${id}`
  held.set(path, new File([await reply.blob()], "Report.pdf", { type: "application/pdf" }))
  return path
}

export function shareFiles(paths: string[]) {
  return paths.map(path => held.get(path))
}

export function saveFile(path: string, name: string) {
  const link = document.createElement("a")
  link.href = URL.createObjectURL(held.get(path)!)
  link.download = name
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000)
}
```

A browser opens its share sheet only [shortly after a press](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/share). Read the bytes first, as `openReport` does, and show the button once they are ready. `shareFiles` can also return a promise. If it takes too long, the browser refuses the share.

`canShareFiles` is true where the browser shares a text file. It can still refuse another type or a large file. When it does, nothing opens and the console says why.

### Show a file

`showFile("app:/data/7", title="Report")` asks the same `shareFiles` for one `File`. The `type` of the `File` decides where it goes:

- PDF, plain text, PNG, JPEG, GIF, WebP, AVIF, BMP, audio and video open in a new tab.
- HTML, SVG, XML and every other type are saved as a download. In a tab they could run scripts as your site.

`title=` names a download. Exact adds the extension of the `File` if the title lacks it. Without a title, the download has the `name` of the `File`.

Call `showFile` directly from a press and have the file ready, as above. If the press has expired when the file arrives, or the browser blocks the tab, the file is saved instead.

### Offline data on the web

This section covers the app's data. The site itself opens without a connection with [`"host": {"web": {"offline": true}}`](REFERENCE.md#open-without-a-connection) in `app.json`.

Run `exact check web app.contract --json` in the app directory before porting a collection. The unqualified check accepts both Notes declarations. Host admission depends on where the rows live.

| Target | [Local fixture](../apps/notes/fixtures/local/app.contract) (local rows) | [Notes release](../apps/notes/release/app.contract) (account rows) |
| --- | --- | --- |
| Static web | Refused | Refused |
| Android | Admitted by the native host | Refused |
| iOS | Admitted by the standalone build | Admitted by the account build |
| macOS | Admitted by the native host | Admitted by the account build (unverified for distribution) |
| Linux | Admitted by the native host | Admitted by the account build |
| Windows | Refused | Refused |

A static web build cannot open a collection. Both `exact check web` and `exact --static-web build` report `web.input-invalid` at the collection's declaration, and the build publishes no site.

For a small preference or draft, declare a root slot such as `state draft = "" persist`. The page keeps it in localStorage under `app.id` and the state's name, so a later publication on the same origin still reads it. If the saved value no longer fits the state's type, the state starts from its declared value. Any change to the fields of a saved record does this. Renaming the state or changing `app.id` also starts it again. The JSON save limit is 65,536 UTF-16 code units.

List a state in `web_settings.slots` to import a value from an older key, share it with another app on the origin or start it again with a new `version`. To keep a choice in the current tab across reloads, declare the state with [`restore`](../docs/site/pages/data.md#keep-a-value-with-its-window) instead of listing it. A listed `persist` state can do the same with `"draft": {"scope": "window"}`, for example to import an older sessionStorage key. Listing a state gives it a new key, so its earlier value stays behind. Each listed value must fit in 16 KiB of UTF-8 JSON and accepts any `persist` type, including records. `restore` accepts only a number, string, bool, string enum or ID, or one option or list of those.

Open tabs that share a localStorage key pick up each other's changes without reloading. Removing the key or clearing localStorage restores the default each other tab evaluated when it opened. `forget draft` in an action removes the key and evaluates the default again in this tab. If the slot has `from` entries, the page then also keeps an empty value under its key with `:import` added, so that the next start does not import the older value again. Invalid values leave the current setting alone. A page saves only values that differ from what it loaded, last saved or received from another tab. When a value is over its limit or the browser refuses it, the last saved value stays and a console warning names the key. The page retries a failed save on its next accepted turn. If the browser refuses to remove a key during `forget`, the page tries to save the declared default over the old value on the next accepted turn.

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

Open a database with a stable app-specific name and create an object store with `keyPath: "id"` during its version upgrade. Read an entry with `get(id)`. Save an insert or edit with `put(record)` in a `readwrite` transaction, keeping the same ID on edits. Report success when the transaction completes, surface open or transaction failures to the editor, and close the database when the view is destroyed. The same browser profile and serving origin can reopen those rows after publication. The view owns schema upgrades. If it syncs edits, store each pending edit with its retry ID and reuse that ID on retry. Local writes work offline once the page has loaded. For a launch without a connection, also [store the site](REFERENCE.md#open-without-a-connection).

### Reads and saves in a routed form

Use the declarative `outlet` when a screen owns the request. A fixed child of a route can declare a resource with arguments supplied by that route or by its own state, such as the text of a search field. An edit asks again for that visit only. In [the visits example](tests/routes/visits.contract) two copies of the section own different reads. Back restores the surviving visit's values. A conditional section, a hand-written loop or a child-local state key needs a different owner. Put that read on a stable ancestor and pass its result down.

Keep drafts in the editor. An editor screen that `outlet` draws can also own the `mutation`, so each visit has its own pending state, reply and failure. While the page stays open, an accepted write still finishes after Back, but the closed screen gets no reply and runs neither `then` nor `on failed`.

To act on the reply after Back, or to refresh a root resource, declare the mutation in the root. `provide` the action that sends it, and `inject` that action in the editor.

The [settings example](tests/routes/settings.contract) has four independent edits, one operation in flight and an explicit reload. It sends the loaded revision with each edit. Reload updates the saved snapshot and leaves drafts alone. A forced refresh covers the whole lifted resource family, so this example opens one editor at a time.

Losing a response leaves the write outcome unknown. Prefer retrying with the same operation key and payload if the endpoint supports idempotency. The example exercises a non-idempotent append instead. Its service scopes operation numbers to a single session and can atomically reject a still unseen request. Only use Resolve with that guarantee. A new tab or a page reload needs a new namespace. A durable outbox requires persistence before dispatch.

### Formatted replies and ordered history

Use plain `text` for live editable content. For a formatted response after publication, a service can send ordered runs of `{ text: string, strong: bool, code: bool }`. A Rust producer can call [`exact_markdown::reply_runs`](../markdown/src/reply.rs) on one complete message. It returns literal text for unsupported formatting and declines messages over 2,048 bytes. Render each run as text. Keep the choice of font and weight in the view. A link in a reply grants no action.

The [history example](tests/routes/replies.contract) fetches a page on demand and keeps eight entries. It validates the echoed feed and cursor, sequence order and run bounds before replacing visible state. More fetches the next page. Snapshot explicitly replaces history after expiry. This requires a history API. It cannot subscribe to a server that only sends events. The [browser tests](tests/routed-input-mutation-browser.test.mjs) supply example service responses for all three screens.

For an editor buffer, `exact check --strict --stdin` checks preview admission against that buffer and saved imports. For a web release, also run `exact --static-web build APP --out NEW_DIRECTORY`. A strict preview check alone cannot establish publishability.


## Follow a declared stream

For a feed that needs a subscription on open, [declare a WebSocket source](../contract/reference/docs/recipes/socket-ticket.md) and send a JSON message from the opening action.

The web, iOS, macOS, Android, Linux and Windows read server-sent events, [NDJSON](#read-a-json-value-from-each-line) and WebSocket streams. An app with a stream needs its own [Linux presenters](../docs/site/pages/platforms/linux.md#install-the-tools) or [Windows program](../docs/site/pages/platforms/windows.md#install-the-tools).

The [reply viewer](tests/fixtures/live-replies/app.contract) follows a same-origin GET. In an iOS or macOS app, use a full URL and a standalone build. In an Android app, use a full URL and build on macOS or Linux. An Exact checkout on Windows also builds the stream if it can build the rest of the app. In a Linux or Windows app, use a full `https:` URL, or `http://127.0.0.1` with a port for a server on the same computer. `exact check` refuses a request or a stream with `origin serving` for all of these apps. If only the web page of an app follows the stream, keep the path and gate the resource with `when page.platform == "web"`. In [app.json](tests/fixtures/live-replies/app.json), `event_streams.event.on_event` names the root action that runs once per decoded event. Set `idle_ms` to the longest expected gap between bytes. Send a comment heartbeat to keep an otherwise quiet connection open. Read the stream in a root resource of a standalone page without routes. The source is a GET without a body. It sets an `Accept` header only to read NDJSON. Optional `on_open` and `on_end` callbacks take no arguments. Callbacks cannot refresh resources. To fetch paginated history alongside a stream, declare a separate resource with `pages`.

For the example, send HTTP 200 with Content-Type `text/event-stream`. End each record with a blank line.

```text
data: {"snapshot":true,"text":"Build started"}

data: {"snapshot":false,"text":"**Tests passed**"}

```

To follow what a person has open, pass it to the source. Here `event_streams.event.on_event` names `record`.

```contract
type Event = { text: string }
source room(id: string, token: string) -> Event:
  origin serving
  url "/rooms/{id}/events"
  header "X-Token" "{token}"
component Chat:
  state id = "general"
  state token = "example"
  state open = true
  state log: string[] = []
  resource event = room(id) with token when open as shape Event?
  action record:
    log = log.slice(max(0, log.length - 49)).concat([match event { case some(e) => e.text, case none => "" }])
  action choose(next: string):
    id = next
    log = []
  view:
    column:
      button "Random" press=choose("random")
      text (pending(event) ? "Waiting" : log.join(", "))
```

When `id` changes, Exact closes the first connection and opens the next one. The first room delivers no more events and does not run `on_end`. `event` returns to `none`, and `pending(event)` is true until the first event of the new room. A resource that reads `Event` instead of `Event?` returns to its `else` value. An ordinary resource cannot share the source of a stream that reads `Event?`, so declare a second source for it. A change to a value after `with`, such as a new token, also opens a new connection but keeps the last event on screen. State such as `log` belongs to your app, so clear it when the room changes.

If each event wraps the value, name its place with `pointer "/data/message"` in the source. An event without that place stops the reader.

A stream takes no `keep`, because an old event would look live. It takes no `pages`, because a page has one reply. It takes no `for`, because a browser allows six connections to a host over HTTP/1.1 and each row would hold one. Ask your server for one stream that carries every row.

To open a dropped connection again, set `reconnect` in `app.json`:

```json
{"event_streams": {"event": {"on_event": "record", "on_open": "opened", "reconnect": true}}}
```

Exact waits 1, 2, 4, 8, 16 and then 30 seconds between attempts. An event, or a connection that lasted 30 seconds, starts the delay at 1 second again. While Exact waits and connects, `event` keeps its last value and `pending(event)` is true, so a page can show “Reconnecting”. Each new connection runs `on_open`. `refresh event` connects at once.

A connection counts as dropped when the network fails, `idle_ms` passes in silence, the server closes it for any reason, or the server answers with status 429 or 5xx. To stop a stream that has finished, close its gate from `on_event`. A malformed event, another status or a wrong content type ends the stream, because a new connection would not repair it. Only then does `on_end` run.

Without `reconnect`, a stream that ends stays closed. For another schedule, set a state in `on_end` and wait in a [task](../docs/site/pages/contract.md):

```contract
  action record:
    tries = 0
  action closed:
    down = true
  action again:
    tries = tries + 1
    down = false
    refresh event
  task retry when down key=tries:
    after(min(30000, 1000 * pow(2, tries)), again)
```

An `on_end` action that changes an argument opens the next connection at once, so do not count tries in an argument.

A malformed event stops this reader. Earlier commits remain visible. Refresh the resource to open the stream again. Use a new snapshot or a separate history request to recover a gap. The example preserves order within one connection. It offers no replay guarantee.

On iOS and Android, the system can suspend an app in the background and close its connections. If the app returns after `idle_ms`, the stream has ended with `failure(event).code` equal to `timeout`, or `reconnect` opens the next connection.

On Android, when the app returns to the foreground or the default network becomes available, Exact starts a pending retry immediately. The time to connect still depends on the network and server. If the attempt fails, the next delay follows the same growing schedule.

On iOS and macOS, an app with [an account partition](../docs/site/pages/sign-in.md#keep-records-per-account) can use the same source headers for server-sent events, NDJSON and a WebSocket handshake as for a fetch. For example, if `auth.secret` is `auth.access_token`, declare the header on the source and gate the resource on the account.

```contract
source updates() -> string:
  url "https://api.example.org/updates"
  header "Authorization" "Bearer {secret:auth.access_token}"
```

Inside the component, use `resource event = updates() when account.state == "signed-in" as shape string else empty()`. Name `event` in `event_streams`. Each connection waits for a confirmed login. If a fetch refreshes the token during a reconnect delay, the next connection uses the new token. A stream cannot refresh an expired token itself. Signing out closes the connection and discards any queued messages from that login.

For a credential scoped to an HTTP origin, `wss` uses the grant for `https` and `ws` uses the grant for `http` at the same host and port. The socket still needs its own `net.websocket` grant.

On Linux and Windows, a stream follows no redirect and sends no cookies. Its source can set literal headers and headers from arguments, but no `{secret:NAME}` except in a Linux app with an account. A Linux app with a stream cannot also have sample rows, a collection without an account, Rust packages or queries, live activities, build facts, signed updates, server regions or a game. A Windows app with a stream cannot have sample rows.

In a Linux app whose collection has an [account partition](../docs/site/pages/sign-in.md#keep-records-per-account), use server-sent events or NDJSON over HTTP. Linux account apps cannot open WebSocket streams. An HTTP stream can send the sign-in credential that `auth.secret` names, as in `header "Authorization" "Bearer {secret:auth.access_token}"`. The URL of such a stream must be at `auth.issuer`. Open it with `when account.state == "signed-in"`. When the person signs out or another account signs in, the connection closes, and the next account opens its own. A stream does not refresh an expired credential by itself. It opens again with the new one after another request has refreshed it, if `reconnect` is on.

### Read a JSON value from each line

Some servers answer with one JSON value on each line, as [NDJSON](https://github.com/ndjson/ndjson-spec), in place of server-sent events. Name that format in the source, and declare the resource in `event_streams` as before:

```contract
type Part = { type: string, text: string? }
type Line = { n: number?, ev: Part?, end: string? }
source events(run: string, from: number, token: string) -> Line:
  url "https://api.example.com/runs/{run}/events?from={from}"
  header "Authorization" "Bearer {token}"
  header "Accept" "application/x-ndjson"
component App:
  state run = "a"
  state token = "example"
  state from = 1
  state next = 1
  state open = true
  state down = false
  state tries = 0
  state reply = ""
  resource line = events(run) with from, token when open && !down as shape Line?
  action record:
    tries = 0
    match line:
      case some(l):
        reply = reply + (match l.ev { case some(e) => e.text ?? "", case none => "" })
        next = match l.n { case some(n) => n + 1, case none => next }
        open = l.end == none
      case none:
        reply = ""
  action closed:
    down = true
  action again:
    tries = tries + 1
    from = next
    down = false
  task retry when down key=tries:
    after(min(30000, 1000 * pow(2, tries)), again)
  action stop:
    open = false
  view:
    column:
      text reply
      button "Stop" press=stop
```

```json
{"event_streams": {"line": {"on_event": "record", "on_end": "closed"}}}
```

`record` runs once for each line, in order, also when one read brings several. The server must send HTTP 200 with `Content-Type: application/x-ndjson`, because iOS and macOS can hold back an answer of another type until the connection closes. End each line with LF or CRLF, and keep it within 64 KiB. Send an empty line to keep a quiet connection open.

In this example, each line has a number and the server can start from any of them. When a connection drops, `closed` closes the gate, and `again` opens the next connection after the last line that arrived. A line that the connection cut in half fails the stream, so the next connection asks for it again. `reconnect` repeats the same request instead, with the old `from`, so with it the app would have to skip the lines that it has.

`stop`, a change to `run` and leaving the page close the connection.

The example takes a token argument. Keep real tokens out of published source. In an iOS or macOS account app, use the secret header shown above.

## Preview a selected Markdown document

Turn on `"web_live_markdown": true` in the manifest and use `text event.text markup="markdown"` for a single reply. A keyed `for` can display the same preview in each row when the expression reads nothing from the row. For a transcript, read a list field directly from a live resource or pass the field to a component as a list prop. The resource can wait for startup with a `when` gate.

```contract
for entry in reply.entries key=entry.id:
  column gap=4:
    text entry.id
    if entry.assistant:
      text entry.text markup="markdown" testId=entry.id
    else:
      text entry.text
```

Use a stable row field as the key. The reader formats only the selected text, so a user message like `**hello**` stays literal. Moving a reply preserves its formatting without parsing it again. Headings, lists and quotations are the same elements as in [fixed Markdown](ELEMENTS-AND-STYLES.md), so list items hang and nest while a reply arrives.

A row can use a `column` or `row` with numeric `gap` and `padding`. Keep a single Markdown binding across all branches. Beside it or in either arm of a row condition, you can show plain text from a literal or row field, offer a button or list files. For example, a change card can use these children in the `else` arm when the app tracks a selected ID and each entry carries a list of files.

```contract
button (selected == entry.id ? "Hide" : "Review") press=choose(entry.id) aria-expanded=(selected == entry.id)
for file in entry.files key=file.name:
  text file.name
```

A button takes one row field as its action argument. Its label, `aria-expanded` and `disabled` can read state. Read a nested list directly from the row and key it by a field of its own items. Each item can show plain text from literals or its own fields. Keep handlers off the Markdown text and leave the outer list unfiltered and unwindowed. A precomputed row still requires a single unconditional Markdown text with constant properties.

A client-routed page can read a transcript from a serving source, even with no buttons or editor. Use a resource gate to wait for startup. An event stream needs an app without routes, or one whose pages are [documents of their own](AUTHORING.md#when-a-page-ships-script). There, each page that shows what the stream changes opens its own connection. Snapshots and fragments exclude both the live reader and event streams.

The publisher includes the shared Rust reader only for a changing binding. In a release of an app with routes and without `client_shell`, the pages load it from one file, `/assets/reader.<hash>.wasm`, so the browser fetches it once if the host lets it keep `/assets/`. A policy with `connect-src` or `default-src` must allow `'self'`. The bundled server uses the recorded script digests and `'wasm-unsafe-eval'` on this page. On an external host use its recorded `reader_policies` header. If the reader is unavailable the original text stays visible. The reader formats up to 64 KiB of UTF-8, where a curly quote or a dash takes three bytes. In a longer text, the lines after the last one that fits show their source. A link or an image in the part that fits keeps the whole text literal, `##` and `**` included, and a development page says so in the console. To format a text with links, set [`data-markdown-links="true"`](#links-tables-and-previews) on it. Use typed runs for feeds.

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

## Open something from a label in a message

A `text` with `markup="markdown"` draws a link of a declared kind as a label, and `atompress` receives its press. Use it for a person or a page that a message names and the app shows itself.

```contract
atom person link="ref:"

component App:
  state said = "Ask [Ann](ref:1) about [the plan](ref:2)."
  state open = ""
  action show(e: AtomEvent):
    open = e.href
  view:
    column gap=8:
      text said markup="markdown" atoms="person" atomFaces=[] atompress=show user-select="text"
      text `Open: ${open}`
```

`e.kind` is the name of the declaration, `e.source` the Markdown of the label, and `e.start` and `e.end` its UTF-16 offsets in the text. Tab moves between the labels and Enter presses one. Space also presses a label whose role is `"button"`, the default. A press on a label does not reach a `press` around the text. A label with `role="none"` cannot be pressed. It is words of the text, so a press on it goes to what is around it.

Without `atompress` the labels are words of the text. Pass `atomFaces` to change a label, its tooltip, its colors or the name that a screen reader reads. Give `color` and `backgroundColor` a color, a `light-dark()` pair or the name of a fixed theme color. `var()` and `currentColor` are left out. A label with `role="none"` reads as its text and does not use `ariaLabel`. The web does not draw a face's `icon`. The rest of the text stays Markdown, and one selection can run through labels and across messages. Copying writes what the label shows.

If the text or its faces change in the page, set `"web_live_markdown": true` as for [any Markdown that changes](#preview-a-selected-markdown-document). Until the reader loads, the page shows the Markdown source. A text in a [preview column](#quote-across-a-markdown-preview) cannot have `atoms`.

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

For a Markdown field, add `markup="markdown"`. This also allows link atoms. Both kinds of field use the styled editor automatically on the web. Keep the source, declarations and face keys within 128 KiB combined. If the editor cannot load, the field shows the source. Use `color` and `backgroundColor` on each face to style the label and pill. Both take the name of a fixed theme color, as in [read text](#open-something-from-a-label-in-a-message). The web field draws text labels only.

To run an action when a person presses a pill, add `atompress=pressed` to the field, with `action pressed(e: AtomEvent)`. The press leaves the focus and the selection as they are. A pill with `role="none"` still selects its source. [Press a pill](../docs/site/pages/contract-grammar.md#press-a-pill) lists the fields of the event.

## Edit a Markdown document

Use `textarea markup="markdown"` for source edits. The field's `selectionchange` handler receives an `InputEvent` with UTF-16 offsets. Its `select` handler receives a `MarkdownSelection`. To apply a toolbar command, use `format("draft", "bold")` with the field's ID. The editor needs WebAssembly and accepts up to 128 KiB of source and command text per edit. Without WebAssembly, the field still accepts plain text. An editor can share a publication with routed pages and static page enumeration; snapshots and fragments exclude it.

To give the web field a block menu, add `-exact-block-handles=true`. The field uses the styled editor automatically. With a mouse or trackpad, hover over a block to see its handle beside the first line. With a keyboard, place the caret in the block and press Tab to reach the handle. Press Enter to select the whole block and open the menu. Use the arrow keys to choose **Move block up** or **Move block down**, then press Enter. Escape closes the menu. The field announces the new position. Touch screens keep the usual text selection gestures and show no handle. A field in a modal dialog shows none either.

You can also drag the handle to a line between blocks. Hold the pointer near the top or bottom of the field to scroll. Drop inside the same field to move the block. Each changed join has one blank line. Press Escape or release outside the field to cancel.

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
    textarea id="draft" aria-label="Draft" bind=body markup="markdown" -exact-block-handles=true keydown=reorder
```

Each shortcut or menu action swaps the block containing the caret or selection with one neighbor. Lists, quotes and fenced code move whole. The selection follows the block, and one Undo restores the previous text. Nothing moves during composition, across multiple selected blocks, on a blank separator or past either end of the document.

On iOS and macOS every `format` command edits the native text area, and VoiceOver hears which block a move passed or why nothing moved. On both, a result longer than `maxlength` leaves the field unchanged. If a block move does not fit, only iOS announces that the limit stopped it.

In a standalone Android app, the field styles headings, bold, italic, code, strikethrough, links and quotes. While it has the focus, it shows the Markdown marks in paler ink in the blocks that the caret or the selection touches. In the other blocks, and throughout the field when it does not have the focus, it hides most marks and draws bullets, task boxes, quote bars and rules in place of their marks. [Show a long value on several lines](../docs/site/pages/controls.md#show-a-long-value-on-several-lines) lists the marks that stay visible on Android.

On Android, each `format` command that changes the text is one step of Undo. A block moves only in the field that has the focus, and TalkBack hears which block it passed.

On Android, a command that does not apply, or whose result is longer than `maxlength`, leaves the text unchanged and writes the reason to the log. Unless it moves a block, such a command can still give the field the focus.

`exact check android` refuses `format` in an app where no `textarea` can have `markup="markdown"`. It also refuses these on a Markdown `textarea`:

- `-exact-block-handles=true`. Remove it, and call `format` with `"moveBlockUp"` or `"moveBlockDown"` instead.
- `atoms` and `atomFaces`. Remove both to keep the Markdown styles, or remove `markup` to keep the pills of `prefix` tokens. [Atoms](../docs/site/pages/contract-grammar.md#atoms) lists the other limits.

With `-exact-block-handles=true` on iOS and macOS, VoiceOver offers both moves as actions, and the menu of the text has a Move Block submenu. macOS also shows the handle at the left of the text, with the same menu and drag as on the web. It keeps 28 points free for it. If the field has `field-sizing="content"`, set that padding yourself. iOS shows no handle.

On iOS and macOS, a `textarea` with `markup="markdown"` shows a checkbox in place of the `- [ ]` or `- [x]` of each task, with or without block handles. A press changes only the character between the brackets and keeps the focus and the selection. One Undo restores it. VoiceOver reads the words of the task's first line and whether it is checked. A `readonly` or `disabled` field shows the boxes and ignores a press. So does a field whose source is longer than its `maxlength`.

In a standalone Android app, a task shows an empty or checked box, except while the field has the focus and the caret or the selection touches the task's paragraph. There the field shows the source. To tick or clear a task in an editable field, move the caret into it and change the character between the brackets.

Windows refuses `markup="markdown"` on both `textarea` and `text`. Leave it out there, and both show the source.

Set `"web_styled_markdown": true` to hide Markdown syntax in fields mounted on the client. Each field uses the reader's styles, keeps Markdown in its value and reports source offsets. The field formats up to 64 KiB of UTF-8. The lines after the last one that fits show their source and stay editable. Undo and redo stay with that field and reset when a new value replaces the draft. Server-rendered fields and browsers without plaintext editing support retain a native textarea.

A press on the box of a task, or beside it before the words of its first line, ticks or clears it. The field sends one `input` and keeps the focus, the caret and any word being composed. The press is one step of Undo. If the field does not have the focus and the action keeps the edit, a `change` follows at once. A `readonly` or `disabled` field ignores the press. While the field has the focus, a swipe that starts on the box does not scroll. From the keyboard or a screen reader, edit the character between the brackets.

List items hang and nest in this field. It dims each paragraph of a quotation beside a bar for each level, strikes through a done task, shades fenced code and draws a divider as a line. Each paragraph is an element with these attributes, which a style sheet on the page can select:

- `data-exact-line` names the kind: `body`, `h1` to `h6`, `bullet`, `ordered`, `task`, `done`, `rule`, `fence`, `code`, `footnote`, `table`, `embed`, `image` or `video`. A blank line has none.
- `data-exact-level` is the level of a list item, from 1.
- `data-exact-quote` is the number of quotations around the paragraph.
- `data-exact-marker` is on the bullet, box or number inside a list item.

The default rules are in a cascade layer, so any rule outside a layer overrides them. For example, `[data-exact-line=code]{background:none}` removes the shading.

A styled field with `maxlength` refuses an edit, `format` or `setRangeText` command that leaves the source above the limit, counted in UTF-16 code units, unless the result is shorter. A draft saved above the limit therefore accepts only edits or commands that shorten it, while undo and redo can still restore a saved state above the limit. In a native Markdown textarea, a `format` or `setRangeText` command whose result exceeds `maxlength` leaves the field unchanged, even when the result is shorter than the current draft. A refused `format` or `setRangeText` command does not move focus in either field.

Declare `markdown-paragraphs` in the manifest's `data` list and set `data-markdown-paragraphs="true"` on the field to start a new paragraph with Enter. Shift+Enter inserts a line break. In a list or quote, both keys continue the block.

With `web_live_markdown` enabled and no static page enumeration, an editor page can also preview changing text in keyed rows and routes. Its `selectionchange` handler receives UTF-16 source offsets, even inside a table cell.

### Links, tables and previews

These options work on every page with `web_live_markdown`, with or without a field. Declare any of the following data keys in the app manifest and set the attribute to `"true"` on the Markdown text.

- `data-markdown-links` enables HTTP, HTTPS and root-relative links. They open in a new tab without an opener or referrer. Without it, a text that holds a link shows its source, `##` and `**` included.
- `data-markdown-tables` draws pipe tables with column headers.
- `data-markdown-source-selection` reports a caret on click or tap and a range after a mouse drag. Use it to open the editor at the selected text. Links keep their own actions.
- `data-markdown-preview` shows only the first line as plain text. It overrides links and reduces a table to its headings.
