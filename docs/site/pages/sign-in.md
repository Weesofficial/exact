# Sign-in and secrets

An app can sign a person in to its own service and send that person's access token with its requests. Contract reads who is signed in and starts sign-in and sign-out, but it never holds the token: the host keeps the token and adds it to a request as the request leaves.

The sign-in flow depends on the host.

- **iOS** signs in through a browser with PKCE or with a [password](#sign-in-with-a-password) in an app that keeps its records per account (see [Keep records per account](#keep-records-per-account)). The host stores the tokens in the Keychain.
- **The web** can use a public OAuth client on a static site or a server-managed cookie session. The page never sees a token (see [Sign in on the web](#sign-in-on-the-web)).
- **Linux** signs in to an app with an account-partitioned collection. Use an HTTPS origin as the issuer, or `http://127.0.0.1:<port>` for a local test provider, endpoints at that issuer and `<app.id>:/oauth` as the callback. The only API request allowed is a `GET` of one address at the issuer with `Authorization: Bearer {secret:<auth.secret>}`. It answers `{"subject": …}` for the signed-in person. The app can also open a [declared stream](../../@main/web/DATA.md#follow-a-declared-stream). Linux can also [sign in with a user name and password](#sign-in-with-a-password).
- **macOS** can build an [account app](#try-sign-in-on-macos) with browser or [password](#sign-in-with-a-password) sign-in. Its [windows share the sign-in](windows.md#share-an-account-between-windows). The AppKit flow is **unverified for distribution**.
- **Android** can [sign in and read an account](#sign-in-on-android) using a browser Auth Tab.

## Show screens only to signed-in people

Make the sign-in a route of its own and give the other routes a [guard](contract-grammar.md#routes), whichever way the app signs people in. While `signedIn` is false, the guard opens `login` instead. A refused screen draws nothing and makes no request. To also send a signed-in person away from `login`, give it the opposite guard, `when !signedIn else redirect notes`.

```contract
routes nav:
  notes "/" Notes:
    when signedIn else redirect login
    note "/note/:id" Note
  login "/login" ?next: string = "/" Login
  notfound render=build

component App:
  state me = "" persist
  derive signedIn = me != ""
  provide:
    signIn
    signOut
  action signIn(name: string, location: string):
    me = name
    nav = reset(nav, location)
  action signOut:
    me = ""
    nav = reset(nav, path("login"))
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet

component Login(next: string):
  inject:
    signIn: action(string, string)
  view:
    column gap=8 padding=16:
      h1 "Sign in"
      button "Sign in as Kit" press=signIn("Kit", next) testId="sign-in"

component Notes:
  inject:
    signOut: action()
  view:
    column gap=8 padding=16:
      h1 "Notes"
      link "Groceries" href=path("note", "groceries") testId="open"
      button "Sign out" press=signOut testId="sign-out"

component Note(id: string):
  view:
    h1 id
```

- A guard also covers the routes indented under its route.
- A guard can read states and resources of the root, also through a `derive`. A resource that it reads takes no arguments, `when`, `for` or `pages` (`route-guard-resource-shape`). A row that belongs to the signed-in person usually has the first two. [Guard on an answer that needs a token](#guard-on-an-answer-that-needs-a-token) shows what to do then.
- The query `next` of the login route receives the address that the guard refused. A person who opens a link to `/note/groceries` while signed out signs in and arrives at that note. Without `?next`, the address is lost.
- A link can carry any `next`. An action that calls `reset` with an address outside the app is refused and its changes are undone, so such a link opens no other site and signs nobody in.
- When a login expires, pass the current address on, so that the person returns to it after signing in. A sign-out by the person needs no `next`.

  ```text
  action expired:
    let at = top(nav).url
    me = ""
    nav = reset(nav, path("login", next=at))
  ```
- A link or a [tap on a push](../../@main/modules/PACKAGES.md#register-for-push) that arrives while nobody is signed in also reaches `next`. A `go` works before any `outlet` is drawn. A sign-in that ends in `reset(nav, "/")` loses the address.
- A sign-out clears what the root holds about the person and calls `reset` in the same action. The browser's Back then opens none of the last person's screens. In an app without `partition account`, `reset` also deletes every answer that `keep` stored, and public content is stored again when it next loads. On iOS, macOS and Android it does so from any window, also without a connection.
- Give every resource of the root that is asked with the person's token or ID a `when` that is false while nobody is signed in, as in `resource orders = getOrders(token) when token != ""`. Signing out then removes its answer at once. Without the `when`, the next person sees the last one's answer until a new one arrives. `exact check` names such resources (`lower-signed-out-answer`).
- An action that switches from one person to another, with no moment signed out between them, shows the first one's answer until the new one arrives. If the request has the token or ID as an argument, `current(orders)` is false meanwhile.
- Call `reset` only for a sign-in and a sign-out. [To move between screens](contract.md#move-between-screens), use `select`, `open` or `go`.
- For a code that several people share, such as a class code, write `input type="password" autocomplete="off"`. The field hides the code, and iOS does not offer to save it. After a sign-in with a password field that has no `autocomplete`, or has `current-password` or `new-password`, iOS shows its "Save Password?" sheet over the app. Use `one-time-code`, which has no sheet either, for a code that the person receives in a message. A browser can still [offer to save](https://developer.mozilla.org/docs/Web/Security/Practical_implementation_guides/Turning_off_form_autocompletion) what is typed in a password field. If the code need not be hidden, use `type="text"`.
- A guard chooses the screen and protects no data. The server must still check who asks before it answers.
- If the guard reads a resource with `keep`, the last answer opens the guarded screen at the next launch and in a new window when the server cannot be reached. An answer 401 or 403 from the server deletes it, and the guard refuses. In an app without `partition account`, `reset` deletes it too. A state of the app, such as `locked`, does not: it starts at its declared value in the next window, which then opens the screen. Let the server or a sign-out with `reset` end the access.
- Keep what a person types [where the next person cannot see it](forms.md).

### Guard on an answer that needs a token

Here the server decides who is a member, and the request for that needs the token. The guard cannot read `me`, which has an argument and a `when`. It reads a state instead, which an action sets once the answer has arrived:

```contract
type Me = { id: string, name: string }
source getMe(token: string) -> Me:
  url "https://notes.example/me"
  header "Authorization" "Bearer {token}"

routes nav:
  notes "/" Notes:
    when member != "" else redirect login
  login "/login" Login
  notfound render=build

component App:
  state token = "" persist
  state member = "" persist
  resource me = getMe(token) when token != ""
  derive found = match me { case Ok(m) => m.id, case _ => "" }
  task arrived when found != "" && found != member key=found:
    after(1, enter)
  provide:
    signIn
  action signIn(value: string):
    token = value
  action enter:
    member = found
    nav = reset(nav, "/")
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet

component Login:
  inject:
    signIn: action(string)
  view:
    button "Sign in" press=signIn("t1") testId="sign-in"

component Notes:
  view:
    h1 "Notes"
```

`member` is kept with `persist`, so a member opens the app on `notes` without waiting for the answer. If the server can end a membership, clear `member` and call `reset` when an answer says so. When the sign-in's own reply says who the person is, set the state in the action of its `then` and leave out the task.

## Configure sign-in

The `auth` block in `app.json` describes the provider. This one is for an iOS app:

```json app.json
{
  "name": "Books",
  "app": { "id": "com.example.books", "name": "Books" },
  "auth": {
    "kind": "oauth2-pkce",
    "issuer": "https://id.example.com",
    "authorizationEndpoint": "https://id.example.com/oauth/authorize",
    "tokenEndpoint": "https://id.example.com/oauth/token",
    "clientId": "books-ios",
    "scopes": ["openid", "profile"],
    "callback": "com.example.books:/oauth",
    "secret": "auth.access_token"
  }
}
```

The `auth` block requires all the keys shown above and refuses unknown keys.

| Key | Value |
| --- | --- |
| `kind` | `"oauth2-pkce"`. On iOS, macOS and Linux, `"password"` [asks for a user name and password](#sign-in-with-a-password) and takes fewer keys. |
| `issuer` | The provider's HTTPS issuer URL (or loopback HTTP URL for `localhost` or `127.0.0.1`), with no user name, password or fragment. A provider-supplied issuer must match it exactly (see [What the token endpoint returns](#what-the-token-endpoint-returns)). |
| `authorizationEndpoint`, `tokenEndpoint` | HTTPS URLs with no user name, password or fragment, and no reserved OAuth parameters in their query (`response_type`, `client_id`, `redirect_uri`, `scope`, `state`, `code_challenge`, `code_challenge_method` on the authorization URL; `grant_type`, `code`, `client_id`, `redirect_uri`, `code_verifier`, `refresh_token` on the token URL). HTTP is accepted for `localhost` and `127.0.0.1` (manifest checks also accept `[::1]`, which native OAuth rejects). |
| `clientId` | The app's client ID at the provider. |
| `scopes` | A non-empty list of non-empty strings without whitespace or control characters. |
| `callback` | The redirect URI registered with the provider: a private scheme in reverse-DNS form, such as `com.example.books:/oauth` or `com.example.books://oauth`. Its query cannot name `code`, `state`, `iss`, `error`, `error_description` or `error_uri`. |
| `secret` | The name that requests use for the access token, such as `auth.access_token`: 1 to 64 lowercase letters, digits, `.`, `_` or `-`, without a leading `.`. |

Public clients on iOS, macOS, Android and the web can set these fields in `auth`. Android and static web clients require `userInfoEndpoint`.

```json
{
  "resource": "https://api.example.com/books",
  "authorizationParameters": { "prompt": "select_account", "ui_locales": "en fr" },
  "userInfoEndpoint": "https://id.example.com/userinfo"
}
```

- `resource` gives the API's absolute HTTPS URL for [RFC 8707](https://www.rfc-editor.org/rfc/rfc8707). The host sends it on authorization, code exchange and refresh. Use one resource per client.
- `authorizationParameters` adds public string values to the authorization request only. Give the original values and let the host encode them. Avoid secrets, repeated names and fields the host controls, including state, scope, redirect and PKCE parameters.
- `userInfoEndpoint` selects the provider's [UserInfo endpoint](https://openid.net/specs/openid-connect-core-1_0.html#UserInfo). Choose a provider that accepts this API's access token there. See [What the token endpoint returns](#what-the-token-endpoint-returns).

An optional `web` entry adds sign-in on the web (see [Sign in on the web](#sign-in-on-the-web)). Using the account without an `auth` block is refused with `app-auth-required`.

### Sign in with a password

On iOS, macOS and Linux, use this for a service that already exchanges a user name and password for tokens. For a new service, use the browser flow above: [OAuth's current security guidance](https://www.rfc-editor.org/rfc/rfc9700#section-2.4) rules out the password grant.

```json app.json
{
  "name": "Books",
  "app": { "id": "com.example.books", "name": "Books" },
  "auth": {
    "kind": "password",
    "issuer": "https://id.example.com",
    "tokenEndpoint": "https://id.example.com/oauth/token",
    "clientId": "books",
    "secret": "auth.access_token"
  }
}
```

Contract stays the same as with a browser. `exactSignIn()` opens a dialog that asks for the user name and password and names the service that receives them. The app never sees the password. The host sends it once and does not store it. The access token fills the request header as usual, and the host uses the refresh token to replace it.

- `scopes` is optional. `callback` and the other browser settings are refused.
- A refused password answers with the code `invalid_credentials`. Each `exactSignIn()` asks again.
- The host sends the [standard form request](https://www.rfc-editor.org/rfc/rfc6749#section-4.3.2) with `grant_type=password`, `client_id`, `username`, `password` and any `scope`. The service must accept `grant_type=refresh_token` at the same endpoint, and its answers must name the [issuer and subject](#what-the-token-endpoint-returns). If the service expects another format, set [`tokenRequest`](#match-the-services-token-request).
- To refuse a password or a refresh token, the service answers 400 or 401 with `{"error": "invalid_grant"}`. After any other refusal, `exactSignIn()` answers with the code `token_http`, and a refused refresh leaves the account signed in.
- On Linux, the token endpoint is at the issuer, and the only API request is a `GET` of one address there, such as `<issuer>/api/me`, that answers `{"subject": …}`.
- `exact check` refuses `"password"` for Android and Windows. A web build works if `auth.web` names a [cookie session](#use-an-account-server).

#### Match the service's token request

`auth.tokenRequest` describes a service that differs from the standard. This one takes JSON and a public API key, calls the user name `email` and returns the account as `{"user": {"id": …}}`:

```json
"tokenRequest": {
  "format": "json",
  "headers": { "apikey": "your-public-key" },
  "usernameField": "email",
  "subjectField": "user.id"
}
```

Each setting is optional and applies to sign-in and to every refresh.

- `format` is `"form"` (the default) or `"json"`. With `"json"`, the body is an object of strings, and `grant_type` is in both the body and the query of `tokenEndpoint`.
- `headers` are sent with each token request, not with the app's API request. They ship with the app, so use public values only. The host sets `Accept`, `Authorization`, `Content-Type`, `Cookie`, `Host` and the connection headers itself and refuses them here.
- `usernameField` replaces `username` in the body.
- `subjectField` is the path to a string or whole number that identifies the account. The answer may then leave out the issuer. If it names one, it must be `auth.issuer`.

Changing `tokenRequest` in an update keeps the signed-in account and its records.

## Read the account

`exactAccount()` is a source that the host answers with the signed-in account. Declare a record type with any of the fields `state`, `subject` and `error`, all strings, and read it with a resource:

```text
type Account = {
  state: string,
  subject: string,
  error: string,
}

component Books:
  resource account = exactAccount() as shape Account
  derive signedIn = account.state == "signed-in"
```

- `state` is `"signed-out"`, `"signed-in"`, `"locked"` or `"unavailable"` on iOS, macOS and Linux. Android and static web clients report `"signed-in"` or `"signed-out"`. With a [cookie session](#sign-in-on-the-web), the server answers it.
- `subject` is the account's identifier at the provider, or `""` when no one is signed in.
- `error` gives the error code if the host cannot read the account store.
- Another field is refused with `type-account-shape`, so a token never reaches a Contract value. The resource takes no arguments and no `keep` (`type-account-keep`).

## Sign in and out

`exactSignIn()` and `exactSignOut()` are sources that an action sends into a mutation. The reply has any of the fields `ok`, `code`, `message` and `retryable`:

```text
type AuthOutcome = {
  ok: bool,
  code: string,
  message: string,
  retryable: bool,
}

component Books:
  mutation signInAttempt as shape AuthOutcome
  mutation signOutAttempt as shape AuthOutcome
  action signIn:
    send signInAttempt = exactSignIn()
  action signOut:
    send signOutAttempt = exactSignOut()
```

On iOS and macOS, `exactSignIn()` opens the provider's sign-in page in a system sheet (`ASWebAuthenticationSession`) and exchanges the code for tokens with PKCE. `exactSignOut()` clears the stored tokens.

Both answer with a reply, whether they succeed or not. A sign-in that succeeds has `ok` true and the code `signed_in`, and a sign-out `signed_out`. One that does not has `ok` false, a code such as `access_denied` when the person cancels or `invalid_token_response` when the token endpoint's answer is not what Exact expects, a `message` to show, and `retryable`. The mutation holds an option until the first reply, so read it with `match`:

```text
derive signInWhy = match signInAttempt { case some(r) => r.ok ? "" : r.message, case none => "" }
```

### Cover the screens until someone signs in

Use a cover for a lock that opens again on the same screen. For a sign-in, [a guard](#show-screens-only-to-signed-in-people) is shorter. A cover drawn over the `outlet` hides the screens from the eye only. Tab and a screen reader still reach the buttons behind it. An `if` around the `outlet` takes the screens away, and each starts with new state when they return. An element with `inert` cannot hold the `outlet`. So provide the value and write `inert` on the outermost element of every screen:

```contract
routes nav:
  notes "/" Notes:
    note "/note/:id" Note
  notfound render=build

component App:
  state locked = true
  provide:
    locked
  action unlock:
    locked = false
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet
      if locked:
        column position="absolute" inset=0 padding=16 gap=8 background-color="light-dark(white, black)":
          text "Locked" role="heading" aria-level=1
          button "Unlock" press=unlock

component Notes:
  inject:
    locked: bool
  view:
    column position="absolute" inset=0 padding=16 inert=locked:
      text "Notes" role="heading" aria-level=1
      link "Groceries" href=path("note", "groceries")

component Note(id: string):
  inject:
    locked: bool
  view:
    column position="absolute" inset=0 padding=16 inert=locked:
      text id role="heading" aria-level=1
```

The screens keep their state under the cover. `inert` works on every host.

On Linux and Windows, it blocks input and reports the covered controls as disabled, but a screen reader can still read the covered text. See [Focus](accessibility.md#focus) for what it does on each host.

## Send the token with a request

With a single client, a source adds the access token to a request with a `{secret:<name>}` placeholder in a header:

```text
type Profile = {
  name: string,
}

source me() -> Profile:
  url "https://api.example.com/me"
  header "Authorization" "Bearer {secret:auth.access_token}"
```

- Use the name from `auth.secret` in `app.json` for the access token. It needs no separate grant.
- A placeholder works only in a header, never in the URL.
- On iOS and macOS the host fills the placeholder from the Keychain as the request leaves. With no token stored, as when no one is signed in, the request is refused before anything is sent. The Keychain item stays on the device and can be read only after the device is first unlocked.
- On iOS and macOS, when a request gets a 401, or the token has expired, the host refreshes the token once and sends the request again. A refusal of the refresh token (`invalid_grant`) signs the person out.
- The web refuses a `{secret:…}` header with `web.static-required`. A public client sends the token to the configured API origin. With a cookie session the server adds it (see [Sign in on the web](#sign-in-on-the-web)).

### Sign in to two APIs on Apple hosts

Register two public clients with the same provider, callback and scopes.
Set `auth.clientId` and `auth.resource` for the first API. Add the second
client in `auth.apple.additionalClients`. For example, add these fields
inside the existing `auth` block.

```json
{
  "resource": "https://api.example.com/books",
  "userInfoEndpoint": "https://id.example.com/userinfo",
  "apple": {
    "additionalClients": [
      { "clientId": "catalog", "resource": "https://catalog.example.com/items" }
    ]
  }
}
```

Use the same `Authorization` header with `{secret:auth.access_token}` for
both sources. Exact selects the token by the HTTPS origin of each request.
The two resources must have different origins. Requests with that header
to any other origin fail before they leave the device.

One `exactSignIn()` opens two authorization sheets in sequence. UserInfo
must accept each API's token and return the same `sub`. Exact saves both
tokens together in the Keychain. Cancelling either sheet leaves the
previous login intact. Sign out before switching an installed app to a
different client configuration.

The pair requires a new sign-in when either token expires or an API
rejects it. Exact discards both refresh tokens so it cannot refresh only
half of the login. Configure [web clients](#sign-in-from-a-static-site)
separately.

### Use another secret in a header

On iOS and macOS, a request can use a second header such as `header "X-Device-Key" "{secret:device.key}"`. Declare `secret.keep device.key` in the app's data module. If you put the grant only in `app.json`, the compiler reports `app-auth-source-secret`. The grant lets the host read the secret. The value must already be in the Keychain when the request leaves.

In a TypeScript app, export the grants in `app.ts` as one plain string literal or one template without `${…}`, with one grant per line. The compiler also reports `app-auth-source-secret` if you build the value with `+`, `join` or a constant.

```ts app.ts
export const grants = "secret.keep device.key";
```

Without `app.ts`, use a Rust data crate (`data/Cargo.toml`) and return the literal from `grants()` in `data/src/lib.rs`.

```rust data/src/lib.rs
pub fn grants() -> &'static str {
    "secret.keep device.key"
}
```

### What the token endpoint returns

The token endpoint answers with JSON of at most 32 KiB, with these fields:

| Field | Value |
| --- | --- |
| `access_token` | The bearer token. |
| `token_type` | `"Bearer"`. |
| `subject` or `sub` | The account's identifier. Optional with `userInfoEndpoint`. |
| `issuer` or `iss` | The same issuer as `auth.issuer`. Optional with `userInfoEndpoint`. |
| `refresh_token` | Optional. Without one, an expired token means signing in again. |
| `expires_in` | Optional. The token's lifetime in whole seconds, zero or greater. |

With `userInfoEndpoint`, a standard bearer response is enough. After both sign-in and refresh the host sends a GET to the configured endpoint with the new bearer token. It requires HTTP 200 and a JSON object of at most 32 KiB containing a nonempty string `sub`. The host refuses redirects. The subject must agree with any subject in the token response and stay the same on refresh.

The host pairs that subject with `auth.issuer`. Any [authorization response issuer](https://www.rfc-editor.org/rfc/rfc9207) in the callback, token response issuer or UserInfo `iss` must match. The host ignores `id_token`. If you see `invalid_userinfo`, check that the endpoint accepts the access token issued for this resource and returns the same subject on refresh. Without UserInfo, include both identity fields in the token response.

### Test UserInfo in the iOS simulator

From a source checkout, run the local provider with your callback scheme.

```sh
cargo run --locked -p exact-auth-test-idp --bin exact-auth-idp -- \
  --port 8787 --callback-scheme com.example.books
```

For the simulator build, use `http://127.0.0.1:8787` as the issuer, with
`/oauth/authorize`, `/oauth/token` and `/userinfo` on that issuer.
Register `com.example.books:/oauth` as the callback in `app.json`.
Choose the same test account on both sheets, then repeat with different
accounts. Only the matching pair should sign in. The provider checks
PKCE and the bearer for UserInfo. It does not serve your resource APIs.

## Keep records per account

On iOS and macOS, sign-in works only in an app whose collection keeps separate records for each account, with `partition account keep-sealed`. [Keep data on the device](data.md#keep-records-in-a-collection) covers collections. This app signs in, shows the account's name from the API above, and keeps each account's books apart:

```text
type Book = {
  id: string,
  title: string,
}

collection books: Book key id origin:
  order (title)
  partition account keep-sealed

component Books:
  state draft = ""
  resource account = exactAccount() as shape Account
  resource profile = me() when account.state == "signed-in" as shape Profile else empty(name="")
  mutation signInAttempt as shape AuthOutcome
  mutation signOutAttempt as shape AuthOutcome
  derive signedIn = account.state == "signed-in"
  derive signInWhy = match signInAttempt { case some(r) => r.ok ? "" : r.message, case none => "" }
  action signIn:
    send signInAttempt = exactSignIn()
  action signOut:
    send signOutAttempt = exactSignOut()
  action typeTitle(v: string):
    draft = v
  action add:
    if signedIn && draft.trim() != "":
      write books.add(Book(title=draft))
      draft = ""
  view:
    column gap=8:
      if !signedIn:
        button "Sign in" press=signIn disabled=pending(signInAttempt)
        if signInWhy != "":
          text `Sign-in failed: ${signInWhy}` role="status"
      if signedIn:
        text `Signed in as ${profile.name}`
        button "Sign out" press=signOut
        input value=draft input=typeTitle aria-label="Title"
        button "Add book" press=add
        list virtualized=true height=384 estimated-item-height=48:
          for b in books:
            row height=48:
              text b.title
```

With the `Account`, `AuthOutcome` and `Profile` types and the `me()` source from the sections above, and the `app.json` from [Configure sign-in](#configure-sign-in), `exact check ios app.contract` accepts this app. To run it, use a Mac with Xcode and [Exact from a clone](start.md#install-exact). This links the app without a host pack:

```sh
exact build ios --sdk simulator
xcrun simctl install booted .exact/build/ios/simulator/Books.app
```

For a phone, run `exact build ios --sdk device --unsigned` and sign the bundle. `exact dev ios` cannot open an app with a collection yet.

- The collection opens only while an account is signed in. Signed out, it is closed and writes are refused.
- Signing out, or signing in as another account, closes the collection. The records stay on the device, in a folder for each account, and open again when that account signs in.
- `partition account keep-sealed` without an `auth` block is refused at the collection's declaration.

For an iOS app with an account partition, keep text fields simple. Use `value` and one `input` handler. Omit `submit`, `keycapture`, `keydown` and `hover`, and avoid combining `input` and `change` on one field.

The same standalone app can display images and call TypeScript sources.
Put the exported functions in `app.ts` beside `app.contract`. The build
compiles them into `app.ibc`. Each login starts a fresh runtime, so keep
offline data in the account collection. Use the declared request header
for credentials. TypeScript receives only the arguments you pass it.
Include both `origin.plan` and `app.ibc` when signing a release.

In a single-window iOS or macOS development build, a [data actor](typescript.md#share-typescript-state-across-calls) can keep a client for one login. Try this in `apps/notes/release` with the local provider running. Add this member to `app.json`.

```json
{ "dataActor": { "scope": "session-reset", "sources": ["visit"] } }
```

Create `app.ts` beside `app.contract`. This client counts successful profile requests while you edit a note.

```ts
import { fetch } from "exact:http"
export const grants = "net.fetch http://127.0.0.1:8787"
let count = 0
export async function visit(draft: string): Promise<number> {
  if (!draft) return 0
  const response = await fetch("http://127.0.0.1:8787/api/me", {})
  if (response.status !== 200) throw new Error("Profile unavailable")
  return ++count
}
```

Add this resource to the component that owns `draftText` and show `text visits.toString()` in its column.

```text
resource visits = visit(draftText) as shape number else empty()
```

Sign in and type one letter. Wait for 1, then type another and wait for 2. A token refresh keeps the count. Signing in, signing out, switching accounts or resetting navigation cancels pending requests and starts a fresh count.

Grant each origin in `app.ts`, including the scheme and port. Exact checks each redirect and strips URL fragments before sending the request. While signed in, the host adds the access token to requests to the origin of `auth.issuer`. Other granted origins receive no bearer. Leave `Authorization` and `Cookie` out of the script.

Sources in the same actor can await one shared request. If several requests get a 401 and a refresh token is available, the host refreshes once and retries each request once. If a response echoes the bearer, the host discards its headers and body. A 401 still triggers refresh. If the retry also echoes the bearer in a 401, the script receives only the status. For any other status, an echo makes `fetch` fail.

Await `fetch` from `exact:http` and return one result per call. An account actor cannot stream responses, open WebSockets, call `local/storage` or import `exact:secrets`. A timer left running, an async iterator or a promise with no operation that can settle it fails the call. If a call exceeds its time or memory limit, the host cancels the actor’s pending requests, including writes from other sources. The next call starts with fresh module state.

Use `exact test --target ios` or `exact test --target macos` for a collection app with `dataActor`. Without a target, `exact test` refuses this combination.

For files, run `exact module install storage` and add `storage.files` to
`grants`. Call `local/storage` from `app.ts` while signed in. On this iOS
host, file access follows the account partition. A second account cannot
open the first account's files. Signing out retains the files for the next
login to that account. Delete them before sign-out if required.

The standalone iOS account host supports SVG, alerts, dialogs, gestures,
drag handles, reorder lists and `share`. For `copyText`, add
`clipboard.write` to `grants` in `app.json`.
With `share_target`, the iOS share sheet can [post a share with the
login's token](../../@main/contract/reference/APP-JSON.md#posting-the-text-from-the-sheet).
For a sign-out confirmation, call `showModal("confirm")` from the first
button. Call `exactSignOut()` only in the dialog's confirmation action.

Back guards, `orientationlock`, wake lock, list placement and
`-exact-control-size` remain unavailable. Run `exact check ios app.contract` to find unsupported features.

## Sign in on Android

Configure a public native client in `auth`. Use HTTPS endpoints, set
`userInfoEndpoint` and register a private scheme callback without a query.
Use a browser with [Auth Tab support](https://developer.chrome.com/docs/android/custom-tabs/guide-auth-tab).
Call `exactSignIn()` from a button press. The browser returns the callback
to that activity. The host exchanges the code and reads UserInfo to confirm
the subject. `exactAccount()` updates after sign-in and sign-out.
If sign-in returns `invalid_userinfo`, check the bearer and the returned
subject. For `userinfo_unavailable`, retry when the service recovers.

To [send the token with a request](#send-the-token-with-a-request), set
`auth.resource` to an HTTPS URL on your API. Use one `Authorization` header
with `Bearer {secret:auth.access_token}`, where the name matches `auth.secret`.
Use the same HTTPS origin in both URLs. Write international domain names
in Punycode and IP addresses in canonical form, such as `[2001:db8::1]`.
Android refuses redirects and checks the host and port after any development
URL rewrite. A source with this header skips launch preloading. Give an
event stream a separate source without a secret header, even when it reads
the same URL.

Wait for `exactAccount()` to return `account.state == "signed-in"` before
starting a protected resource, as in the
[profile example](../../@main/android/hybrid/tests/fixtures/account/app.contract).
To stay signed in, configure the provider to issue a refresh token. Some
providers require `offline_access` in `scopes`. With a bearer header and a
refresh token, Android seals the subject and refresh token with an Android
Keystore key and keeps them outside backups. The access token stays in
memory. After activity or process recreation, `exactAccount()` restores the
subject and the first protected request gets a new access token.

Requests waiting for an expired token share one refresh. Android checks
UserInfo again and keeps any replacement refresh token. On a 401, Android
retries a GET or HEAD once if it gets a new access token. Otherwise the
app receives the original 401 response and its body. Android never replays
a write. If the token endpoint returns `invalid_grant`, Android signs the
person out unless another activity has already saved a replacement
refresh token for the same account. In that case, the next request uses
the replacement.
Without a refresh token, sign in again after expiry or activity recreation.

Sign out before switching accounts. `exactSignOut()` clears the local
identity and tokens. A `send` already on the wire can still finish after
sign-out. The browser may still have a provider session. Android has no
account collections.

```json app.json
{
  "name": "Books",
  "app": { "id": "com.example.books", "name": "Books" },
  "auth": {
    "kind": "oauth2-pkce",
    "issuer": "https://id.example.com",
    "authorizationEndpoint": "https://id.example.com/oauth/authorize",
    "tokenEndpoint": "https://id.example.com/oauth/token",
    "userInfoEndpoint": "https://id.example.com/userinfo",
    "clientId": "books-android",
    "resource": "https://api.example.com/books",
    "scopes": ["openid", "profile"],
    "callback": "com.example.books:/oauth",
    "secret": "auth.access_token"
  }
}
```

A [declared stream](../../@main/web/DATA.md#follow-a-declared-stream) can follow
the signed-in account. Pass `account.subject` to its source and start its gate
with the state of the account. Read both from one `exactAccount()` that has no
`when`:

```text
type Account = { subject: string, state: string }
source messages(reader: string) -> string:
  url "https://api.example.com/readers/{reader}/messages"

component App:
  resource account = exactAccount() as shape Account
  resource message = messages(account.subject) when account.state == "signed-in" as shape string else empty()
  state log = ""
  action record:
    log = log + message
  view:
    text log
```

The connection opens after sign-in. Signing out closes it, and another account
opens its own. A record that arrives late from the first account is dropped.
Your app's own state stays, so clear a log like this one when the subject changes.
The request carries no token, so the server cannot tell who sent it. Stream
only what anyone with the address may read.

## Try sign-in on macOS

Start with `apps/notes/release`. Its `host.macos` block sets the minimum system version and window size. The app uses the same account partition, callback and provider as on iOS. Configure [UserInfo or identity fields](#what-the-token-endpoint-returns) for both sign-in and refresh.

Run `exact check macos` in the app directory. Use plain fields with one `input` handler and a virtualized list. To [open another window](windows.md#share-an-account-between-windows) over the same account, use `openWindow` in a button action or an internal link with `target="_blank"`. The checker refuses document windows and features the account archive cannot serve, including images, gestures, dialogs and bundled bytecode. Leave out native stores and `delivery.json`. Use `app.ts` only with a single-window development [account actor](#keep-records-per-account).

Run one copy of the app. A second process launched with `open -n` shares the login and the account directory. Each account has a single writer. If the first copy has the collection open, the second cannot open it. Quit the first copy before reopening the app.

`exact dev macos --once` builds the app. Launching an ad hoc build shows **Sign-in unavailable** before any sheet opens. To try the actor, build with `exact build macos --unsigned`, embed the matching profile in `Contents/embedded.provisionprofile` and sign externally with the application identifier and private group described below. For a release without the actor, run `exact build macos --release --profile direct --sign-identity "$IDENTITY" --provisioning-profile Notes.provisionprofile`. Exact embeds the matching Mac profile in `Contents/embedded.provisionprofile` and signs the app with its authorized `com.apple.application-identifier`. If you sign externally, start with `exact build macos --release --unsigned`. Leave `keychain-access-groups` absent or specify only that identifier. See [Apple’s Keychain access groups](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps) and [macOS keychains](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains).

We tested Notes against the loopback provider with stand-ins for the system sheet and Keychain. Sign-in remains **unverified for distribution**. Before shipping, test a hardened, notarized Developer ID build on a second Mac.

- Check a clean signed-out launch for an account directory and Keychain writes. The shared store currently writes a one-byte `lease.mark` to distinguish a locked Keychain from a storage error. It holds no credentials. The zero-item launch check is still open. Verify that the signature satisfies `anchor apple generic` and the embedded profile authorizes the app identifier. Check this device’s data protection Keychain after first unlock, the app’s private group, refusal without access, and no login Keychain item or prompt. An update with the same identity must retain access and a differently signed copy must fail.
- Try the system sheet on the requesting window, close it to cancel, then sign in and fetch the profile. Test both loopback and a real HTTPS provider. Relaunch online and offline with a saved note. Offline, show the note without contacting the provider. Force a 401 and check for one refresh, a rotated token pair and one retry.
- Sign out and relaunch. Check that the signed-out marker replaces the token slots, that drafts disappear and that another account cannot see the first account’s rows. Sign back in to recover those rows. Check a second process with `open -n` and scan files and logs for tokens, including after a failed request.
- Recheck the size, launch time and absence of sign-in code in Hello and ordinary Notes on macOS and iOS. In an app with several windows, sign out in one while another waits for a request. Check that both clear, that the request is refused once and that no request uses the old token.

## Sign in on the web

Use the same `exactAccount()`, `exactSignIn()` and `exactSignOut()` operations on a single page or a routed site. Choose one of these two entries for `auth.web`.

### Sign in from a static site

Register a public browser client with the provider. For a site at
`https://app.example.org`, register the exact redirect URI
`https://app.example.org/exact-oauth.html`. Keep the native callback and
the provider settings in `auth`. Set `auth.userInfoEndpoint` and add this
`web` entry beside it.

```json
"web": {
  "kind": "oauth2-pkce",
  "clientId": "books-browser",
  "origin": "https://api.example.org"
}
```

Set `origin` to the API origin that should receive the bearer token.
Use absolute URLs there for private Contract sources. Omit the
`Authorization` header. The worker adds it for signed-in requests.
Keep the client public. Never put a client secret in the site.

- The provider must accept authorization code grants with S256 PKCE from
  this browser client. Allow the site's origin through CORS at the token,
  UserInfo and API endpoints, including preflights for `Authorization`.
  UserInfo must accept **the API's access token** and return its owner's
  `sub`. If a resource-specific token fails there, check its audience
  and scopes with the provider.
- Publish at the origin root over HTTPS. Serve `/exact-oauth-worker.js`
  as JavaScript and `/exact-oauth.html` as its own document. Preserve
  the callback query and exclude it from logs. Start sign-in on a press.
  Allow popups and keep the popup in the same browsing context group.
- A dedicated worker holds the access token in memory for that document.
  Moving between routes in the same document keeps the login. A reload,
  a new tab or an expired token needs a fresh sign-in. Sign-out clears
  this tab. The provider can still have a browser session. For a login
  that survives reloads, use a cookie session.

### Request two resources from one issuer

For a second public client, set `auth.resource` for the first one and add
`additionalClients` inside `auth.web`. Give each API a distinct origin.
Both clients must register the same browser callback.

```json
"web": {
  "kind": "oauth2-pkce",
  "clientId": "books-browser",
  "origin": "https://api.example.org",
  "additionalClients": [
    {
      "clientId": "editor-browser",
      "resource": "https://editor.example.org/edits",
      "origin": "https://editor.example.org"
    }
  ]
}
```

One press starts the authorizations in order in the same popup. The
provider must return the same UserInfo `sub` for each client. A provider
that assigns different subject identifiers per client cannot use this
flow. If sign-in fails, read the [sign-in reply](#sign-in-and-out).
Its `message` distinguishes a failed UserInfo request, a missing or
empty `sub` and different subjects. Try the same account in both prompts
before checking the provider's subject settings.

The worker publishes a login only after every exchange succeeds. Each
origin receives only its own token. Sign-out or the first token expiry
ends the whole login, even on an idle page. Exact clears private replies
and closes access to [account files](../../@main/web/DATA.md#trusted-browser-sources).
Signing back in to the same account reopens those files.

### Use an account server

The account server keeps the tokens and the browser holds only an
`HttpOnly` session cookie. Add this `web` entry to the `auth` block.

```json
"web": {
  "kind": "cookie-session",
  "session": "/auth/session",
  "signIn": "/auth/sign-in",
  "signOut": "/auth/sign-out"
}
```

Each path starts with a single `/`. Omit fragments and percent escapes.
By default the server shares the page’s origin. A static site can set
`"origin": "https://api.example.org"` inside `auth.web` and publish
the page at `https://app.example.org`. Use absolute URLs on that API
origin for sources that need the session. Other origins receive neither
the login generation nor credentials on declared requests.

For a separate origin, use a same-site, HTTPS account server. Check the
request’s `Origin` against the exact site origin before serving the request.
Allow only that origin in `Access-Control-Allow-Origin`, set
`Access-Control-Allow-Credentials: true` and expose `Exact-Login` with
`Access-Control-Expose-Headers`. Handle OPTIONS preflights for the methods
and headers you use, including `Exact-Login`, `X-Exact-Account` and
`Content-Type`. Keep the session cookie host-only. See the
[CORS guide](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS).
Cross-site cookie restrictions can prevent sign-in across unrelated sites.

- The page sends a `GET` to `session`. The server returns JSON with the string fields `state`, `subject` and `error`. Only `"signed-in"` counts as signed in.
- `exactSignIn()` and `exactSignOut()` post to `signIn` and `signOut` with an `X-Exact-Account` header (`"exactSignIn"` or `"exactSignOut"`). The server returns JSON in the `AuthOutcome` shape. If sign-in returns `ok` true and a `location` string, the page opens that URL only if it belongs to the account origin or the issuer’s.

Keep private APIs behind the account server. The server checks the session and adds the bearer token when it calls the API. [Calling an API after web sign-in](../../@main/web/DATA.md#calling-an-api-after-web-sign-in) shows such a source.

Declare an account operation such as `exactAccount()` in Contract to enable the cookie session. Configuring `auth.web` alone leaves API requests anonymous.

All visits in one live document share an account. Direct entry waits for confirmation before starting API reads. The publisher refuses snapshots, embedding, fragments, `keep`, `event_streams` and a source that declares the reserved `Exact-Login` header. If it refuses split regions, [set `web_routes.client_shell` to `true`](../../@main/web/REFERENCE.md#loading-client-routes). Routed account pages also refuse `persist` and [`restore`](data.md#keep-a-value-with-its-window), so use an ordinary state there.

The same [cookie session protocol](../../@main/contract/reference/APP-JSON.md#web-cookie-sessions) applies with and without routes. Update existing backends before publishing.

1. Mint a fresh generation at every login, even for the same subject. Encode at least 128 random bits as unpadded base64url. Keep it on token refresh and use `none` when signed out.
2. Return the generation in `Exact-Login` with `Cache-Control: no-store` on the session GET. Without either header the page reports `error`, names the header in the console and sends no API request.
3. Before handling any API request on the account origin or either account POST, compare `Exact-Login` with the cookie's login. On mismatch or a missing or malformed header, do nothing and return an empty `409` with `Exact-Login: changed` and `Cache-Control: no-store`.
4. Confirm every accepted response with the generation from the incoming cookie, including ordinary application conflicts. Never log it.

The page checks this header before displaying a reply. A change in this tab or another clears private answers and drafts and cancels outstanding work. Queued writes fail with `login-changed`. Web Locks and BroadcastChannel coordinate the tabs. A tab that opens under the same login leaves other tabs' drafts and answers in place. If a provider callback replaces the cookie directly, a tab may still show the previous account's local files until its next request or a peer's announcement.

### Continue sign-out at the provider

Signing out of the app can leave the browser signed in at the identity provider.
To continue there, the account server can add `"location": "/logout"` to a
successful `signOut` reply. Use a URL on the **account origin**, even if the
issuer is elsewhere. Exact resolves relative URLs from the root of that
origin. Use HTTPS or loopback HTTP and omit URL credentials.

The initiating tab checks `session` for `Exact-Login: none` and
`{"state":"signed-out","subject":"","error":""}`. It updates the page and
notifies the other tabs before opening the URL without a referrer. Other tabs
stay in the app. The tab discards the destination on every account change
it observes, on a failed or superseded check and on `pagehide`. Local sign-out
is complete even if the server omits `location`, the client ignores it or
the provider never returns. Development builds explain why a sign-out URL
was rejected.

A provider callback in another tab can set a new login cookie before its
returning document runs. If the session server already sent its signed-out
answer, the initiating tab cannot see the new login in that reply and may
still visit `/logout`. **Your server must refuse stale visits.** If a login
session is live, return the browser to the app without signing out of the
provider.

If the sign-out POST returns a `location`, it must create a short-lived,
single-use continuation bound to this browser and to the signed-out state
that POST produced. You can use a separate `HttpOnly`, `Secure` cookie.
Invalidate the continuation on a new login. Require and consume it at
`/logout` so a link alone cannot force a provider logout.
Choose the provider endpoint and the registered return URL
on the server. Keep tokens, the subject, the login generation and other
secrets out of URLs. Never send an ID token hint to the app page. See
[OpenID Connect RP-Initiated Logout](https://openid.net/specs/openid-connect-rpinitiated-1_0.html#RPLogout).

## Standard sign-in packages

Built-in sign-in needs no [standard package](../../@main/modules/PACKAGES.md).

- On the web, `@exact/auth-session` opens a sign-in page in a popup. Native hosts refuse the package.
- On the web, [`@exact/sign-in`](../../@main/modules/PACKAGES.md#exactsign-in) passes each configured client ID to the corresponding provider. Load the provider's browser SDK before calling `signInWithApple` or `signInWithGoogle`. On iOS and macOS, standalone apps without collections can call `signInWithApple` and `getAppleCredentialState`. Set `apple.clientId` to the signed app’s bundle identifier and sign with a profile that allows Sign in with Apple. The mutation holds the credential until you clear it. On Android 14 and later, `signInWithGoogle` uses the system’s Credential Manager. To support Android 10 through 13 too, set `"google.androidLegacy": "play-services"` under `config["@exact/sign-in"]` and rebuild the app. On iOS and macOS, add `google.iosClientId` alongside `google.serverClientId` for the system sign-in sheet. Verify the iOS client ID as the token audience.
- Every host refuses `@exact/oauth` (`manifest-grant-scope-owed`).
- On iOS, Android and macOS, [`@exact/local-auth`](../../@main/modules/PACKAGES.md#exactlocal-auth) asks for biometry or the device passcode. It shows that someone can unlock the device. It does not sign them in.
