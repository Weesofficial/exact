# Write app logic in TypeScript

An app's `app.ts` holds functions that Contract calls by name, for work that is easier to write in TypeScript than in Contract, such as parsing, formatting, checking input and calculating. The web runs `app.ts` as JavaScript modules in the browser. Native hosts compile it to bytecode and run it in ibex, Exact's JavaScript engine, and `exact test` uses ibex for ordinary sources.

By default, a function in `app.ts` computes its answer from its arguments or awaits an operation from an [app-owned module](../../@main/modules/AUTHORING.md). For a network request, declare a `source` in Contract (see [Data on the web](../../@main/web/DATA.md)).

This guide covers that default and [session state on Apple platforms](#share-typescript-state-across-calls). For browser APIs, shared module state or dynamic imports on the web, see [Trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources). With `"modules": ["app-sources"]` in `app.json` and no `modules/web` directory, the web build uses the TypeScript tools to bundle `app.ts` with the page's full privileges.

## Export a function

In this example, a resource summarizes a title as you type. The **Save** button validates the title and reports an error if it's empty. To keep the title between launches, see [Keep data on the device](data.md).

Create `app.json`, `app.contract`, `app.ts` and `text.ts` in a new folder called `words`.

```json app.json
{
  "name": "Words",
  "app": { "id": "com.example.words", "name": "Words" }
}
```

```contract app.contract
type Summary = {
  words: number,
  longest: string,
}

type Saved = {
  title: string,
}

component Editor:
  state draft = "Exact runs TypeScript"
  resource summary = summarize(draft) as shape Summary
  mutation saved as shape Saved
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = checkTitle(draft)
  view:
    column gap=8:
      input value=draft input=edit aria-label="Title" testId="draft"
      text `${summary.words} ${summary.words == 1 ? "word" : "words"}, longest: ${summary.longest}` testId="summary"
      button "Save" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
```

```ts app.ts
import { words } from "./text";

export function summarize(text: string): { words: number; longest: string } {
  const list = words(text);
  let longest = "";
  for (const word of list) {
    if (word.length > longest.length) longest = word;
  }
  return { words: list.length, longest };
}

export async function checkTitle(title: string): Promise<{ title: string }> {
  const trimmed = title.trim();
  if (trimmed === "") {
    throw Object.assign(new Error("A title is required"), { code: "E_EMPTY" });
  }
  return { title: trimmed };
}
```

```ts text.ts
export function words(text: string): string[] {
  return text.split(/\s+/).filter(word => word !== "");
}
```

### Read the result in a view

The view reads `summary.words` and `summary.longest` from the record that `summarize` returns.

- If a name doesn't refer to a declared `source`, a built-in or a module operation, Contract calls the `app.ts` export with that name. Here, `summarize(draft)` calls `export function summarize`.
- A resource calls its function again whenever an argument changes, so the summary follows each keystroke.
- An action calls a function with `send`, as a mutation: `send saved = checkTitle(draft)`.
- A keyed resource calls a function once for each key, as in `resource answers = read(id) for id in ids as shape string`, and keeps the answers in the order of `ids`.

### Run the example

After [building the CLI](start.md), run these commands from the checkout. Replace `words` with the folder's path.

```sh
mkdir -p target/site
target/debug/exact --static-web build words --out target/site/words --json > target/site/words.json
bun web/serve/serve.mjs --publication target/site/words
```

The page shows **3 words, longest: TypeScript**. Clear the field and select **Save** to see **Not saved: E_EMPTY**.

To run the same functions in ibex, [install the TypeScript tools](#check-your-code) for the import from `./text`. Add `app.test.contract` to the folder and run `target/debug/exact test words`.

```contract app.test.contract
test "summary":
  clock settle
  expect text "summary" == "3 words, longest: TypeScript"

test "empty title":
  type "draft" ""
  tap "save"
  clock settle
  expect text "save-code" == "Not saved: E_EMPTY"
```

## Show a write while it is pending

To update a total on the same tap that sends a write, derive the displayed value in Contract. Suppose each mark adds one to the total and the app sends one mark at a time.

```contract
  resource total = loadTotal() as shape number else empty()
  mutation marked as shape bool refreshes total
  derive shownTotal = pending(marked) ? total + 1 : total
```

Display `shownTotal` and set `disabled=pending(marked)` on the button that sends `marked`. When the write succeeds or fails, the view goes back to reading `total`. It can show the previous answer until `loadTotal()` answers the refresh.

Named TypeScript sources receive only the arguments in their Contract calls. There is no automatic `overlay` hook. For a calculation in TypeScript, use a second resource that calls `projectTotal(total, pending(marked))`. The view gets the result when that call answers. If several writes can be outstanding, track the proposed changes in state and pass them explicitly. `pending(marked)` only tells you whether any write is pending.

## Match the types

Contract checks each answer against the type that the resource or mutation names. The function's TypeScript types follow from the Contract types:

| Contract | TypeScript |
| --- | --- |
| `number` | `number` |
| `bool` | `boolean` |
| `string` | `string` |
| A string enum such as `enum<"low", "high">` | A union of its string literals, such as `"low" \| "high"` |
| A record | An object with the same fields |
| A list, `T[]` | An array, `T[]` |
| An option, `T?` | `T \| null` |

A function can return its answer or a promise of it. Contract has no bytes type, so a function cannot return an `ArrayBuffer` or a `Uint8Array`. The web refuses TypeScript `enum` declarations, so use a string literal union for a Contract string enum. A declaration such as `enum Level = Low | High` defines cases and has a different type.

With the TypeScript tools installed (see [Check your code](#check-your-code)), a build also checks each function's signature against the call. A call such as `greet(name)` cannot use an export that requires both `name` and `suffix`.

## Return a failure

A function fails by throwing, or by rejecting its promise. The failure's `code` is the error's own `code` property when that is a string of 1 to 64 printable ASCII characters without spaces, as `"E_EMPTY"` is above. Otherwise the code is `"error"`. A `code` that a getter returns does not count.

Read the code with `failure(saved).code`, inside a `match` as in the example.

An answer that does not have the declared type fails the call too. In ibex the code is `"error"`, and the `message` names the place, the declared type and the type found there, as in `rows[1].price: expected a number, got a string`. For a string outside its enum or a list over its length, the `message` contains the answer instead. On the web the code is `"shape"`.

## Wait for a promise

An `async` function works on every host. On the web, iOS, macOS and Android, an `async` function can `await` an operation imported from an app-owned `local/<slug>` module (see [Build an app-owned module](../../@main/modules/AUTHORING.md)). On Linux, an app cannot combine Linux modules with an `app.ts` worker.

No host gives `app.ts` a timer or a `fetch` request to wait for. In ibex, any promise other than an app-owned module call must settle before the call returns, from work the call itself does. A promise still waiting at the end of the call fails with the code `"error"`.

## Share TypeScript state across calls

**Only development builds support this declaration until verification on a physical iPhone and approval of the beta waiver.** With the CLI built from source on a Mac with Xcode, use `exact build ios` for the simulator or `exact build macos` for the Mac. For a device, `exact build ios --sdk device --unsigned` produces a bundle that you must sign separately. Installed host packs cannot include the actor.

Add this field to `app.json` to keep one TypeScript client in memory between calls. Name exactly one Contract app source exported from `app.ts`.

```json
{
  "dataActor": { "scope": "session-reset", "sources": ["countCalls"] }
}
```

```ts
let count = 0

export function countCalls(step: number): number {
  return ++count
}
```

For example, bind `resource calls = countCalls(step) as shape number else empty()` and increment `step` on each press. The first result is 1 and the next two are 2 and 3. Only this export keeps its module state. Every other source starts fresh on each call.

Use the same pattern to share a pending write or a token refresh. Await an operation from an app-owned module and keep credentials in that module. The actor cannot use fetch, sockets or timers. It returns one answer per call. Save anything you need after a restart separately.

**Reset navigation on sign-out and every account switch.** Run `nav = reset(nav, path("home"))` with your own route name. Changing only the user ID in state or letting a guard redirect to the login page leaves the previous user’s client in memory. Neither `exact check` nor `exact build` can detect an account change without a reset. For that reason, release builds stay closed until the owner decides whether this contract protects users.

Every reset discards the client, even when returning home for another reason. Calls sent in the same action as the reset run on the new client. Push and back keep the client. Each window has its own client. An unguarded reset affects only that window. In an app with route guards, a reset discards the client in every window.

A reset fails outstanding actor calls. Ordinary calls still deliver their replies. Clear any private values already displayed by your app. Closing the session or replacing code on reload, update or rollback also discards the client. A thrown error fails one call. A timeout or memory limit ends the actor and fails all its pending calls.

Run `exact check ios` or `exact check macos` first. For the unsigned device build, run `exact check ios --sdk device --unsigned`. Add `--release` to check release eligibility. Exercise the client in the built app. The hostless runner, including `exact test`, refuses this declaration. Shared development hosts, account and collection apps, Canvas products, web, Android and `render=build` also refuse it.

## Keep a client for one iOS session

For a release app or a client that publishes a stream to Contract, keep the client in an instance property of an [app-owned Swift module](../../@main/modules/AUTHORING.md). Exact creates one instance per session on first use. A second session starts fresh, even in the same process.

On macOS, two windows can [share a Swift store](platforms/macos.md#share-a-swift-store-across-mac-windows). Open one SQLiteData database per login and keep each window’s subscription on its own module.

A standalone [iOS account app](sign-in.md#keep-records-per-account) can run TypeScript and display images. It starts a fresh runtime at each login. Keep private records in the account collection. The Swift counter below uses an app-owned module in an ordinary standalone app.

Try it with a counter. Put these five files in a new app directory.

```json app.json
{
  "name": "Counter",
  "app": { "id": "com.example.counter", "name": "Counter" },
  "packages": ["local/counter"]
}
```

```text modules/counter/module.contract
module:
  async increment() -> number
  stream counts: number latest-value
```

```swift modules/counter/ios/Counter.swift
import ExactAppModules
import Foundation
import struct ExactModules.CallContext

private struct Counter {
  private(set) var value = 0.0

  mutating func increment() -> Double {
    value += 1
    return value
  }
}

final class CounterModule: ExactModule {
  private var client = Counter()
  private var subscribers: [UUID: AsyncStream<Double>.Continuation] = [:]

  func increment(
    context: CallContext, args: LocalCounter_IncrementArgs
  ) async throws -> Double {
    let value = client.increment()
    for subscriber in subscribers.values { subscriber.yield(value) }
    return value
  }

  func counts(context: CallContext) -> AsyncStream<Double> {
    AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      let id = UUID()
      subscribers[id] = continuation
      continuation.yield(client.value)
      continuation.onTermination = { [weak self] _ in
        Task { @MainActor in self?.subscribers[id] = nil }
      }
    }
  }

  override func destroy() {
    for subscriber in subscribers.values { subscriber.finish() }
    subscribers.removeAll()
  }
}
```

Expose each operation that returns one result as an `async` member. While `app.ts` waits for a local operation, ibex clears its default two-second deadline. When the call resumes, it gets another two seconds.

```ts app.ts
import { increment } from "local/counter";

export async function addOne(): Promise<number> {
  return await increment();
}
```

Subscribe to the stream in a Contract resource. The view shows the latest count, even if another caller changed it.

```contract app.contract
use counts from "local/counter"

routes nav:
  home "/"

component App:
  resource count = counts() as shape number
  mutation added as shape number
  action add:
    send added = addOne()
  view:
    column padding=24 gap=12:
      text `Count ${count}` role="status"
      button "Add" press=add disabled=pending(added)
      if failed(added):
        text "Could not add"
```

[Build a standalone iOS Simulator app](platforms/ios.md#run-the-app-in-the-simulator). Tap **Add** twice to see **Count 1** and **Count 2**.

Each subscriber gets the current count, then the latest value. When a subscription ends, `onTermination` removes it. If the client runs a shared producer, stop it when the last subscriber leaves and in `destroy()`.

A session can end while the process keeps running. If a pending write must survive a restart, save it to durable storage before reporting success.

For a web-only cache, queue or image, enable `"modules": ["app-sources"]` in `app.json` and use [the browser file API](../../@main/web/DATA.md#trusted-browser-sources) through `import.meta.storage.fs`. This opts the module into the full privileges of the page. Native named sources and the pure web compiler do not supply this object.

## Split code into files

`app.ts` imports other files of the app by relative path, with named imports, such as `import { words } from "./text"`.

- To run on every host, import only `.ts` files inside the app folder with named imports.
- The web refuses packages from `node_modules`, default exports, re-exports and `import()`. Native builds can bundle pure packages from `node_modules` and accept default exports and re-exports inside imported files.
- A file that `app.ts` imports only for its types, with `import type`, is checked but not published.
- On the web, each file can be at most 256 KiB.
- Native hosts refuse an export of `app.ts` that Contract does not call, other than `grants` (`contract-ts-exports`). Keep helpers in another file, as `words` is in `text.ts`.
- `app.ts` can import operations and types from an app-owned `local/<slug>` module listed in `app.json` (on the web, iOS, macOS and Android), but cannot import a standard package (`@exact/*`). Call a standard package's operations from Contract instead.

## What a function can use

The web and ibex give `app.ts` different sets of globals. This table lists what works on each:

| Feature | Web | ibex (native hosts and `exact test`) |
| --- | --- | --- |
| Strings, arrays, `RegExp`, `TextEncoder` | Yes | Yes |
| `Intl` | Yes | No |
| `Date.now()`, `new Date()` | With the `clock` grant | With the `clock` grant |
| `Date.parse()`, `Date.UTC()` | Yes | Yes |
| `crypto.randomUUID()` | With `crypto.random` in a secure context | With `crypto.random` |
| `crypto.getRandomValues()`, `crypto.subtle.digest()` | No | With the `crypto.random` grant |
| `Math.random()` | No | No |
| `fetch` and `setTimeout` | No | No |
| `window`, `document`, `navigator`, `self` | No | No |

The web refuses each "No" when it builds the app, with `web.static-required`. The native build refuses `Math.random()`, `setTimeout`, and `Date` and `crypto` without their grants, with `contract-ts-admission`, and `window`, `document`, `navigator` and `self` as forbidden globals. ibex has no global `fetch` or `Intl`. In an ordinary app a call that uses either fails. If the app declares `dataActor`, the build rejects both global `fetch` and the `exact:http` import.

For HTTP reads, use a Contract source with a `url`. In `exact dev ios`, or a standalone iOS or macOS app, with neither a collection nor `dataActor`, you can use `import { fetch } from "exact:http"` for a mutation. Android rejects this import at check time.

`exact:http` is the only `exact:` import that `app.ts` can use. The build refuses every other one, including `exact:env`, `exact:fs` and `exact:mod/*`, with `Cannot find module`. On Android, run the build to catch unsupported imports because `exact check android` skips TypeScript compilation.

| To | Use |
| --- | --- |
| Read a setting | [`import.meta.env`](#read-a-public-setting) |
| Keep data on the device | [`persist` or a `collection`](data.md) in Contract |
| Read a file, or use a device feature such as haptics | [A standard package](../../@main/modules/PACKAGES.md) called from Contract, or [a module of your own](../../@main/modules/AUTHORING.md) |
| Show an empty state | [`use EmptyState from "exact:content"`](controls.md#content-helpers) in a Contract file |
| Animate a loading indicator | [Contract keyframes](motion.md#play-a-sequence-with-keyframes). No host plays the shared clock from `exact:motion` yet. |

The `fetch` URL must match a `net.fetch` grant in `app.ts`. Only a non-durable mutation issued by a Contract action with `send` can make a request. Module initialization and resource reads cannot send requests, even when the resource calls the same function as the mutation.

Use `fetch(url, method?, body?)` to send text and read the response as text. To set headers, send bytes or read the status, pass an options object.

```ts
const response = fetch(url, {
  method: "PUT",
  headers: { "Content-Type": "application/octet-stream" },
  body: bytes,
});
const type = response.headers["content-type"];
const received = new Uint8Array(response.body);
```

Omit any fields you don't need. The method defaults to `GET`. Use string header values. A string body sends UTF-8 text. An `ArrayBuffer` sends all its bytes. A typed array or `DataView` sends only the bytes in the view. A detached buffer or a view outside the current buffer throws a `TypeError` before the request starts.

The options form returns a frozen object with a numeric `status`, frozen `headers` and the whole `body` in one `ArrayBuffer`. Look up a header by lowercase name. A missing header gives `undefined`. URLSession can combine repeated fields, including `Set-Cookie`. If it reports multiple values for the same name, Exact joins them with `, `. You cannot recover individual cookie lines from this object.

Leave `host`, `content-length`, `transfer-encoding`, `connection`, `keep-alive`, `te`, `trailer`, `upgrade` and `expect` to the transport. The worker refuses those names, invalid header names and values containing ASCII control characters other than a horizontal tab. See [RFC 9110 §5.5](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.5). On a redirect to another origin it removes `authorization`, `cookie` and `proxy-authorization`.

The app worker checks the original URL and every redirect before connecting. Grant each origin, including its scheme and port. For a name such as `localhost`, the worker also checks every resolved address. Each non-public address needs its own matching IP grant or a matching `net.fetch local-network` grant. The latter covers private and link-local addresses and includes loopback only with `development`. Cloud metadata addresses are always denied.

A 301 or 302 redirect changes POST to GET. A 303 changes every method to GET, including HEAD. When the method changes to GET, the worker drops the body. A 307 or 308 keeps the method and body. The grant for the destination must allow the resulting method.

Use HTTPS. URLSession applies system certificate checks and App Transport Security. Only a granted loopback address can use plain HTTP, and only when the platform allows it. For local HTTPS on macOS, grant and use a loopback IP with a matching certificate. The worker refuses `https://localhost` there because the system can bypass the selected address.

The request headers you supply and the body must fit together in the VM's remaining heap budget. The response has one limit for the status, headers and body together. The worker counts three bytes for the status code and the UTF-8 bytes of every header name and value reported by URLSession, including `Location`. Only the remaining bytes can go to the body. The worker cancels the transfer if it exceeds the available heap or the grant’s response limit. Replacing the mutation or closing the session cancels its pending request.

On iOS and macOS, Exact opens at most one upstream connection per admitted hop. Each allowed redirect starts a new hop. If the connection is lost or times out, Exact never reconnects or resends the request. The app receives the error.

Time spent waiting for `fetch` counts toward the TypeScript call’s default two-second deadline. The deadline does not interrupt URLSession. When control returns to JavaScript, the call can fail with `[js:timeout]` even if the server completed the write.

On HTTP/2, the system may send the request again on the same connection when the server reports `REFUSED_STREAM`. A conforming server has not processed the first copy. Request bytes can therefore cross the wire twice on one connection. After receiving `GOAWAY`, the system cannot open another stream on that connection. A retry would require a new connection, which Exact does not open. See [RFC 9113 §8.7](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.7) and [§6.8](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.8).

Exact does not guarantee exactly-once execution. After a lost reply, the app cannot know whether the server acted.

Check what the server applied and reconcile your app’s state before retrying. For a two-step upload, make sure you can find or abandon a session the first request may have created, even if its reply never arrives.

The native build admits one use of a forbidden global: a single property read directly behind a `typeof` test that the same name exists, joined by `&&` or `?`. Examples are `typeof navigator !== "undefined" ? navigator.userAgent : ""` and `typeof window === "object" && window.name`. The read can itself be under `typeof`, as in `typeof navigator !== "undefined" && typeof navigator.userAgent === "string"`. ibex defines none of these globals, so the read never runs and the expression gives its other value. Every other use is checked as before, including a call, a longer chain such as `navigator.userAgent.length`, a write, the reversed test `typeof navigator === "undefined" ? "" : navigator.userAgent`, and a read inside an `if` block. So is `typeof navigator.userAgent` with no test before it: unlike `typeof navigator`, it reads `navigator`, and the native build refuses it in app code.

A package from `node_modules` gets one more allowance. Inside its functions the native build replaces each read it would refuse with a throw, so the package builds. It does the same for `typeof navigator.userAgent` anywhere in a package, including outside a function, where a package may keep it behind a test the build does not recognize, such as an `if` block. Code that reaches such a throw fails with a `ReferenceError` whose message names the global.

`app.ts` declares grants in one export, one grant on each line:

```ts
export const grants = `clock
crypto.random`;
```

Named sources receive no `Storage` object. Native builds and the hostless runner refuse `sqlite.open` in `grants`. For [data kept on the device](data.md), check which hosts support `persist` and `collection`. If your iOS app needs SQLite, [keep the connection on a Swift module](#keep-a-client-for-one-ios-session) and expose each transaction as one async operation.

On the web, call the clock and UUID functions directly inside a function. The grants in `app.ts` apply to its imports too. Avoid generating IDs inside a resource that may refresh.

The web also refuses state outside a function, including a top-level `let` or `var`, a top-level statement, and a top-level `const` whose value can change, unless it is wrapped in `Object.freeze`. Write functions that use only their arguments and constants, so they behave the same on every host.

ibex gives a call two seconds to run, with a [fresh deadline after a local operation](#keep-a-client-for-one-ios-session). Each runtime has 64 MiB of memory and 1 MiB of stack. ibex refuses `eval` and `Function`.

## Check your code

`exact check ios` compiles `app.ts` for named sources with the same compiler as a standalone iOS build. If the compiler refuses a dynamic index such as `rows[i]`, use `rows.at(i)` for a nonnegative integer index. Negative indices count from the end with `.at()`. Plain `exact check` includes the iOS check when `app.json` declares `host.ios`.

`exact check web`, `exact check macos` and `exact check linux` also compile `app.ts`. `exact check android` and the preview check in `exact check --strict` validate the `grants` export and flag `sqlite.open` without compiling TypeScript.

[Install the TypeScript tools](start.md#typescript-tools) in the cache. Exact looks for `exact/ts-tools/esbuild-0.28.2-tsc-7.0.2` under `$XDG_CACHE_HOME` and then `$HOME/.cache`. If you set `EXACT_TS_TOOLS_DIR`, Exact looks only there for esbuild and TypeScript. Android then needs `bin/exact-ts-build` in the same directory.

Without the tools, `exact check ios` still checks the Contract and grants. It warns that it skipped `app.ts` and exits 0 if there are no errors. `exact check ios --strict` fails on that warning. An app with `dataActor` requires the tools even without `--strict`.

Without the tools, the web still builds the Words example and reports `web.ts-check-skipped`. Both `exact check macos` and `exact check linux` fail with `contract-ts-tools-missing` for any `app.ts`. The `exact test` command needs the tools for imports and for public settings. It runs a single-file `app.ts` inline when the app uses neither.

## Read a public setting

On iOS, Android, macOS, Linux and in [trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources), add `"env": ["API_BASE"]` to `app.json` and read `import.meta.env.API_BASE` in TypeScript. Use the name directly. You cannot copy the `env` object or look up a key with brackets.

The build uses the first value it finds in the process environment, `.env.local` or `.env` beside `app.json`. A missing value is `undefined`. The value ships in the bundle, so keep secrets out of it. Each declared name must be read in TypeScript or used as a [Contract API base](contract.md).

## Choose where logic goes

- A short calculation over state: a `derive` in Contract.
- A longer calculation, parsing or formatting: a function in `app.ts`.
- A request to a server: a `source` in Contract.
- A platform feature, such as the camera or a file: a standard package or an [app-owned module](../../@main/modules/AUTHORING.md).

Put logic that every host runs in `app.ts`. [Data answered in Rust](rust-data.md) reaches only some hosts: fixed answers run on the web, iOS and Linux, and live queries on Linux. macOS reads live data from `store.rs`.
