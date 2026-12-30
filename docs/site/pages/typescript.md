# Write app logic in TypeScript

An app's `app.ts` holds functions that Contract calls by name, for work that is easier to write in TypeScript than in Contract, such as parsing, formatting, checking input and calculating. The web runs `app.ts` as JavaScript modules in the browser. Native hosts compile it to bytecode and run it in ibex, Exact's JavaScript engine, and `exact test` uses ibex for ordinary sources.

To write such functions in Rust instead, or beside these, see [Write app logic in Rust](rust.md).

By default, a function in `app.ts` computes its answer from its arguments or awaits an operation from an [app-owned module](../../@main/modules/AUTHORING.md). For a network request, declare a `source` in Contract (see [Data on the web](../../@main/web/DATA.md)).

This guide covers that default and [session state](#share-typescript-state-across-calls). For browser APIs, shared module state or dynamic imports on the web, see [Trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources). With `"modules": ["app-sources"]` in `app.json` and no `modules/web` directory, the web build uses the TypeScript tools to bundle `app.ts` with the page's full privileges.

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

```contract-test app.test.contract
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

```text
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

A function can return its answer or a promise of it. Contract has no bytes type, so a function cannot return an `ArrayBuffer` or a `Uint8Array`. Without [`app-sources`](#keep-a-client-on-the-web), the web refuses TypeScript `enum` declarations, so use a string literal union for a Contract string enum. A declaration such as `enum Level = Low | High` defines cases and has a different type.

With the TypeScript tools installed (see [Check your code](#check-your-code)), a build also checks each function's signature against the call. A call such as `greet(name)` cannot use an export that requires both `name` and `suffix`.

## Return a failure

A function fails by throwing, or by rejecting its promise. The failure's `code` is the error's own `code` property when that is a string of 1 to 64 printable ASCII characters without spaces, as `"E_EMPTY"` is above. Otherwise the code is `"error"`. A `code` that a getter returns does not count.

Read the code with `failure(saved).code`, inside a `match` as in the example.

An answer that does not have the declared type fails the call too. The code is `"shape"`. In ibex the `message` names the place, the declared type and the type found there, as in `rows[1].price: expected a number, got a string`. For a list over its length, it gives both lengths. It never contains a string from the answer. `exact test` prints the `message` as a warning.

## Wait for a promise

An `async` function works on every host. An `async` function can `await` an operation imported from an app-owned `local/<slug>` module (see [Build an app-owned module](../../@main/modules/AUTHORING.md)). On Windows, an `app.ts` that does so cannot import `exact:http`.

On Linux and Windows, `app.ts` can also read a module’s stream with `for await`, including one that carries `bytes` (see [Read a stream in `app.ts`](../../@main/modules/AUTHORING.md#read-a-stream-in-appts)).

On Linux, an app whose `app.ts` stands beside its own modules has these limits:

- It cannot import `exact:http` or read `exactTime()` or `exactViewport()`.
- It cannot have a collection, a Contract HTTP source, remote images, kept secrets, clipboard calls or a module that uses the camera.
- An operation in `linux/lib.rs` cannot take or return `bytes`. One [in Rust for every host](../../@main/modules/AUTHORING.md#write-a-provider-in-rust) can.

A [session actor](#share-typescript-state-across-calls) can also await a request from `exact:http`, or a request and the parts of its reply from [`exact:fetch`](#read-a-reply-as-it-arrives). In ibex, other promises must settle from work the call itself does. A promise still waiting at the end of the call fails with the code `"error"`.

## Share TypeScript state across calls

For an app with a collection, a [single-window iOS or macOS account app](sign-in.md#keep-records-per-account) in development can share module state and await `fetch` from `exact:http`. The host adds credentials for the issuer origin, shares a token refresh across requests and clears the actor when the login changes. Timers, WebSockets, streaming reads and iterators below require an app without a collection.

The web, iOS and macOS support this declaration. **On iOS and macOS only development builds do. Their release builds refuse it.** For the web, run `exact dev web` or `exact build web`, and read [what differs there](#keep-a-client-on-the-web). With the CLI built from source on a Mac with Xcode, use `exact build ios` for the simulator or `exact build macos` for the Mac. For a device, `exact build ios --sdk device --unsigned` produces a bundle that you must sign separately. Installed host packs cannot include the actor.

Add this field to `app.json` to keep one TypeScript client in memory between calls. List every Contract app source that uses the client. The list takes 1 to 32 distinct names. Export each one from `app.ts`.

```json
{
  "dataActor": { "scope": "session-reset", "sources": ["addNote", "notes"] }
}
```

```ts
const store: string[] = []

export function addNote(text: string): number {
  return store.push(text)
}

export function notes(): string {
  return store.join(", ")
}
```

Both sources use the same `store`. Bind them in Contract with `resource list = notes() as shape string else empty()` and `mutation saved as shape number refreshes list`. After `send saved = addNote("Milk")` in an action, `list` shows the new note. Only the named sources share their module state. Every other source starts fresh on each call.

When a source answers a long list and few rows change, freeze each row and keep the unchanged ones. From its third reply in a row, a frozen row is copied from the last answer instead of being read again. Freeze the objects and arrays inside the row too, and do not use getters.

```ts
type Quote = { id: string; price: number }
let rows: Quote[] = []

export function setPrice(id: string, price: number): number {
  rows = rows.map((row) => (row.id === id ? Object.freeze({ ...row, price }) : row))
  return price
}

export function quotes(): Quote[] {
  return rows
}
```

To share one refresh between callers, name `session` in `dataActor.sources` and keep its promise in the module. Replace the example origin in both the grant and the request. Keep credentials out of the bundle.

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch https://api.example.test"
let refresh: Promise<number> | undefined

async function rotate() {
  const reply = await fetch("https://api.example.test/session", {method: "POST"})
  return reply.status
}

export function session(): Promise<number> {
  if (!refresh) refresh = rotate().finally(() => { refresh = undefined })
  return refresh
}
```

Together, the sources of an actor can have eight requests out. A ninth `fetch` throws until one of them ends. Each promise settles when its own reply comes, so a later request can finish first.

To read a reply in parts, use [`exact:fetch`](#read-a-reply-as-it-arrives). `exact:http` keeps each reply body in memory as a whole, unless it [saves the body to an app file](#save-a-reply-to-an-app-file). A body that does not fit beside the others is rejected with a `RangeError`, so load large files one after another.

With `exact:http`, use `await fetch(url, {})` for a GET. The options also accept string headers and a text or binary body. The reply contains `status`, lowercase `headers` and the complete `body` as an `ArrayBuffer`.

The client can answer other calls while it waits. Resetting navigation, closing the session or replacing the code cancels its requests. Losing one caller leaves a shared refresh running. A cancelled write may already have reached the server.

Save anything you need after a restart separately. An app without a collection can keep a token with [`exact:secrets`](#keep-a-secret).

A source that `dataActor` names can call `setTimeout`, `setInterval`, `clearTimeout` and `clearInterval`. Use them to try a request again after a pause or to refresh a token before it expires, here with a `refresh` function of your own:

```ts
let retry: ReturnType<typeof setTimeout> | undefined

export function refreshSoon(): number {
  clearTimeout(retry)
  retry = setTimeout(() => { void refresh() }, 30_000)
  return 30
}
```

The timers keep running after the call returns, and each one runs alone, in order. At most 256 can wait at a time, and the next `setTimeout` throws a `RangeError`. While the app is suspended no timer runs. One that came due runs once when the app returns, and so does an interval that came due several times. All of them end when a reset, a reload or the end of the session discards the client. In a function that `dataActor` does not name, these calls throw a `ReferenceError`.

A source that `dataActor` names can also open a `WebSocket`. Grant its origin with `net.websocket`:

```ts
export const grants = "net.websocket wss://feed.example.com"

let socket: WebSocket | undefined
let last = ""

export function latest(): string {
  if (!socket || socket.readyState === WebSocket.CLOSED) {
    socket = new WebSocket("wss://feed.example.com/prices", "v1")
    socket.onopen = () => socket?.send(JSON.stringify({ watch: "EUR" }))
    socket.onmessage = ({ data }) => { last = String(data) }
  }
  return last
}
```

Name `latest` in `dataActor.sources`. The socket is the one of the web, with its events, `readyState`, `bufferedAmount`, `send` and `close`:

- A message is text or an `ArrayBuffer`, never a `Blob`, and takes at most 1 MiB. A longer one from the server ends the connection.
- Each event is one turn, in the order it arrived. For a source like `latest`, ask again to show a new message, for example with a [task](contract-grammar.md#tasks).
- An actor can have eight sockets open. The next `new WebSocket` throws a `RangeError`.
- Without a grant for the origin, the socket fires `error` and `close`, and nothing leaves the device. The `message` of the `error` event names the grant to add.
- Everything that discards the client closes its sockets with code 1000, and no handler runs for what arrives later. The system can close a socket while the app is suspended. Its `close` event then runs when the app returns.

In a function that `dataActor` does not name, `new WebSocket` throws a `ReferenceError`. To show a feed without code of your own, [declare the socket](../../@main/contract/reference/docs/recipes/socket-ticket.md) in `app.json`.

**Without a host login, reset navigation on sign-out and every account switch.** Run `nav = reset(nav, path("home"))` with your own route name. Changing only the user ID in state leaves the previous user’s client in memory. A guard can redirect to the login page without resetting navigation. Neither `exact check` nor `exact build` can detect an account change without a reset. For that reason, iOS and macOS release builds stay closed until the owner decides whether this contract protects users.

Every reset discards the client, even when returning home for another reason. Calls sent in the same action as the reset run on the new client. Push and back keep the client. Each window has its own client. An unguarded reset affects only that window. In an app with route guards, a reset discards the client in every window.

In standalone iOS and macOS development apps and in `exact test`, a reset discards pending replies from the old actor. A resource still waiting for an answer asks the new client again if it stays open, even if the first call was still queued. Pending mutations, pages and members of a resource declared with `for` fail without a retry. Calls outside the actor still deliver their replies.

A reset clears the last value of an active iterator even if its `when` condition becomes false in the same action.

In a standalone iOS or macOS window, use [`restartSession(path("login"))`](platforms/macos.md#check-the-window-lifetimes) after revoking the account to discard pending replies and replace the Swift providers. Clear any private values already displayed by your app. Closing the session or replacing code on reload, update or rollback also discards the client. A thrown error fails one call. A timeout or memory limit ends the actor and fails all its pending calls.

Run `exact check ios` or `exact check macos` first. For the unsigned device build, run `exact check ios --sdk device --unsigned`. Add `--release` to check release eligibility. [Test the client](testing.md#test-a-session-actor) with `exact test`, then exercise it in the built app. `exact open`, `exact verify`, shared development hosts, Canvas products, Android, Linux, Windows and `render=build` refuse this declaration.

### Keep a client on the web

A page starts the client at the first call to a source that `dataActor` names. Push and back keep it. A reset, a reload and leaving the page end it. Tabs do not share a client. A guarded reset ends the client in every tab.

The limits, events and grants of timers and sockets are those above, with these differences:

- When the person leaves the page, its sockets close. If the browser kept the page and shows it again, each open socket fires `error` and `close` with code 1006, so a client that connects again after a drop has one connection.
- A hidden tab keeps its sockets. The browser can delay its timers.
- If `app.json` lists origins under [`host.web.csp.connect-src`](../../@main/contract/reference/APP-JSON.md#add-tags-to-every-page), the `net.websocket` origins join the list.
- The build refuses `net.websocket local-network`, `auth` and `rust.module` beside `dataActor`.

In the browser, `app.ts` cannot import npm packages or send HTTP requests unless `app.json` has `"modules": ["app-sources"]`. That line gives the module the [privileges of the page](../../@main/web/DATA.md#trusted-browser-sources), with the browser's `fetch`. Then `pickFiles`, `shareFiles`, `saveFile` and the functions that `dataActor` does not name share one other instance until the page reloads. Without that line, each call of a function that `dataActor` does not name gets an instance of its own.

Those instances also run the top level of `app.ts`, but they have no timers and no `WebSocket`: `new WebSocket` or `setTimeout` at the top level makes their functions fail with a `ReferenceError`. If `app.ts` has such functions, open the connection in the first call of a source that `dataActor` names.

On the web, in standalone iOS and macOS development apps and in `exact test`, a resource can keep receiving answers from a source in `dataActor.sources`. Return an async iterator directly. Each value must match the resource shape. Exact waits for one value at a time and keeps the last one when the iterator finishes. An empty iterator or a rejected read sets `failure`. Each mutation, page of results or member of an `each` resource takes one answer. So does a resource that a route's screen declares, because each open screen is a member. Declare a live resource in the root component.

A mutation ends after the values that the iterators had ready when its source returned, so its `then` action reads the new list.

When the resource leaves the page, its arguments change or navigation resets, Exact calls `return()` even if `next()` is waiting. If the resource stays on screen after a reset, Exact subscribes again on the new client even when the arguments are unchanged. Unsubscribe before the first `await` in `return()`. An async generator waiting for a message can delay its `finally` block until that message arrives.

For example, install `convex` in the app. Set `CONVEX_URL` to your deployment URL before building and grant the matching WebSocket origin in `app.ts`. This setting is public. Keep credentials out of it.

```json
{
  "app": { "id": "com.example.messages", "name": "Messages" },
  "modules": ["app-sources"],
  "env": ["CONVEX_URL"],
  "dataActor": { "scope": "session-reset", "sources": ["messages", "send"] }
}
```

`newest.ts` turns a subscription into an iterator that keeps only the newest value.

```ts newest.ts
/** An iterator over the newest value that `start` pushes. `start` returns how to stop. */
export function newest<T>(
  start: (push: (value: T) => void, fail: (error: Error) => void) => () => void
): AsyncIterator<T> {
  let latest: { value: T } | undefined
  let failure: Error | undefined
  let closed = false
  let wake: (() => void) | undefined
  const stop = start(
    value => { latest = { value }; wake?.() },
    error => { failure = error; wake?.() })
  return {
    async next(): Promise<IteratorResult<T>> {
      while (!closed && !failure && !latest) {
        await new Promise<void>(resolve => { wake = resolve })
      }
      wake = undefined
      if (closed) return { done: true, value: undefined }
      if (failure) throw failure
      const { value } = latest!
      latest = undefined
      return { done: false, value }
    },
    async return() {
      closed = true
      stop()
      wake?.()
      return { done: true, value: undefined }
    }
  }
}
```

Here `messages.list` returns an array of strings. Both the query and the mutation take a channel. Use your generated API in `app.ts`.

```ts app.ts
import { ConvexClient } from "convex/browser"
import { api } from "./convex/_generated/api"
import { newest } from "./newest"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const url = import.meta.env.CONVEX_URL
if (!url) throw Error("Set CONVEX_URL before building")
const client = new ConvexClient(url, { unsavedChangesWarning: false })

export function messages(channel: string): AsyncIterator<string[]> {
  return newest((push, fail) => client.onUpdate(api.messages.list, { channel }, push, fail))
}

export async function send(channel: string) {
  await client.mutation(api.messages.send, { channel })
  // Wait for the list if the client has just connected again.
  await client.query(api.messages.list, { channel }).catch(() => {})
  return "ok"
}
```

After a reconnect with a token, the client can end a mutation when the deployment confirms the token, before any query has its results. `client.query` returns at once when the client holds the answer, and otherwise waits for it. Its error is ignored because the write has already happened. Do the same for each query on screen that the mutation changes.

In `app.contract`, a change from another window updates `list` without a `refresh`.

```contract
component App:
  state channel = "general"
  resource list = messages(channel) as shape string[] else empty()
  mutation sent as shape string
  action post:
    send sent = send(channel)
  view:
    column:
      text `rows=${list.length}` testId="rows"
      button("Send", press=post, testId="post")
```

With `unsavedChangesWarning: false`, the client skips a page listener that a reset cannot remove. The client connects again after a drop.

In standalone iOS and macOS development apps, omit `app-sources`. The same client uses the clock for timeouts and randomness for its session ID and retry delays. Leave `reportDebugInfoToConvex` off. Its HTTP fallback would call global `fetch`, which the native actor cannot use.

### Sign in to Convex

This example signs in with a name and a password, sends the token on each connection, replaces it before it expires and shows why a connection closed. It calls `signInWithUsernamePassword`, `refreshSession` and `signOut`, which `convex/auth.ts` exports with [Convex Auth](https://www.npmjs.com/package/@convex-dev/auth) 2.1. Start from the app above, with `newest.ts` and `CONVEX_URL`, and list `"messages"`, `"account"`, `"resume"`, `"signIn"` and `"signOut"` in `dataActor.sources`.

`kept.ts` is where a sign-in stays between launches. This one keeps nothing, so a reload asks for the password again. [On iOS and macOS](#keep-the-convex-sign-in-on-ios-and-macos), replace it.

```ts kept.ts
export async function load(): Promise<string | null> { return null }
export async function save(_token?: string): Promise<void> {}
```

```ts account.ts
import { ConvexClient, type AuthTokenFetcher } from "convex/browser"
import type { FunctionArgs, FunctionReference, FunctionReturnType } from "convex/server"
import { api } from "./convex/_generated/api"
import { load, save } from "./kept"
import { newest } from "./newest"

const url: string = import.meta.env.CONVEX_URL ?? ""

type Account = { signedIn: boolean; refused: string; closed: string }
let account: Account = { signedIn: false, refused: "", closed: "" }
const watchers = new Set<(account: Account) => void>()

function tell(change: Partial<Account>) {
  account = { ...account, ...change }
  for (const push of watchers) push(account)
}

/** `closed` is why the connection closed, `refused` is why nobody is signed in. */
export function watchAccount() {
  return newest<Account>(push => {
    watchers.add(push)
    push(account)
    return () => { watchers.delete(push) }
  })
}

type Tokens = { accessToken: string; refreshToken: string }
let client: ConvexClient | undefined
let tokens: Tokens | undefined
// `finish` settles `over` when the sign-in ends.
let over: Promise<void> | undefined
let finish: (() => void) | undefined

/** A device that cannot keep the token asks for the password after the next launch. */
function hold(next?: Tokens) {
  tokens = next
  void save(next?.refreshToken).catch(() => {})
}

/** Rejects after `ms` without an answer. The client itself keeps trying. */
async function within<T>(ms: number, answer: Promise<T>): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(Error("The server did not answer")), ms)
  })
  try {
    return await Promise.race([answer, late])
  } finally {
    clearTimeout(timer)
  }
}

/**
 * Runs a mutation on a connection of its own, because the client's waits for the token.
 * Answers nothing if the sign-in ends first.
 */
async function apart<T>(run: (door: ConvexClient) => Promise<T>): Promise<T | void> {
  const door = new ConvexClient(url, { unsavedChangesWarning: false })
  try {
    return await Promise.race([run(door), over])
  } finally {
    // Do not wait: a connection that is still opening closes only once it has opened or failed.
    void door.close()
  }
}

const fetchToken: AuthTokenFetcher = async ({ forceRefreshToken }) => {
  const last = tokens
  if (forceRefreshToken && last) {
    const { refreshToken } = last
    const answer = await apart(door => door.mutation(api.auth.refreshSession, { refreshToken }))
      .catch(() => undefined)
    // A sign-out can happen during the wait.
    if (tokens === last) hold(answer?.kind === "rotated" ? answer.tokens : undefined)
  }
  return tokens?.accessToken
}

function end(refused: string) {
  void client?.close()
  client = undefined
  hold()
  finish?.()
  tell({ signedIn: false, refused, closed: "" })
}

/** Signs in with the token of an earlier launch, once there is a network. */
export async function resume() {
  // If the device cannot read the token, ask for the password.
  const refreshToken = client ? null : await load().catch(() => null)
  if (!refreshToken) return
  over = new Promise(resolve => { finish = resolve })
  const answer = await apart(door => door.mutation(api.auth.refreshSession, { refreshToken }))
  if (answer?.kind === "rotated") await connect(answer.tokens)
  else if (answer) end("The sign-in ended. Sign in again.")
}

export async function signIn(username: string, password: string) {
  end("")
  over = new Promise(resolve => { finish = resolve })
  const answer = await apart(door => within(15_000,
    door.mutation(api.auth.signInWithUsernamePassword, { username, password })))
  if (!answer) return
  if (answer.status === "error") {
    return tell({
      refused: answer.userError.error === "RATE_LIMITED"
        ? "Too many tries. Wait a moment."
        : "Check the name and the password.",
    })
  }
  await connect(answer.tokens)
}

async function connect(first: Tokens) {
  hold(first)
  const next = client = new ConvexClient(url, {
    initialAuthTokenReuse: true,
    unsavedChangesWarning: false,
    webSocketConstructor: class extends WebSocket {
      constructor(address: string | URL, protocols?: string | string[]) {
        super(address, protocols)
        this.addEventListener("close", ({ code, reason }) => {
          // The client closes with 1000 itself, for example to replace a refused token.
          if (next === client && code !== 1000) {
            tell({ closed: reason || `The connection ended (${code})` })
          }
        })
      }
    },
  })
  next.subscribeToConnectionState(({ isWebSocketConnected }) => {
    if (isWebSocketConnected && account.closed) tell({ closed: "" })
  })
  await Promise.race([over, new Promise<void>(resolve => {
    next.setAuth(fetchToken, signedIn => {
      if (next !== client) return
      if (signedIn) tell({ signedIn })
      else end(tokens ? "Convex refused this sign-in." : "The sign-in ended. Sign in again.")
      resolve()
    })
  })])
}

export async function signOut() {
  if (client && tokens) {
    const { refreshToken } = tokens
    // Without a connection, let the session end on the server by itself.
    await within(3000, client.mutation(api.auth.signOut, { refreshToken })).catch(() => {})
  }
  end("")
  // Fail the sign-out if the device may still hold the token.
  await save()
}

/** Keeps the answer of a generated query live. */
export function live<Query extends FunctionReference<"query">>(
  query: Query, args: FunctionArgs<Query>
): AsyncIterator<FunctionReturnType<Query>> {
  const current = client
  if (!current) throw Error("Sign in first")
  return newest((push, fail) => current.onUpdate(query, args, push, fail))
}
```

`live` takes the arguments and the answer from your generated API, so `app.ts` repeats no types.

```ts app.ts
import * as session from "./account"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

export function messages(channel: string) {
  return session.live(api.messages.list, { channel })
}

export function account() {
  return session.watchAccount()
}

export async function resume() {
  await session.resume()
  return "ok"
}

export async function signIn(username: string, password: string) {
  await session.signIn(username, password)
  return "ok"
}

export async function signOut() {
  await session.signOut()
  return "ok"
}
```

```contract app.contract
type Account = { signedIn: bool, refused: string, closed: string }

routes nav:
  home "/"

component App:
  state username = ""
  state password = ""
  resource account = account() as shape Account else empty(signedIn=false, refused="", closed="")
  resource resumed = resume() as shape string else empty()
  resource list = messages("general") when account.signedIn as shape string[] else empty()
  mutation entered as shape string
  mutation left as shape string then leave
  action setUsername(value: string):
    username = value
  action setPassword(value: string):
    password = value
  action enter:
    send entered = signIn(username, password)
    password = ""
  action exit:
    send left = signOut()
  action leave:
    nav = reset(nav, path("home"))
  view:
    column gap=8 padding=16:
      if account.closed != "":
        text `Connecting again. ${account.closed}` role="status"
      if account.signedIn:
        text `Messages: ${list.length}`
        button "Sign out" press=exit disabled=pending(left)
      elif pending(resumed):
        text "Signing in" role="status"
      else:
        input value=username input=setUsername autocomplete="username" placeholder="Name" aria-label="Name"
        input type="password" value=password input=setPassword placeholder="Password" aria-label="Password"
        button "Sign in" press=enter disabled=pending(entered)
        text account.refused role="status"
        if failed(entered):
          text "Could not reach the server." role="alert"
        if failed(left):
          text "This device may still keep the sign-in." role="alert"
```

- **The tokens stay in `account.ts`.** No source returns them, and the client does not log them. Leave its `verbose` option off, because it logs the end of each token. Clear the password field after the send, as `enter` does.
- **The client asks for the next token 10 seconds before the current one expires** and sends it on the same connection. Convex Auth’s tokens last a minute by default. The lists stay subscribed. `authRefreshTokenLeewaySeconds` changes the time. If Convex refuses a token, the client asks for a new one up to three times, then `refused` says so.
- **`closed` has the reason that the server gave**, or the code when it gave none, as after a lost network. It is empty again once the client has connected.
- **A sign-in fails after 15 seconds without an answer**, for example without a network, and `failed(entered)` shows it. A refresh waits until the network is back, so a long drop signs nobody out.
- **Signing out closes the connection.** The `reset` in `then` also discards the module and its last answers. Each window or tab has its own sign-in, unless you add [route guards](sign-in.md#show-screens-only-to-signed-in-people), whose reset ends it in all of them.
- **Create the client in `signIn`, without `expectAuth`.** With `convex` 1.51.0, a client that waits with `expectAuth` and gets its token after the connection opened leaves out the message that starts the session.
- **For a sign-in that answers over HTTP**, change the three calls to `api.auth`. Use the browser's `fetch` on the web and [`exact:http`](#share-typescript-state-across-calls) on iOS and macOS, and grant the server's origin with `net.fetch`.

### Keep the Convex sign-in on iOS and macOS

In a standalone iOS or macOS development app without a collection, a session actor can [keep a secret](#keep-a-secret). Replace `kept.ts` of the app above to stay signed in after a restart. `account.ts` stays as it is.

```ts kept.ts
import { read, remove, write } from "exact:secrets"

const name = "convex.refresh"

export async function load(): Promise<string | null> { return read(name) }

export async function save(token?: string): Promise<void> {
  if (token) await write(name, token)
  else await remove(name)
}
```

Add the name to the grants in `app.ts`, and set `app.id` in `app.json`:

```ts
export const grants = `net.websocket wss://happy-animal-123.convex.cloud
secret.keep convex.refresh
clock
crypto.random`
```

- **`resume` exchanges the kept token for a new pair at launch,** and each exchange replaces the kept one. Without a network it waits, and `pending(resumed)` shows that. If the device cannot read the token, as on an iPhone before its first unlock, the app asks for the password.
- **A sign-out removes the token.** So does a session that ended on the server.
- **Open one window at a time.** Two windows would exchange the same token, and the server can end a session whose token is used twice.
- **Try it on a Mac in a signed build.** An ad hoc build signs in but cannot reach the Keychain, so it keeps nothing and each sign-out fails. Build with `exact build macos --unsigned` and [sign the app with its profile](platforms/macos.md#keep-a-secret-on-the-mac). A release build refuses a session actor.
- **The web build refuses `exact:secrets`,** because every script of a page can read what the page stores. Give a web app its own folder with the first `kept.ts`, or let your server keep the login in an `HttpOnly` cookie.

### Read a reply as it arrives

In a standalone iOS or macOS development app, a source that `dataActor` names can import `fetch` from `exact:fetch`. Its promise settles when the headers of the final response arrive, and the source then reads the body in parts. Use it for a chat reply that a server sends word by word.

This example keeps the text so far in the module. Name both `ask` and `soFar` in `dataActor.sources`:

```ts
import { fetch } from "exact:fetch"

export const grants = "net.fetch https://api.example.test"
let text = ""

export async function ask(question: string): Promise<string> {
  text = ""
  const reply = await fetch("https://api.example.test/chat", { method: "POST", body: question })
  if (reply.status !== 200) {
    await reply.body.cancel()
    throw new Error(`Status ${reply.status}`)
  }
  const decoder = new TextDecoder()
  for await (const chunk of reply.body) text += decoder.decode(chunk, { stream: true })
  text += decoder.decode()
  return text
}

export function soFar(): string {
  return text
}
```

In this example, each call to `soFar` returns one answer. To show the text while it grows, refresh a resource over `soFar` from an [`every` task](contract.md#timers). Send one question at a time, because two calls to `ask` would mix their replies in `text`. For a mutation named `answer`, put `disabled=pending(answer)` on the button that sends it.

- Each part is a `Uint8Array` of up to 64 KiB. `{ stream: true }` keeps a UTF-8 character that is split between two parts whole.
- A body takes one reader. In place of `for await`, you can call `reply.body.getReader()`, then `read()` and `cancel()` on the reader.
- A reply holds one of the actor's eight requests until its body ends, fails or is cancelled. Leaving the loop early cancels it. Call `reply.body.cancel()` on a body that you do not read.
- The request fails when no data arrives for 60 seconds. The 35-second limit of `exact:http` does not apply.
- `exact:fetch` refuses `exactBodyTo`. To [save a reply to an app file](#save-a-reply-to-an-app-file), use `exact:http`.
- In `exact test`, the call fails. Try the source in the built app.

## Keep a client for one iOS session

In a standalone development app, return an [async iterator](#keep-a-client-on-the-web) from a session actor to keep a resource live. For a release app, keep the client in an instance property of an [app-owned Swift module](../../@main/modules/AUTHORING.md). Exact creates one instance per session on first use. A second session starts fresh, even in the same process.

On macOS, two windows can [share a Swift store](platforms/macos.md#share-a-swift-store-across-mac-windows). Open one SQLiteData database per login and keep each window’s subscription on its own module.

A standalone [iOS account app](sign-in.md#keep-records-per-account) can run TypeScript and display images. On macOS, an account app can run TypeScript with a single-window development actor. It starts a fresh runtime at each login. Keep private records in the account collection. The Swift counter below uses an app-owned module in an ordinary standalone app.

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

`app.ts` imports other files of the app by relative path, with named imports, such as `import { words } from "./text"`. The path can also end in `.ts`, as in `"./text.ts"`, on every host.

- To run on every host, import only `.ts` files inside the app folder with named imports.
- Without `app-sources`, the web refuses packages from `node_modules`, default exports, re-exports and `import()`. Native builds can bundle pure packages from `node_modules` and accept default exports and re-exports inside imported files.
- If a package's default entry point cannot be bundled for iOS, macOS, Android, `exact open`, `exact test` or `exact verify`, for example because it imports `node:path`, the build tries again with the `browser` condition in the `exports` of every package. If that fails too, the error describes the default entry point. A package that bundles but uses a refused global, such as `window`, gets no second try.
- With [`app-sources`](#keep-a-client-on-the-web), the web build bundles packages for the browser, with or without `dataActor`. It uses the `browser` condition and accepts a package that writes a key it computes, as `table[key] = value` does. `exact test web` runs this build.
- A package in a standalone iOS or macOS development app with `dataActor` can read and write computed keys, such as `table[key] = value`. This also works in `exact test`. The rules for the app's own files stay the same.
- Linux and Windows builds never try the `browser` condition and refuse a package that writes a key it computes, as Zod 4 does. Such a package can run in `exact test` and still fail on Linux or Windows.
- A file that `app.ts` imports only for its types, with `import type`, is checked but not published.
- Without `app-sources`, each file can be at most 256 KiB on the web.
- Native hosts refuse an export of `app.ts` that Contract does not call, other than `grants` (`contract-ts-exports`). Keep helpers in another file, as `words` is in `text.ts`. They leave out `pickFiles`, `saveFile` and `shareFiles`, which [only a page calls](../../@main/web/DATA.md#share-a-file), with the code that nothing else uses.
- `app.ts` can import operations and types from an app-owned `local/<slug>` module listed in `app.json` (on the web, iOS, macOS, Android and Linux).
- `app.ts` can also import operations and types from a [standard package](../../@main/modules/PACKAGES.md#call-a-package-from-typescript) listed in `app.json`, such as `import { getCurrentPosition } from "@exact/location"`. Operations that need a press stay in Contract.

## Keep a secret

`exact:secrets` reads and changes small strings in the device's secret store, such as the keys of an authenticator app. Declare each name with a `secret.keep` line in `grants`, and pass each name as a literal:

```ts
import { read, write } from "exact:secrets"
export const grants = "secret.keep totp.entries"

export async function addKey(key: string): Promise<number> {
  const keys = JSON.parse((await read("totp.entries")) ?? "[]") as string[]
  keys.push(key)
  await write("totp.entries", JSON.stringify(keys))
  return keys.length
}
```

- `read` runs in any call of an export, and `write` and `remove` only in an action's `send`. In a source that `dataActor` names, and in its timers and socket events, all three run once the module has loaded. A value is at most 64 KiB in UTF-8. A call that is not allowed fails with `CAP_DENIED`, whatever its value is.
- A write fails with `ECHANGED` when another writer changed the item after this call last read or wrote it, and the item keeps the other writer's value. A session actor remembers what it read or wrote across calls, so `read` the item again before the next write.
- The entry must be `app.ts`. [`exact test`](testing.md#steps), `exact verify`, [`exact build ios`](platforms/ios.md#build-the-app), [`exact build macos`](platforms/macos.md#keep-a-secret-on-the-mac) and [`exact build android`](platforms/android.md#keep-a-secret) run the import. `exact dev ios` runs it only [from an Exact checkout](platforms/ios.md#link-the-whole-app-from-a-checkout). `exact open` and the other hosts refuse it.
- Set `app.id` in `app.json`. The Apple and Android hosts keep values under the app’s identifier. A Mac app needs a signature with a provisioning profile for that identifier. In an ad hoc build each call fails with `SecretUnavailable`.
- An iOS app keeps each value in the Keychain on this device only. After a restart, each call fails with `SecretUnavailable` until the first unlock. In an iOS app with an [account collection](sign-in.md#keep-records-per-account), values belong to the app and remain available across sign-ins. Use a separate name for each value you want to keep apart.
- An Android app keeps each value encrypted with an Android Keystore key, in a folder that backup and device transfer leave out.
- To require authentication for each use in a standalone iOS app without an account collection, add a policy after the name, as in `secret.keep vault.key biometry-current-set`. The other policies are `user-presence`, `biometry-any` and `device-credential`. You can append `apple.accessible=whenUnlockedThisDeviceOnly` or `apple.accessible=whenPasscodeSetThisDeviceOnly`. Each policy and accessibility setting has separate storage. Switching back can reveal the value saved under the earlier setting.
- Call [`authenticate`](../../@main/modules/PACKAGES.md#exactlocal-auth) from a press with `secret` set to the name. In the mutation’s `then` action, check for `"authenticated"` before sending a `read`, `write` or `remove`. The unlock lasts for one operation in the same session within 10 seconds. Without it the call fails with `PresenceRequired` and shows no prompt. A timer or a socket event of a session actor has no press, so it cannot ask for Face ID. Leave the policy off each name that such a turn uses.
- To let one prompt serve the reads of a list that refreshes, end the line with `hold=` and a time of at most 5 minutes, after `apple.accessible=whenUnlockedThisDeviceOnly` or `apple.accessible=whenPasscodeSetThisDeviceOnly`, as in `secret.keep totp.entries user-presence apple.accessible=whenUnlockedThisDeviceOnly hold=5m`. Call `authenticate` with `secret` and `hold="foreground"`. Each `read` then uses the unlock until the time passes, the screen goes to the background or the device locks. A `write` or `remove` still needs its own prompt. Adding a hold or making it longer needs approval in an update.
- iOS refuses `optional`, `apple.orWatch` and `apple.orCompanion`. macOS and Android builds refuse every presence policy. Under `exact test`, a call on a protected name fails with `PresenceRequired` before the store is read.
- An answer, a console line or an error that holds a string the call read or wrote fails instead, and the failure names the secret but not the value. In development the failure also says where the string lies in the value, as `[0].key`, with `*` for an object key of 8 or more characters. The console lines of a call that fails are dropped. The check looks for the last eight values of each name, and a session actor remembers them in later calls. An error that belongs to no call is checked too. The console lines of a session actor are not checked, because no host shows them.
- A [session actor](#share-typescript-state-across-calls) can keep a secret in a standalone iOS or macOS development app without a collection, and in `exact test`. In an [account app](sign-in.md#keep-records-per-account), the host keeps the login and adds it to requests, and the build refuses the import beside `dataActor`. [Keep the Convex sign-in](#keep-the-convex-sign-in-on-ios-and-macos) is a complete example.

Keep what the screen shows outside the secret. An authenticator app keeps issuer and account names in ordinary storage and only the keys in `totp.entries`, because an answer that held a name from the secret is refused.

The check finds strings of 8 or more characters: each string in a JSON array, object or string, including the keys of an object, or else the whole value. So an answer that holds a property name such as `algorithm` is refused too, if the secret has it as a key. It does not find shorter values, such as a six-digit PIN, numbers inside JSON, or a key in another encoding. It catches mistakes; it does not prove that nothing leaks.

## What a function can use

The web and ibex give `app.ts` different sets of globals. This table lists what works on each:

| Feature | Web | ibex (native hosts and `exact test`) |
| --- | --- | --- |
| Strings, arrays, `RegExp`, `TextEncoder` | Yes | Yes |
| `Intl` | Yes | No |
| `Date.now()`, `new Date()` | With the `clock` grant | With the `clock` grant |
| `Date.parse()`, `Date.UTC()` | Yes | Yes |
| `crypto.randomUUID()` | With `crypto.random`, on a page from HTTPS or `localhost` | With `crypto.random` |
| `crypto.getRandomValues()`, `crypto.subtle.digest()` | No | With the `crypto.random` grant |
| `Math.random()` | No | No |
| `fetch`, `setTimeout` and `WebSocket` | No. A [session actor](#keep-a-client-on-the-web) has `setTimeout` and `WebSocket` | No. A [session actor](#share-typescript-state-across-calls) has `setTimeout` and `WebSocket` |
| `window`, `document`, `navigator`, `self` | No | No |

Without [`app-sources`](#keep-a-client-on-the-web), the web refuses each "No" when it builds the app, with `web.static-required`. The native build refuses `Math.random()`, `setTimeout`, and `Date` and `crypto` without their grants, with `contract-ts-admission`, and `window`, `document`, `navigator` and `self` as forbidden globals. ibex has no global `fetch` or `Intl`. In an ordinary app a call that uses either fails. If the app declares `dataActor`, both app code and packages can test for global `fetch` with `typeof fetch` or `typeof (fetch)`. Both return `"undefined"`. The build rejects reads of global `fetch` in app code and at package load. A package function that reads it later throws when it does. Use the [granted import](#share-typescript-state-across-calls) inside the actor.

For HTTP reads, use a Contract source with a `url`. In `exact dev ios`, a standalone iOS or macOS app without a collection, or an Android, Linux or Windows app, you can use `import { fetch } from "exact:http"` for a mutation. In an app with `dataActor`, the [session actor](#share-typescript-state-across-calls) can also use it to answer a resource. In `exact test`, [the test answers the request](testing.md#answer-a-request-from-typescript).

On Linux, an app that imports `exact:http` can also have a [device collection](data.md#check-which-hosts-run-it) or a [declared stream](../../@main/web/DATA.md#follow-a-declared-stream), but not both. It cannot have an account, a document store, native modules or any other Contract HTTP source. Without a collection, an app with `app.ts` cannot read `exactTime()` or `exactViewport()` on Linux. The import needs [a presenter with an HTTP client](platforms/linux.md#install-the-tools).

On Windows, an `app.ts` that imports `exact:http` cannot also call a native module. Call the module from an action in `app.contract`, or use a Contract HTTP source.

`app.ts` can import from `exact:http` and [`exact:secrets`](#keep-a-secret). In an app with `dataActor`, it can also import from [`exact:fetch`](#read-a-reply-as-it-arrives). Native builds and `exact test` refuse every other `exact:` import, including `exact:env`, `exact:fs` and `exact:mod/*`, with `Cannot find module`.

| To | Use |
| --- | --- |
| Read a setting | [`import.meta.env`](#read-a-public-setting) |
| Keep data on the device | [`persist` or a `collection`](data.md) in Contract |
| Read a file, or use a device feature such as haptics | [A standard package](../../@main/modules/PACKAGES.md) called from Contract or `app.ts`, or [a module of your own](../../@main/modules/AUTHORING.md) |
| Show an empty state | [`use EmptyState from "exact:content"`](controls.md#content-helpers) in a Contract file |
| Animate a loading indicator | [Contract keyframes](motion.md#play-a-sequence-with-keyframes). No host plays the shared clock from `exact:motion` yet. |

The `fetch` URL must match a `net.fetch` grant in `app.ts`. Module initialization cannot send requests. In standalone iOS and macOS development builds, the sources that `dataActor` names can send one on any one-shot call. In an app without a collection, any other function can send one only for a non-durable mutation that a Contract action issued with `send`. A resource read cannot, even when it calls the same function as the mutation.

With `exact:http`, use `fetch(url, method?, body?)` to send text and read the response as text. To set headers, send bytes or read the status, pass an options object. An app with `dataActor` has only the options form of `exact:http`, and every function in its `app.ts` must `await` the result.

```ts
const response = fetch(url, {
  method: "PUT",
  headers: { "Content-Type": "application/octet-stream" },
  body: bytes,
});
const type = response.headers["content-type"];
const received = new Uint8Array(response.body);
```

Omit any fields you don't need. To send a file, see [Send an app file](#send-an-app-file). The method defaults to `GET`. Use string header values. A string body sends UTF-8 text. An `ArrayBuffer` sends all its bytes. A typed array or `DataView` sends only the bytes in the view. A detached buffer or a view outside the current buffer throws a `TypeError` before the request starts.

The options form returns a frozen object with a numeric `status`, frozen `headers`, a frozen `setCookies` array and the whole `body` in one `ArrayBuffer`. Look up a header by lowercase name. A missing header gives `undefined`. Exact joins repeated fields in `headers`, including `Set-Cookie`, with `, `. Read cookies from `setCookies`, which holds each `Set-Cookie` value on its own with its attributes, and is empty when the response sets none. iOS and macOS report the values already joined, so Exact splits them where a comma is followed by a name and `=`. A cookie value that itself contains such text, like `a=1,b=2`, is split there too. On Android a response with more than 255 header fields fails the request.

Leave `host`, `content-length`, `transfer-encoding`, `connection`, `keep-alive`, `te`, `trailer`, `upgrade` and `expect` to the transport. The worker refuses those names, invalid header names and values containing ASCII control characters other than a horizontal tab. See [RFC 9110 §5.5](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.5). On a redirect to another origin it removes `authorization`, `cookie` and `proxy-authorization`.

The app worker checks the original URL and every redirect before connecting. Grant each origin, including its scheme and port. For a name such as `localhost`, the worker also checks every resolved address. Each non-public address needs its own matching IP grant or a matching `net.fetch local-network` grant. The latter covers private and link-local addresses and includes loopback only with `development`. Cloud metadata addresses are always denied.

A 301 or 302 redirect changes POST to GET. A 303 changes every method to GET, including HEAD. When the method changes to GET, the worker drops the body. A 307 or 308 keeps the method and body. The grant for the destination must allow the resulting method.

Use HTTPS. The host accepts the certificates that the system trusts, and iOS and macOS also apply App Transport Security. Plain HTTP reaches only a granted loopback address or a [device on the local network](#talk-to-a-device-on-the-local-network). For local HTTPS on macOS, grant and use a loopback IP with a matching certificate. The worker refuses `https://localhost` there because the system can bypass the selected address.

The request headers you supply and the body must fit together in the VM's remaining heap budget. A response kept in memory has one limit for the status, headers and body together. The worker counts three bytes for the status code and the UTF-8 bytes of every header name and value in the response, including `Location`. Only the remaining bytes can go to the body. The worker cancels the transfer if it exceeds the available heap or the grant’s response limit.

A body that is [saved to an app file](#save-a-reply-to-an-app-file) or read in parts with [`exact:fetch`](#read-a-reply-as-it-arrives) can be larger than the available heap. The grant’s response limit still applies.

Replacing the mutation or closing the session cancels its pending request.

Exact opens at most one upstream connection per admitted hop. Each allowed redirect starts a new hop. If the connection is lost or times out, Exact never reconnects or resends the request. The app receives the error.

Time spent waiting for `fetch` does not count toward the TypeScript call’s default two-second limit. If your code runs too long after the reply arrives, the call can still fail with `[js:timeout]` even though the server completed the write.

Each hop of the request has limits of its own, which depend on the host:

- On iOS and macOS, it fails if no data arrives for 30 seconds, or after 35 seconds in total. A request that [sends an app file](#send-an-app-file), [saves a reply](#save-a-reply-to-an-app-file) or uses [`exact:fetch`](#read-a-reply-as-it-arrives) drops the 35-second limit and fails when no byte has moved for 60 seconds.
- On Linux and Windows, it fails if connecting takes longer than five seconds, or if no byte moves for 60 seconds.
- On Android, it fails if connecting takes longer than 30 seconds, or if no byte moves for 60 seconds.

Android, Linux and Windows send HTTP/1.1. On iOS and macOS, with HTTP/2, the system may send the request again on the same connection when the server reports `REFUSED_STREAM`. A conforming server has not processed the first copy. Request bytes can therefore cross the wire twice on one connection. After receiving `GOAWAY`, the system cannot open another stream on that connection. A retry would require a new connection, which Exact does not open. See [RFC 9113 §8.7](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.7) and [§6.8](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.8).

Exact does not guarantee exactly-once execution. After a lost reply, the app cannot know whether the server acted.

Check what the server applied and reconcile your app’s state before retrying. For a two-step upload, make sure you can find or abandon a session the first request may have created, even if its reply never arrives.

### Talk to a device on the local network

Speakers, lamps and sensors at home often speak plain HTTP. Grant `net.fetch local-network` to reach them on iOS, macOS, Android, Linux and Windows. On iOS, macOS, Android and Linux, [`nearbyServices`](../../@main/modules/PACKAGES.md#exactlocal-network) finds the address and the port. An app on Linux cannot use `exact:http` beside `nearbyServices`, so it asks for the address in a text field or sends the request from an [app-owned module](../../@main/modules/AUTHORING.md).

```ts
import { fetch } from "exact:http";

export const grants = "net.fetch local-network";

export function setVolume(host: string, port: number, volume: number): string {
  const reply = fetch(`http://${host}:${port}/volume`, { method: "PUT", body: String(volume) });
  if (reply.status !== 200) throw new Error(`The speaker answered ${reply.status}`);
  return new TextDecoder().decode(new Uint8Array(reply.body));
}
```

To allow a single device with a fixed address, grant its origin instead, such as `net.fetch http://[fd00::7]:1400`.

- The URL needs a private or link-local address, or a name that ends in `.local`, and the name must lead to such an address. Anything else fails with `Use HTTPS for …`.
- A redirect from the device to anything outside the local network fails, and so does one from outside to a device in plain HTTP.
- The request carries the headers that you write and general ones such as `User-Agent`, but no cookies and no saved password. Anyone on the same network can read it, so do not send a password or a token of your service.
- For requests from `app.ts`, Exact adds no setting that opens plain HTTP to pictures, web views or modules. An Android app with [compiled code](rust.md#send-a-request) (`app.rs`, `app.c` or `app.kt`) differs: `net.fetch local-network` under `grants` in `app.json` makes Android allow plain HTTP for the whole app. To open plain HTTP to only one device's address, grant its IP address there instead, as in `net.fetch http://[fd00::7]:1400`.
- iOS and macOS ask the person before the first connection. The request can fail while they ask, for example with `No route to host`. It fails the same way when they refuse. Send it again after a press.
- The question shows the reason that you write for `@exact/local-network`. An iOS app without that package writes it in `host.ios.localNetworking`. That setting also opens plain HTTP to local hosts for the rest of the app, unless you set `host.ios.appTransportSecurity.allowsLocalNetworking` to `false`.
- An Android update cannot add this grant to an app that was built without it. Build a new version of the app.

On the web, a page from HTTPS cannot load plain HTTP, so it cannot talk to these devices.

### Send an app file

On iOS, macOS, Android, Linux and Windows, `exactBodyFrom` sends an app file, or part of one, as the body. The host reads the file while it sends it, so a video of several gigabytes needs no more memory than a small one.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://uploads.example.com
fs.read app:/data/videos`;

export function sendPart(url: string, path: string, start: number, end: number): string {
  const reply = fetch(url, { method: "PUT", exactBodyFrom: { path, start, end } });
  if (reply.status !== 200) throw new Error(`The server answered ${reply.status}`);
  return reply.headers["etag"] ?? "";
}
```

- Pass a path to send the whole file, or `{ path, start, end }` to send part of it. `end` is exclusive. Leave out `start` to begin at 0 and `end` to stop at the end of the file.
- A path starts with `app:/data/`, `app:/cache/` or `app:/tmp/`. `grants` needs an `fs.read` line that covers it, beside the `net.fetch` line for the URL.
- To send a file that a person picked with [`input type="file"`](controls.md) on Android, iOS, macOS, Linux or Windows, pass the `path` of its `Picked` record and grant `fs.read app:/tmp`. On Linux and Windows the path works only in the window where the person picked the file. Closing the window ends access. On Linux, signing out does too.
- `app.ts` cannot read the bytes of the file. If the server asks for its SHA-256, a module of the app computes it from the same `path`: see [Hash a picked file](../../@main/modules/AUTHORING.md#hash-a-picked-file).
- On Android, a Kotlin [native module](../../@main/modules/AUTHORING.md) can also put a file where a request can read it. The [`documents` module](../../@main/modules/AUTHORING.md#edit-documents-in-place-on-android) does it for a file that the person picks: call `importDocument`. `app:/data/` is the folder `data` in the `filesDir` of the app, and `app:/cache/` and `app:/tmp/` are the folders `cache` and `tmp` in its `cacheDir`.
- On Windows a [native module](platforms/windows.md) saves its files in `app:/data/modules/<name>/`. On Linux, send a picked file or one in `app:/data/`, which is the app's folder below `$XDG_DATA_HOME/exact`. An app that sends requests there cannot have a native module.
- A missing file, an ungranted path, a number that is not a whole number of bytes, or a range past the end of the file throws and sends nothing.
- The file is opened once. Replacing it during the upload changes nothing. If the open file is cut short, the request fails.
- `Content-Length` is the length of the part. Set `Content-Type` yourself if the server needs one.
- A 307 or 308 redirect sends the same part again from its start. Exact does not retry. After a failure, call again with the same range.
- Sending the file does not count toward the call's time limit. The request fails when no byte has moved for 60 seconds, and an upload runs only while the app runs.
- A server can refuse a request, for example for an expired signature, before it has read the whole part. If it closes the connection at once, `fetch` can throw a lost connection instead of returning the server's reply. On Android it returns the reply.

While an ordinary function sends a file, the other functions in `app.ts` wait for it. Send a large file in parts of a few megabytes, each from its own `send`. Show progress by counting the finished parts, and send only the failed part again.

In an app with `dataActor`, the other functions keep running. While `await fetch(…)` sends a file, `uploadProgress()` from `exact:http` returns `{ loaded, total }` in bytes of the part. When several files are on their way, it adds them up. Return it from another source of the actor, and refresh that resource from an [`every` task](contract.md#timers).

In `exact test`, a [`pick` step](testing.md#steps) supplies the file, and `expect request` can compare the bytes that went out. `exact open` has no app files to send. On the web, [trusted TypeScript sources](../../@main/web/DATA.md) can save a picked `File` with `await import.meta.storage.fs.writeFile(path, file)` and use `await fetch(url, { method: "PUT", exactBodyFrom: { path, start, end } })` from `exact:http`. The web import returns a browser `Response`. It uploads files from `app:/data` and `app:/cache` and has no upload progress counter. In the same app, [a Rust source can send the part](../../@main/web/DATA.md#send-the-parts-from-rust) on the web.

On iOS, macOS and the web, [crop a visitor photo](../../@main/modules/PACKAGES.md#accept-only-a-photo-of-a-whole-face) with `cropImage` from `@exact/vision`. Grant `fs.read app:/tmp/picked` in `app.ts` and pass the returned path to `exactBodyFrom` to send just the PNG crop.

### Save a reply to an app file

On iOS, macOS, Android, Linux and Windows, `exactBodyTo` writes the body of a reply to an app file as it arrives. The body never enters the function's memory, so a download can be larger than its 64 MiB.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://media.example.com
fs.write app:/data/videos`;

export function save(url: string, path: string): number {
  const reply = fetch(url, { exactBodyTo: path });
  if (!reply.exactBodyTo) throw new Error(`The server answered ${reply.status}`);
  return reply.exactBodyTo.bytes;
}
```

- A path starts with `app:/data/`. `grants` needs an `fs.write` line that covers it, beside the `net.fetch` line for the URL. Exact makes the folders in the path.
- A reply with a status from 200 to 299 replaces the file once its whole body has arrived. `reply.exactBodyTo` is then `{ path, bytes }`, and `reply.body` is empty.
- Any other reply leaves the file as it was. `reply.exactBodyTo` is `undefined`, and `reply.body` holds the body.
- If the connection is lost, the call throws and the file is as it was. A download runs only while the app runs, and Exact does not resume one. If the app ends in the middle, the next download into the same folder removes the part that arrived. On Windows that part stays, as `.exact-….partial`.
- An ungranted path, a path outside `app:/data/` or a `HEAD` request throws and sends nothing.
- The time limits are those of [an upload](#send-an-app-file), and other functions in `app.ts` wait in the same way.

`exact open` and `exact test` refuse `exactBodyTo`. There, and on the web, read `body`.

The native build admits one use of a forbidden global: a single property read directly behind a `typeof` test that the same name exists, joined by `&&` or `?`. Examples are `typeof navigator !== "undefined" ? navigator.userAgent : ""` and `typeof window === "object" && window.name`. The read can itself be under `typeof`, as in `typeof navigator !== "undefined" && typeof navigator.userAgent === "string"`. ibex defines none of these globals, so the read never runs and the expression gives its other value. Every other use is checked as before, including a call, a longer chain such as `navigator.userAgent.length`, a write, the reversed test `typeof navigator === "undefined" ? "" : navigator.userAgent`, and a read inside an `if` block. So is `typeof navigator.userAgent` with no test before it: unlike `typeof navigator`, it reads `navigator`, and the native build refuses it in app code.

A package from `node_modules` gets one more allowance. Inside its functions the native build replaces each read it would refuse with a throw, so the package builds. It does the same for `typeof navigator.userAgent` anywhere in a package, including outside a function, where a package may keep it behind a test the build does not recognize, such as an `if` block. Code that reaches such a throw fails with a `ReferenceError` whose message names the global. If a line in `grants` would admit the call, as `clock` does for `Date.now()`, the message names that grant too. The build still refuses a read that is certain to run while the package loads, such as `(() => window.name)()` outside other functions, and gives its place in the package.

A package can call `Math.random()` directly when `app.ts` declares `crypto.random`. With `dataActor`, this works in standalone iOS and macOS development apps and in `exact test`. Without `dataActor`, it works in iOS, macOS and Android builds and in `exact open`, `exact test` and `exact verify`. Some packages, such as `bignumber.js`, make this call while they load, so they need the grant even if your code uses no random numbers. Linux and Windows builds do not allow the call, and they refuse `bignumber.js`. With [`app-sources`](#keep-a-client-on-the-web), the web build lets a package make the call with or without the grant.

`app.ts` declares grants in one export, one grant on each line:

```ts
export const grants = `clock
crypto.random`;
```

A build reads this value without running the file. It can come from strings, templates, `+`, a list joined in place such as `["clock", "crypto.random"].join("\n")`, and top-level `const` strings declared above it in `app.ts`. The build refuses a value that calls a function or comes from another file, and names the line.

A `secret.keep` name needs a simpler value in two places:

- A source in an iOS app with `auth` in `app.json` [uses the secret in a header](sign-in.md#use-another-secret-in-a-header).
- A hostless test names the secret in `stored secret`, `expect stored secret` or `fail secret`.

There, write all the grants in one plain string literal, such as `export const grants = "secret.keep device.key"`, or in one template without `${…}`. If you use `+`, `join` or a constant, the compiler reports `app-auth-source-secret` for the header, and `exact test` refuses the test steps.

Named sources receive no `Storage` object. Native builds and the hostless runner refuse `sqlite.open` in `grants`. For [data kept on the device](data.md), check which hosts support `persist` and `collection`. If your iOS app needs SQLite, [keep the connection on a Swift module](#keep-a-client-for-one-ios-session) and expose each transaction as one async operation.

On the web, call the clock and UUID functions directly inside a function. The grants in `app.ts` apply to its imports too. Avoid generating IDs inside a resource that may refresh.

Write functions that use only their arguments and constants, so they behave the same on every host. Without [`app-sources`](#keep-a-client-on-the-web), the web refuses more of TypeScript than the native build does, and without `dataActor` it also refuses state outside a function:

| The web refuses | Write |
| --- | --- |
| A top-level `let` or `var`, or a statement such as a call | State in Contract, passed as an argument |
| A top-level array or object, as in `const SIZES = [1, 2]` | `const SIZES = Object.freeze([1, 2])`, with each inner array or object in an `Object.freeze` of its own |
| A top-level `const` made by a call, `new`, a spread or a member, as in `new Map()`, `[...A]` or `SIZES.length` | The value itself, one computed from the constants above it, as in `WIDTH * HEIGHT`, or a function |
| Two indexes in a row, as in `rows[i][j]`, also with `!` between them | `const row = rows[i]`, then `row[j]` |
| A call through an index, as in `steps[0]()` | `const step = steps[0]`, then `step()` |
| `enum`, `namespace`, `declare const`, a `this` parameter | A string literal union, a plain declaration, an ordinary parameter |
| `private`, `readonly` and the like on a parameter of a constructor | A field that the constructor sets |
| A computed name when taking an object apart, as in `const { [key]: value } = table` | A `Map`, and `table.get(key)` |

Casts, `!`, `satisfies` and generic functions work on every host. The native build refuses [a text key in brackets](#check-your-code), which the web accepts. To hear of both, run `exact check web` and `exact check ios` early.

ibex gives a call two seconds to run, with a [fresh deadline after a local operation](#keep-a-client-for-one-ios-session). Waiting for `fetch` from `exact:http` or `exact:fetch` does not count. Each runtime has 64 MiB of memory and 1 MiB of stack. ibex refuses `eval` and `Function`.

## Check your code

`exact check ios` and `exact check android` compile `app.ts` for named sources with the same compiler as a standalone build. The compiler accepts a key in brackets only if the code around it shows that the key is a number or a fixed name. A loop counter does, but a parameter does not, even with the type `number`. This also holds for typed arrays. Write `rows[+i]` instead of `rows[i]`, and `grid[+row * width + +column] = value` for a cell of a matrix. For a text key, use a `Map`. Plain `exact check` includes the iOS check when `app.json` declares `host.ios`.

`exact check web`, `exact check macos`, `exact check linux` and `exact check windows` also compile `app.ts`. The preview check in `exact check --strict` validates the `grants` export and flags `sqlite.open` without compiling TypeScript.

Before a release build, add `--release`, as in `exact check ios --release`. For iOS, Android and macOS, the check then compiles `app.ts` with `process.env.NODE_ENV` set to `"production"`. It finds errors in code that a plain check leaves out, such as a call to `eval` behind `process.env.NODE_ENV !== "development"`. For an iOS app with a collection, `exact check ios` does not compile `app.ts`, with or without `--release`.

In an app with no `app.ts` (and on iOS, no collection), `exact check ios --release` and `exact check android --release` also refuse a Contract call to a function that nothing answers. A plain check accepts it. Export the function from `app.ts`, or answer it in Rust with [live queries](rust-data.md#live-queries). [Fixed answers](rust-data.md#fixed-answers) work on iOS but not on Android.

[Install the TypeScript tools](start.md#typescript-tools) in the cache. Exact looks for `exact/ts-tools/esbuild-0.28.2-tsc-7.0.2` under `$XDG_CACHE_HOME` and then `$HOME/.cache`. If you set `EXACT_TS_TOOLS_DIR`, Exact looks only there. Set it to the folder that holds `esbuild-0.28.2-tsc-7.0.2`, with `bin/exact-ts-build` beside it for Android.

To check types with another program than the pinned `tsc`, set `EXACT_TS_CHECKER` to its path or to its name on `PATH`. `EXACT_TS_CHECKER=bun` runs `bun check` and needs Bun 1.4.5 or later. On Windows, a name finds only an `.exe` file. The pinned tools must still be installed, because they include esbuild. A web build whose toolchain includes TypeScript uses that copy and ignores the variable.

Without the tools, `exact check ios` and `exact check android` still check the Contract and grants. They warn that they skipped `app.ts` and exit 0 if there are no errors. `exact check android` also warns when `bin/exact-ts-build` is missing, because the build needs it. With `--strict`, these warnings fail the check. An app with `dataActor` requires the tools even without `--strict`.

Without the tools, the web still builds the Words example and reports `web.ts-check-skipped`. Both `exact check macos` and `exact check linux` fail with `contract-ts-tools-missing` for any `app.ts`. `exact check windows` needs the tools when the Contract calls a function of `app.ts`. The `exact test` command needs the tools for imports, for public settings and for `dataActor`. It runs a single-file `app.ts` inline when the app uses none of them.

## Read a public setting

On iOS, Android, macOS, Linux and in [trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources), add `"env": ["API_BASE"]` to `app.json` and read `import.meta.env.API_BASE` in TypeScript. Use the name directly. You cannot copy the `env` object or look up a key with brackets. An app-owned module gets a setting [as an argument](../../@main/modules/AUTHORING.md#give-a-module-a-server-address).

The build uses the first value it finds in the process environment, `.env.local` or `.env` beside `app.json`. A missing value is `undefined`. The value ships in the bundle, so keep secrets out of it. Each declared name must be read in TypeScript or used as a [Contract API base](contract.md).

## Choose where logic goes

- A short calculation over state: a `derive` in Contract.
- A longer calculation, parsing or formatting: a function in `app.ts`.
- A request to a server: a `source` in Contract.
- A platform feature, such as the camera or a file: a standard package or an [app-owned module](../../@main/modules/AUTHORING.md).

Put logic that every host runs in `app.ts`. [Data answered in Rust](rust-data.md) differs by host:

- **Fixed answers** run on the web, iOS and Linux.
- **Live queries** run on iOS, macOS, Android, Linux, Windows and, beside `app.ts` in [trusted browser sources](../../@main/web/DATA.md#send-the-parts-from-rust), the web. On iOS, macOS, Android and Windows they need a standalone app built from a clone of the Exact repository. Build the Android app on macOS or Linux, and the Windows app on Windows.

For local writes on macOS, `host.macos.store` selects [`store.rs`](rust-data.md#what-a-query-can-do).

An app-owned module can answer its `async` and `read` operations [in Rust](../../@main/modules/AUTHORING.md#write-a-provider-in-rust) on iOS, macOS, Android, Linux, Windows and the web. `app.ts` can await the module's `async` operations, on Linux and Windows within the limits listed under [Wait for a promise](#wait-for-a-promise). Request a `read` operation from a Contract resource, not from `app.ts`.
