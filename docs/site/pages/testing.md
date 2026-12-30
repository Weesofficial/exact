# Test and verify an app

Exact checks an app without a device or a browser. `exact test` runs the tests you write, `exact verify` walks the app's screens and requests on its own, and `contract verify` checks the properties you state across many generated runs. Assertions and previews, in `app.contract` itself, check one function or component at a time.

## Write a test

Put tests in `app.test.contract`, next to `app.contract`. Each `test` block starts a fresh session with empty storage at the app's launch URL. Its steps are indented two spaces under its name.

This counter keeps its count when the app reloads.

```contract
component Counter:
  state count = 1 persist
  action increment:
    count = count + 1
  action reset:
    count = 1
  view:
    column:
      text(`${count}`, testId="count")
      button("Add one", press=increment, testId="increment")
      button("Reset", press=reset, disabled=count == 1, testId="reset")
```

Its tests press the buttons and read the result.

```contract-test
test "Add one raises the count":
  expect text "count" == "1"
  expect disabled "reset"
  expect name "increment" == "Add one"
  tap "increment"
  expect no requests
  expect text "count" == "2"
  expect enabled "reset"

test "The count survives a reload":
  tap "increment"
  tap "increment"
  reload
  expect text "count" == "3"
```

Tests can also stand in `app.contract`, below the components. Run them with `exact test app.contract`.

A step finds a node by its `testId`. Give each control and each value you check its own test ID.

## Steps

Put `prefer` lines first to set preferences before the app opens, or between steps to change them while it runs. A reload keeps the latest preferences and viewport.

A page needs to mount before it can receive reserved regions. The headless runner applies `prefer reserved-regions.owner` just after opening the app or at the step where you set it. Replace `owner` with the test ID on the page that carries `navigationKey`. Use a Contract identifier or several separated by dots, such as `right-pane2` or `book.page_2`. Each part starts with an ASCII letter or underscore. Digits can follow, and a hyphen must precede a letter. Avoid reserved words. On `reload`, the runner restores samples for pages that mount again and drops the rest.

Each step replaces that page’s whole list. Separate regions with commas. Give each a unique positive integer ID, `division` or `occlusion`, `active` or `inactive`, then x, y, width and height in page points. Origins can be negative. Optional margins follow in top, right, bottom, left order and default to zero. Use `empty` for a measured list with no regions and `absent` for no reading.

| Step | What it does |
| --- | --- |
| `stored secret "auth.token" "abc"` | Seeds a declared secret before launch. Use a made-up value. |
| `expect stored secret "auth.token" none` | Checks that the secret is absent. |
| `fail secret "totp.entries" as unavailable` | Fails the next `exact:secrets` operation on that name and keeps its value. The test fails when no operation uses it. |
| `at "/notes/1"`, `before data` | Sets the launch URL or skips the wait for initial data. Put these lines at the start of the test. |
| `prefer prefers-reduced-motion reduce` | Requests reduced motion. Use `no-preference` to clear the setting. |
| `prefer prefers-color-scheme dark` | Sets the color scheme to `dark` or `light`. |
| `prefer pointer coarse` | Gives `exactViewport()` the readings of a touch screen: `pointer` and `anyPointer` are `coarse`, `hover` and `anyHover` are `none`. The default is `fine`. |
| `prefer root-font-size "24px"` | Sets the size of `1rem`. Quote a positive number with or without `px`. |
| `prefer visibility-state hidden` | Hides the page and clears its focus. Use `visible` to show it and restore focus. |
| `prefer safe-area "47 0 34 0"` | Sets the top, right, bottom and left insets in logical points. Use four nonnegative numbers. |
| `prefer hinge "390 24"` | Sets the hinge start and gap along the long axis, measured from the left or top in points. Leave room for both panes. Rotation turns the hinge with the safe edges. |
| `prefer reserved-regions.owner "2 occlusion inactive 867 0 84 124"` | Sets the reserved regions of the mounted page with `testId="owner"` after it opens. Replace `inactive` with `active` to test how a control responds to `exactGeometry` without changing the fold. |
| `fold 130` | Splits the long axis into adjacent halves by default. Use `fold 0` or `fold 180` for one pane. Set the display size separately with `size` or `resize`. Run `contract vocab exactViewport` for a complete layout test. |
| `rotate landscapeLeft` | Turns the viewport and its safe area to `landscapeLeft`, `landscapeRight`, `portrait` or `portraitUpsideDown`. Without a host it also sets the [`orientationType` and `orientationAngle`](../../@main/modules/BUILTINS.md#viewport-fields) of a phone: `landscapeLeft` gives `landscape-primary` and 90. |
| `tap "id"` | Presses the node. Without a `press` handler, a tap toggles a checkbox or switch or selects a radio. A disabled control fails the step, and so does one with `aria-disabled` or inside an element that has it, although [a person can press it](accessibility.md#aria-disabled-does-not-stop-a-press). |
| `tap "pad" drag 90 40 from 100 100 release 200 140` | In a hostless test, sends one `pointermove` at (190, 140) and `pointerup` at (200, 140). Both `from` and `release` count from the target’s top left. Omit `release` to lift at the move endpoint. |
| `tap "id" drag 0 -80` | Drags one finger 80 points up. Without a host it runs the pointer actions of the node and the elements around it, or scrolls a `scroll`, a `list` or a box by its `overflow`. A diagonal drag moves each axis that scrolls and stops each at its end. The step needs a host if a finger in the middle of the box would do more, as with `refresh`, `pan` or `scroll-snap-type`, or would not scroll it, as with `overflow="hidden"`, `touch-action` or an element that covers it. |
| `tap "qty" action "Reset quantity"` | Runs an action that the element [offers to a screen reader](accessibility.md#offer-a-buttons-press-on-another-element), by the name that it speaks. The focus stays where it was. In a running app, use `exact press ios "qty" --action "Reset quantity"`, or `exact press android` with [a development build](platforms/android.md#press-by-testid). |
| `type "id" "text"` | Sets a field's text or gives a control a value. Add `expect refusal` to check that the app rejects the edit. |
| `pick "photo" "photo.jpg"` | Selects a nonempty JPEG or PNG for a file input. Give a path under the test file's directory. |
| `pick "album" "cover.png" "photo.jpg"` | Selects files in the order given. The input must have `multiple=true`. |
| `pick "photo" cancel` | Cancels the picker and keeps the previous selection. |
| `pick "photo" error` | Fails the copy of the chosen files. The input's `error` action gets `"copy-failed"` once, and `input`, `change` and `cancel` stay silent. |
| `back` | Goes Back, as the platform's Back does. |
| `reload` | Reloads the app on the same storage. |
| `defer send saved`, `release send saved` | Keeps replies to the mutation `saved` pending in every component that has one, then delivers them. |
| `defer call "search"`, `release call "search"` | Keeps replies to the source or package operation `search` pending, then [delivers them](#check-the-screen-while-a-read-is-pending). |
| `defer fetch "url" method GET`, `release fetch "url" method GET` | [Keeps replies to matching requests pending](#deliver-an-old-reply-late), then delivers them. |
| `clock data`, `clock settle`, `clock +5000` | Lands replies, ends transitions, or moves virtual time forward in milliseconds. `clock data` runs no timers. `clock settle` also runs the ones that are due now. |
| `expect text "id" == "…"` | Checks the text the node shows. |
| `expect name "increment" == "Add one"` | Checks a control's full accessible name by test ID. Both strings must be nonblank. |
| `expect focused "search"` | Checks that the node with this test ID has keyboard focus. |
| `expect tree has "id"`, `expect tree missing "id"` | Checks that the node is or is not on screen. |
| `expect state count == 2` | Checks a state, derive or resource. `>=` and `<=` also work. |
| `expect disabled "id"`, `expect enabled "id"` | Checks a control's `disabled`. |
| `expect sound has "assets/kick.wav" at 0 gain 0.8`, `expect sound missing "assets/kick.wav"` | Checks that the app played or scheduled a declared sound, or did not. [More clauses](../../@main/contract/reference/docs/contract-grammar.md#check-a-sound) read its end, rate and pan. Only a hostless test runs this step. |
| `answer events "message" with [at 100 {"text":"Hi"}]` | Supplies [events on a subscription](#answer-a-stream) at offsets in milliseconds. |
| `answer socket "wss://feed.example.com/" with [at 0 "Hi"]` | [Plays the server](#answer-a-websocket-from-typescript) of a `WebSocket` that `app.ts` opens. |
| `expect fetch "https://api.example.com/" times == 1` | Counts requests with this URL prefix since the test began, including across reloads. Add `method GET` before `times` to count only GETs. |
| `expect fetch "https://notes.example/" method PATCH has header "Content-Type"` | Checks the last matching request for that header name, ignoring case. Omit `method PATCH` to include every method. |
| `expect request GET "https://api.example.com/meal"` | Requires a batch of exactly one request. Match its method and full URL, then its JSON body if present. |
| `expect request PUT "https://uploads.example.com/part" file "photo.jpg" bytes 0 1024` | Requires a batch of exactly one request, whose body is these bytes of a file under the test file's directory. The second number is exclusive. Leave out `bytes` to compare the whole file. |
| `expect no requests` | Checks that the latest batch is empty. |
| `fail fetch "url" times 1` | Fails the next matching request, as a lost connection does. |

In a hostless test, type `"true"`, `"on"` or `"1"` to turn a checkbox or switch on, and `"false"`, `"off"` or `"0"` to turn it off. These values ignore case and surrounding whitespace.

A radio takes its own `value`, or `"on"` if it has none. A `select` takes the value of an enabled option. If the option has no `value`, use its text with leading and trailing ASCII whitespace removed and internal runs collapsed to one space. On a `select multiple`, the value adds that option to the chosen ones or removes it. A range clamps a finite number to its bounds and snaps to its step unless `step="any"`.

For these controls and for a date or time input, a new value runs `input`, then `change` if the control and chosen option remain available. Repeating the value shown by `checked` or `value` runs neither action. For example, on a range with `min=0` and `step=5`, typing `"42"` when the value is already `40` does nothing. Neither does typing the date that a date input shows. An unbound control reports every edit.

`exact record` names the actions in the order they ran, such as `handler preview at app.contract:4:3 then save at app.contract:6:3`. If neither ran, it shows `handler absent`. If the control cannot take the value, it also shows the reason, such as `edit refused: a range takes a finite number; no action ran`.

For each photo, `pick` supplies a file handle, name, media type and byte count. [Sending the file](typescript.md#send-an-app-file) from `app.ts` with `exactBodyFrom` sends the photo's bytes to the test's `answer fetch`, until the app reloads. Decoding the photo requires a host.

```contract-test
test "Upload the first kilobyte":
  answer fetch "https://uploads.example.com/" with 200 header "ETag" "one" ""
  pick "photo" "photo.jpg"
  expect request PUT "https://uploads.example.com/part" file "photo.jpg" bytes 0 1024
  expect state tag == "one"
```

The [authored test reference](../../@main/contract/reference/docs/contract-grammar.md#authored-tests) lists every step and which commands run it. `exact test` names the step when it cannot run one without a host.

## Press Save while a send is pending

If a button uses `disabled=pending(saved)`, a local function can finish
before the test gets to the second tap. Put `defer send saved` before the
first tap. In `send saved = save()`, `saved` names the mutation and `save`
names the function. `defer send` takes the mutation, and `expect sent` takes
the function, source or package operation. The function runs as usual. The mutation can belong to
any component. If the app uses that component several times, or two
components have a mutation with that name, all of them wait.

```contract-test
test "a second press while sending sends nothing":
  defer send saved
  tap "save"
  clock settle
  expect disabled "save"
  tap "save" expect refusal
  expect sent save times == 1
  release send saved
  expect enabled "save"
```

In hostless `exact test` and `exact verify`, the mutation stays pending
and its `then` action waits. `clock settle` lets other work finish.
`exact test --json` lists the held reply counts by line and slot in
`held_sends`. Release delivers each live reply in the order it became
ready. A reload clears the deferral and discards its replies.

## Check the screen while a read is pending

A search shows a skeleton until its results arrive. In a test the reply
lands at once. To see the skeleton, hold the reply of the function that
the resource calls with `defer call` and its name.

```contract
type Results = { rows: string[] }

component App:
  state query = ""
  resource found = search(query) as shape Results else empty(rows=[])
  view:
    column:
      input(testId="query", bind=query, aria-label="Search")
      if pending(found):
        text "Loading" testId="search-skeleton"
      for row in found.rows key=row:
        text row
```

```contract-test
test "A search shows its skeleton":
  answer source "search" with {"rows": []}
  defer call "search"
  type "query" "bread"
  clock settle
  expect tree has "search-skeleton"
  release call "search"
  expect tree missing "search-skeleton"
```

- `defer call` takes the exported name of a function in `app.ts` or of a package operation that `app.contract` calls. It holds the reply of the function itself, of `answer source`, `answer call` and `fail call`. The app still makes the call, and `expect sent` counts it.
- A held reply stays as it was when it became ready. A later `answer source` changes only later calls.
- `release call` delivers the replies in the order they became ready. A reply that a newer read replaced is dropped, as in the running app. Add `times 1` to deliver only the oldest and keep holding the rest.
- To hold one mutation when several use the same source, use [`defer send`](#press-save-while-a-send-is-pending). A reply that both match waits for both releases.
- To hold a call made at launch, start the test with `before data` and put `defer call` before the first input.
- A deferral that holds no reply fails the test at its line. A reload drops the deferral and its replies. A call that `app.ts` makes to a package isn't held.
- These steps run in `exact test`, `exact verify` and `exact test web`.

## Answer a source or module

In `exact test`, use the source or operation's exported name, even when
the app imports it under an alias. Put the answer before the first
action that needs it. It stays in effect until the test replaces it.

```contract-test
test "Look up a label":
  answer source "load" with "Ready"
  answer call "normalize" with "BAR"
  expect text "label" == "Ready"
  tap "run"
  expect text "result" == "BAR"
  expect no failures
```

These steps answer one-shot calls that Contract or `app.ts` makes. In an
app with a [collection](data.md#keep-records-in-a-collection), run the test
without `--target` or with `--target web`: no other platform can call a
package there. The reply must fit the declared type. Use `null` for a
command with no result. To fail a call once, use
`fail call "normalize" as unavailable times 1`.
To test an app that branches on a failure’s `code`, use
`fail call "pay" as error "card_declined" times 1` with 1 to 64 printable
ASCII characters and no spaces in the code (`reason` stays empty).

For local notifications and the number on the app's icon, set
`prefer permission.notifications granted` or
`prefer permission.notifications denied`. Inside a test, the preference
applies to that test. Above the first test, it sets the default for the
file. The test never shows a system prompt.

With the `denied` preference, `scheduleLocal` and `setAppBadge` fail
with `PermissionDenied`, and `clearAppBadge` still succeeds.

An app that hears [`notificationshow`](../../@main/modules/PACKAGES.md#hear-that-a-reminder-appeared)
hears each granted reminder at once, or when `clock` reaches its `at`. After
`prefer visibility-state hidden` the reminder appears unheard.

### Test a local view

Put `views.test.json` beside `modules/sensor/module.contract`. Use the view's
declared name even if the app imports it under an alias. For a view with
`prop label: string` and `event activated(value: bool)`, this fixture maps
a tap to `activated(true)`.

```json
{
  "test-sensor": {
    "name": "label",
    "tap": {"event": "activated", "args": [true]}
  }
}
```

With `test-sensor(label="Open", activated=setActive, testId="open")`,
the test reads the mounted label and calls that instance's handler.

```contract-test
test "Open the control":
  expect name "open" == "Open"
  tap "open"
  expect state active == true
```

Use the test ID to choose an instance. A tap also accepts a unique
accessible name when no test ID matches. An explicit `aria-label` takes
precedence over the fixture's `name`, which reads a `string` or
`option<string>` prop. A missing value supplies no name.

If the view binds `press`, that action runs on a tap. Otherwise, bind the
event named by `tap` to a typed action. A raw `message` listener can
receive other messages on the same view.

For a touch drag, supply `down`, `move` and `up` together. Each takes the
same form as `tap`. Use `"args": []` for an event with no payload. For a
point, use `"args": [{"x":"$x","y":"$y"}]`. A step such as
`tap "open" drag 0 -80 from 5 10 press 1500 over 25 hold 100` sends
`down` at (5, 10), `move` at (5, −70) after 1,525 ms and `up` there
100 ms later. Coordinates are relative to the view.

Hostless `exact test` and the authored tests in `exact verify` check the
event arguments against the handler. Use a regular file of at most 64 KiB
without symlinks in the module path. Omit it to leave the view without
simulated gestures. Run the app on the target host to check its gesture
recognizer and accessible name.

### Send an event from a view

Some events follow no gesture. A handwriting pad reports each stroke, and
its recognizer answers later. Use `emit` to send such an event as the view,
with no value or one. An event that declares several values cannot be sent.
It needs no `views.test.json`.

```text
type Reading = { request: number, text: string }
module:
  view handwriting-pad:
    prop request: number
    event strokes(count: number)
    event recognized(result: Reading)
```

The app gives each letter a new `request`. The pad returns it with the match,
and the app ignores a match for another request:

```text
action recognize(result: Reading):
  if result.request == request:
    answer = result.text
    answers = answers + 1
```

To test a late match, keep it with `defer emit` and deliver it with
`release emit`:

```contract-test
test "a late match for an earlier letter stays hidden":
  emit "pad" strokes with 2
  expect text "count" == "2"
  defer emit "pad" recognized with {"request": 1, "text": "A"} as first
  tap "b"
  tap "a"
  release emit first
  expect tree missing "answer"
  emit "pad" recognized with {"request": 3, "text": "A"}
  expect text "answer" == "A"
  expect state answers == 1
```

The event goes through the attribute that binds it, such as
`recognized=recognize`. If the app loses that binding, or if the event's name
or payload does not match the module, `exact test` names the line and runs no
test.

In a [`burst`](../../@main/contract/reference/docs/contract-grammar.md#input-time-and-device-steps),
`emit` reaches the app between two other inputs, before any reply.

An event belongs to the view that was mounted at the `defer emit` step. If the
app has removed that view, a device drops the event, and so does the test. Say
that you expect it:

```contract-test
test "a match for a closed pad is dropped":
  defer emit "pad" recognized with {"request": 1, "text": "A"} as first
  tap "toggle"
  tap "toggle"
  release emit first expect refusal
  expect tree missing "answer"
```

Here `toggle` closes the pad and opens it again. The
[whole example](../../@main/session/tests/fixtures/handwriting/app.contract)
also runs in `exact verify`. Neither command runs the recognizer. Test that on
the device.

A `disabled` or `inert` view also drops its events. A view on a page that another
page covers still sends them, in the test and on a device.

### Test an account collection

For an app with `partition account keep-sealed`, set the account before
the first data reply. This example uses the release Notes app.

```contract-test
test "Show the signed-in controls":
  at "/"
  answer call "exactAccount" with { "state": "signed-in", "subject": "fixture", "error": "" }
  expect tree has "sign-out"
  expect tree missing "sign-in"
```

The same test runs in `exact test` and hostless `exact verify`. Each case
has one isolated partition. Reloading in the case keeps its rows and its
`persist` values. A sign-out keeps them too, so use
separate cases for different identities. The fixture controls the
account answer only. It does not contact a provider, switch stores or
supply a bearer token.

To test a source that reads a secret in a header, put `stored secret`
before `open` or the first interaction. Use a made-up value of at most
64 KiB. Each hostless case has its own in-memory store. A reload keeps
changes to that store. This test uses the same Notes app.

```contract-test
test "Sign out after loading the profile":
  stored secret "auth.access_token" "abc"
  answer fetch "http://127.0.0.1:8787/api/me" with 200 {"subject":"fixture"}
  open "/"
  expect fetch "http://127.0.0.1:8787/api/me" has header "Authorization"
  expect request GET "http://127.0.0.1:8787/api/me"
  tap "sign-out"
  expect stored secret "auth.access_token" none
```

Use the name in `app.json`’s `auth.secret` or one declared with
`secret.keep`. In `app.ts`, that takes [grants in one plain literal](typescript.md#what-a-function-can-use).
Seeding `auth.secret` makes `exactAccount` return
`signed-in` with subject `fixture`. Otherwise it returns `signed-out`.
By default `exactSignIn` returns cancelled and `exactSignOut` removes
the account secret.

After each reply to `exactSignIn` or `exactSignOut` the app asks
`exactAccount` again, so the test sees the new account without a
`reload`. To test a sign-in, answer it. The account is then `signed-in`
with subject `fixture`, and an `auth.secret` that the test did not seed
holds a made-up value. While `defer send` or `defer call` holds the
reply, the account stays as it was:

```contract-test
test "Sign in and out":
  answer call "exactSignIn" with { "ok": true, "code": "signed_in", "message": "", "retryable": false }
  tap "sign-in"
  expect tree has "sign-out"
  tap "sign-out"
  expect tree has "sign-in"
```

An `answer call` for `exactAccount` takes precedence and stays in force,
so give the next one before the tap that changes the account.

Without the secret, the app sends nothing and its `failed` view appears.
`expect no failures` accepts this refusal.

The request stays local. A mismatch shows `Authorization <secret auth.access_token>`
and omits the value. Run `exact check app.test.contract` to check the
names. Use `exact test` without a browser or device for both secret steps.

If `exact verify` reports `requests` as unknown and asks for a named
failure view, give each failed call its own visible message and test ID.
In release Notes, add these two guards inside the outer `column`, before
the sign-in button. The verifier can then replay each failure and check
that its message appears.

```text
if failed(account):
  text "Account unavailable" role="status" testId="account-failed"
if failed(signInAttempt):
  text "Sign-in unavailable" role="status" testId="sign-in-failed"
```

To exercise both messages in `exact test`, fail one call in each case.

```contract-test
test "Account fails":
  at "/"
  fail call "exactAccount" as unavailable times 1
  expect tree has "account-failed"

test "Sign-in fails":
  at "/"
  fail call "exactSignIn" as unavailable times 1
  tap "sign-in"
  expect tree has "sign-in-failed"
```

## Set up a test server

Run a disposable test server on loopback. Set `EXACT_TEST_SERVER` to its
origin, such as `http://127.0.0.1:9090`, in the environment of `exact test`.
The `request` step sends JSON directly to that server. It accepts 2xx
responses unless you give an exact status.

```contract-test
test "The server refuses a duplicate":
  request POST "/items" {"title":"Bread"} expect 201
  request POST "/items" {"title":"Bread"} expect 409
  expect no requests
```

To send requests as a fixture user, add a name such as `as shopper`
before `expect`. The name keeps the cookies that the server sets, so a
server that signs people in with a cookie knows the shopper again.

```contract-test
test "A shopper orders tea":
  request POST "/sign-in" {"user":"ada","password":"fixture"} as shopper
  request POST "/orders" {"item":"Tea"} as shopper expect 201
  request POST "/orders" {"item":"Tea"} as guest expect 401
```

Each name has its own cookies. They start empty in each test and stay
through `reload`. A cookie goes back only to the
[path it was set for](https://www.rfc-editor.org/rfc/rfc6265#section-5),
until it expires. Expiry follows real time, which `clock` does not move.
A `Secure` cookie is sent too, because the server is on loopback. A
cookie whose `Domain` is not the server's address is ignored, as a
browser would ignore it. A request without `as` keeps and sends no
cookies. When a request `as` a name gets the wrong status, the failure
lists the names of the cookies it sent, never their values.

For a server that takes a bearer token, set `EXACT_TEST_PERSONAS` to a
JSON object that maps `shopper` to a test token. Each request
`as shopper` then sends that token as well.

Use disposable credentials. The driver follows no redirects and leaves
the server's data in place. Setup requests stay outside the app's
request count and fetch fixtures, and the app never sees their cookies.

## Answer a stream

Use `answer events` with the resource name from `app.json`’s `event_streams` or the resource that reads a stream from a local module or a [standard package](../../@main/modules/PACKAGES.md#send-again-after-a-reconnect). In this chat, the `on_event` action appends `message.text` to the history and `on_end` increments `ends`.

```contract-test
test "Two chat messages":
  answer events "message" with [at 99 {"text":"Hi"}, at 100 {"text":"!"}] close at 101
  clock +99
  expect text "history" == "Hi"
  clock +1
  expect text "history" == "Hi!"
  clock +1
  expect state ends == 1
  expect fetch "https://chat.example/messages" times == 1
```

Each time is a whole number of milliseconds from the start of the subscription. Write times in order. Events at the same time arrive in list order. Use `at 0` for an immediate value. The clock moves only when the test advances it.

End with `close at 101` for a clean close or `error at 101` for a broken connection. Omit the end to stay subscribed. Each value must match the source’s return type. A bad value ends the stream, sets `failed(message)` and keeps the last good value. So does an `on_event` action that refuses its turn, for example because it writes a number that isn’t finite. Both make `expect no failures` fail. An `error at` that the test wrote doesn’t.

Closing the gate or leaving the page discards the remaining events. A fresh subscription starts the list again. An event `at 0` that opens its own stream again would repeat forever, so the test fails after 1,000 starts at one time. A stream without `reconnect` in `app.json` stays closed after it ends. To test recovery, put another `answer events` before the action that refreshes the resource. With `reconnect`, `close at` and `error at` drop the connection instead. The next one opens after 1, 2, 4, 8, 16 and then 30 seconds of test time and plays the list that the test has set by then. Count HTTP subscriptions with `expect fetch`. For a local module or standard package stream named `samples`, use `expect sent samples times == 1`.

A chat app could send earlier messages with a new prompt and still make just one call. In a hostless test, check the prompt against a synthetic value as well as counting subscriptions.

```contract-test
test "Keep the prompt isolated":
  answer events "answer" with [at 0 {"state":"complete","text":"OK"}]
  tap "ask"
  clock settle
  expect text "reply" == "OK"
  expect sent promptStreaming times == 1
  expect sent promptStreaming.0.prompt == "Only this sentence."
```

For a local module or standard package stream, `0` selects the options record of the latest subscription. Follow its fields and list indices as in `expect state`. You can check the call after the stream closes. The check fails if the app has made no subscription since launch or the last `reload`. A mismatch names the path and hides both values.

Resources that read a `latest-value` stream of a local module or standard package with the same arguments [share one call](../../@main/modules/AUTHORING.md#share-one-observation-between-a-list-and-its-count), as they do in the app. Name one of them in `answer events`, and each value reaches all of them in one turn. Here `page` and `all` both ask for every bird, and `detail` watches one bird while the two counts agree.

```contract-test
test "The count follows the list":
  answer events "page" with [at 0 {"rows":["robin","jay"],"count":2}, at 10 {"rows":["robin","jay","wren"],"count":3}]
  answer events "detail" with [at 0 {"rows":["jay"],"count":1}]
  expect text "total" == "2 cards"
  clock +10
  expect text "total" == "3 cards"
  expect sent observeDeck times == 2
```

`expect sent` counts the calls that the provider gets, not the resources that read them. The `2` stands for the shared call and the one of `detail`, so the test fails if `detail` starts again. A resource that joins a running call takes its latest value. If you wrote the only `answer events` for that resource, its list starts when it joins. If the test gives two resources of one call different events, it fails and names both. To answer them differently, give them different arguments.

`exact verify` runs the schedules in your authored tests. Its generated walk leaves out stream events.

## Answer requests

The app’s hostless HTTP requests stay local. Put `answer fetch` above the first test to share a reply across tests. The URL is a prefix.

```contract-test
answer fetch "https://api.example.com/meal" method GET with 200 {"title":"Breakfast"}

test "The meal loads":
  expect text "title" == "Breakfast"
  expect request GET "https://api.example.com/meal"
  expect fetch "https://api.example.com/" times == 1
```

If the app reads its server's address from a setting that `app.json` lists in `env`, start the address in a test with that setting too. It means what it means in the app's [`url` line](contract.md#declare-http-sources), so the test keeps working when the setting changes. An undeclared name is refused.

```contract-test
test "The menu cannot load":
  fail fetch "{env:API_BASE_URL}/menu" times 1
  tap "open-menu"
  expect request GET "{env:API_BASE_URL}/menu"
  expect text "menu-error" == "Could not load the menu"
```

If an answer does not match the type that the app declares, the resource fails. An app that shows one text for every failure then looks as if the connection broke. `exact test` and `exact test web` print a warning at the line that gave the answer. It names the source and the place, such as `Page.rows: list length 11 exceeds the declared maximum 10`. `exact test` also warns when the app refuses the action that a reply runs, for example because it writes a number that isn’t finite. Each line gives the same warning once. If no step gave the answer, as for the result of a function of `app.ts`, the warning has no line and appears once per test file. The test fails only if one of its steps does. An `answer fetch` without a query also answers longer paths, so the answer may be meant for another source.

A reply can hold up to 8 MiB, so a test can load as many rows as the app will have after a year of use. The [evaluation limits](contract.md#evaluation-limits) apply in the test as they do on iOS and Android. If a reply takes a derive or a list past them, the app cannot use the reply and `exact test` prints a warning that names it and its line. The test fails only if one of its steps does. A text whose own expression passes the limit is left empty without a warning, so check the texts too. Write such a test file with a script.

Each launch, reload or user input starts a new batch of HTTP requests. `expect request` and `expect no requests` read and clear that batch, including requests a fixture answered.

While any `answer fetch` rule is active, every one-shot HTTP request needs a matching `answer fetch` or `fail fetch`. A missing reply fails the test and names the method, the URL and the body. To inspect requests without answering them, leave out the replies. Use `pass fetch "prefix"` to clear all rules at that prefix.

Both forms of `expect fetch` match requests from the first launch through reloads. A request matches as soon as the app sends it, even if it gets no answer, fails or is cancelled. Neither check clears the batch. Clearing the batch leaves both checks unchanged.

At the same URL prefix, the rule with `method GET` takes precedence over a `fail fetch` that matches any method. Put this failure test in its own file.

```contract-test
test "A lost connection shows the error":
  before data
  fail fetch "https://api.example.com/meal" times 1
  expect tree has "error"
  expect tree missing "title"
```

To check that opening a note sends no PATCH requests, filter by method. The two GETs for the list and the note can still run.

```contract-test
test "Opening a note sends no edits":
  at "/notes/1"
  expect fetch "https://notes.example/notes/1" method PATCH times == 0
```

To check that Save sent one PATCH with a `Content-Type` header, use both forms together.

```contract-test
test "Save sends a content type":
  at "/notes/1"
  before data
  type "title" "Revised"
  tap "save"
  expect fetch "https://notes.example/notes/1" method PATCH times == 1
  expect fetch "https://notes.example/notes/1" method PATCH has header "Content-Type"
```

If several requests match, `has header` checks the last one the app sent, regardless of reply order. It fails if none matched or if that request lacked the header. You can check for `Authorization` without reading or printing its value.

The [Notes tests](../../@main/apps/notes/app.test.contract) also check the body of each save request with `expect request` and retry after a failed read.

### Answer a picture

A source that [answers an `Image`](contract.md#show-a-picture-that-needs-a-header) takes the path of a picture in the app's `assets` folder as its reply:

```contract-test
answer fetch "https://photos.example.com/api" with 200 "assets/thumb.png"

test "A reply that is no picture":
  answer fetch "https://photos.example.com/api" with 200 "<html>Sign in</html>"
  tap "again"
  expect text "failure" == "error"
```

The file is a PNG, JPEG, GIF or WebP. In a hostless test `src` is that path, and `width` and `height` are the picture's size. In `exact test web` the page receives the file's bytes. Any other body fails the resource, as it does in the app.

### Tell requests to one URL apart

An app can send several requests to one address and say in the body what it wants, such as the parts of a long list. Put `body` and what the request's JSON has to hold before `with`:

```contract-test
answer fetch "https://api.example.com/hauls" with 200 {"count":0}
answer fetch "https://api.example.com/hauls" body {"week":1} with 200 {"count":3}
answer fetch "https://api.example.com/hauls" body {"week":2} with 200 {"count":5}

test "Each week shows its own hauls":
  expect text "hauls" == "3 hauls"
  tap "next-week"
  expect text "hauls" == "5 hauls"
```

Name only the fields that tell the requests apart, at any depth: `body {"args":{"part":2}}` also fits a body with more fields. A list has to be equal. A rule without `body` answers the requests that fit no other rule at the same address. If two bodies fit, the longer one wins.

### Deliver an old reply late

A read that began before a save can answer after it. To check that the old answer does not replace the saved one, hold the read's reply with `defer fetch` and release it after the save. `before data` keeps the replies from launch waiting until the first `clock data`, so the deferral can still catch the first read.

```contract-test
answer fetch "https://notes.example/notes/2" method GET with 200 {"title": "Ideas"}
answer fetch "https://notes.example/notes/2" method PATCH with 200 {"title": "Ideas, sorted"}

test "A late read keeps the saved title":
  before data
  defer fetch "https://notes.example/notes/2" method GET
  tap "save"
  clock data
  expect text "title" == "Ideas, sorted"
  release fetch "https://notes.example/notes/2" method GET
  expect text "title" == "Ideas, sorted"
```

- Without `method GET`, the deferral holds the reply to the PATCH too.
- `release fetch` needs the same prefix and method as its `defer fetch`. It delivers the replies in the order they became ready. Add `times 1` to deliver only the oldest and keep holding the rest.
- A held reply is the one its request matched when it was made. A later `answer fetch` changes only later requests. `expect fetch` counts a held request.
- A deferral that holds no reply fails the test at its line. A reload drops the deferral and its replies.
- `defer fetch` also holds the reply to [a request from `app.ts`](#answer-a-request-from-typescript) or [compiled app code](#answer-a-request-from-compiled-app-code).
- These steps run in `exact test`, `exact verify` and `exact test web`.

### Answer a request from TypeScript

A function in `app.ts` that [imports `fetch` from `exact:http`](typescript.md#what-a-function-can-use) gets its replies from the same `answer fetch` and `fail fetch` steps. `exact test` runs the function and sends nothing to the network, even when no step answers the request.

```ts
import { fetch } from "exact:http";
export const grants = "net.fetch https://api.example.com";

export function saveMeal(title: string): string {
  const response = fetch("https://api.example.com/meals", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ title }),
  });
  if (response.status !== 201) throw new Error(`Status ${response.status}`);
  return JSON.parse(new TextDecoder().decode(new Uint8Array(response.body))).id;
}
```

```contract
component App:
  mutation saved as shape string
  action save:
    send saved = saveMeal("Soup")
  view:
    column:
      button("Save", press=save, testId="save")
      if failed(saved):
        text "Could not save" testId="save-error"
```

```contract-test
test "Save sends the meal":
  answer fetch "https://api.example.com/meals" method POST with 201 {"id":"7"}
  tap "save"
  expect request POST "https://api.example.com/meals" {"title":"Soup"}
  expect state saved == "7"

test "Save shows an error":
  fail fetch "https://api.example.com/meals" times 1
  tap "save"
  expect tree has "save-error"
```

Each request from `app.ts` needs a reply. One without a reply fails the test and names the method and URL, even if the function catches the error. A request to an origin that `grants` leaves out is refused as it is in the app, and `expect fetch` does not count it. To fail a request, leave out the kind or use `timeout` or `refused`. The function reads the status and body itself, so give a bad one with `answer fetch`.

`expect no failures` allows a function to throw when its last reply was a failure or an error status, or when the error contains the message of a request that `fail fetch` failed. If a request fails and a later one succeeds, any other error fails the test. The test can’t tell why the function threw after a failed last reply, so also check the result with `expect state` or `expect tree`.

To test the screen while a request is out, hold its reply with `defer fetch`. The function waits in `fetch` until the test releases the reply.

```contract-test
test "Save finishes when the reply arrives":
  answer fetch "https://api.example.com/meals" method POST with 201 {"id":"7"}
  defer fetch "https://api.example.com/meals" method POST
  tap "save"
  clock settle
  expect fetch "https://api.example.com/meals" method POST times == 1
  expect state saved == none
  release fetch "https://api.example.com/meals" method POST
  expect state saved == "7"
```

- [The rules for a Contract source](#deliver-an-old-reply-late) apply: the reply is the one its request matched, and `times 1` delivers the oldest.
- `app.ts` runs one function at a time, as on a device. While one waits in `fetch`, later calls to `app.ts` wait for it.
- Sending again or removing the component ends the function and discards its held reply.
- `defer fetch` holds a failure from `fail fetch` too.
- To hold the function's result instead of its request, use [`defer send`](#press-save-while-a-send-is-pending) or [`defer call`](#check-the-screen-while-a-read-is-pending).

`exact verify` withholds these replies as it does for a Contract source. The mutation stays pending, and the walk also checks what the app shows when the send fails.

In `exact test`, `app.ts` has no global `fetch`. A test of a function that calls one fails with the import to use instead. A [trusted browser source](../../@main/web/DATA.md#trusted-browser-sources) can call the browser’s `fetch`. To answer its requests, [run the test in a browser](#run-a-file-in-a-browser).

### Answer a request from compiled app code

`exact test` runs the compiled code file beside `app.contract`: `app.rs`, `app.c` or, on a Mac, `app.swift`. An app can have only one of these files. It can also have an `app.ts`, which can call [direct Rust functions](rust.md#call-rust-from-typescript) in `app.rs`. A second run without an edit skips compilation.

`exact test` refuses `app.kt`. Test it on Android or with `exact test web`, which runs the WebAssembly build of `app.rs`, `app.c` or `app.kt` in Chrome. There, [the same steps answer its requests](#answer-the-requests-of-appts-in-a-browser).

In `exact test`:

- HTTP requests that compiled code sends under `net.fetch` grants use the same `answer fetch`, `fail fetch`, `pass fetch`, `defer fetch`, `release fetch`, `expect request`, `expect no requests` and `expect fetch` steps as `app.ts`.
- An unanswered request fails the test and names its method and URL. A request that `grants` in `app.json` does not allow is refused before it leaves the app.
- Unlike ordinary `app.ts`, compiled code can send HTTP from a resource as well as an action, and a call that waits for a held reply does not block the app’s other calls.
- Dropping a call cancels its request. A `reload`, a sign-in or sign-out, and the end of a test close the library, so the next call starts with fresh state. `nav = reset(…)` closes it too, but not in `exact test web`.

### Test a session actor

In `exact test`, the sources that [`dataActor`](typescript.md#share-typescript-state-across-calls) names share one module, as on a device. Each test and each `reload` starts a new one. For the `session` source of that guide, sent by two buttons, this test checks that both callers get the answer to one request.

```contract-test
test "Two callers share a refresh":
  answer fetch "https://api.example.test/session" with 204 ""
  defer fetch "https://api.example.test/session"
  tap "first"
  tap "second"
  expect fetch "https://api.example.test/session" times == 1
  release fetch "https://api.example.test/session"
  expect state first == 204
  expect state second == 204
```

- A request belongs to the actor. It stays out when the call that made it is cancelled, and `release fetch` delivers its reply.
- To test replies in another order, defer each address and release them in the order you want.
- `nav = reset(…)` starts a new module, discards the held replies and fails the calls that wait for it.
- The actor answers other calls while its requests are out. A function outside `dataActor` that waits in `fetch` keeps the actor waiting too.
- `clock +5000` runs the actor’s timers as their time comes. `clock settle` runs only those that are due now. `Date` keeps the real time.
- [`answer socket`](#answer-a-websocket-from-typescript) plays the server of a `WebSocket`.
- `exact test` cannot answer a request from [`exact:fetch`](typescript.md#read-a-reply-as-it-arrives). The call fails even with a matching `answer fetch`, so try that source in a standalone iOS or macOS development app.
- The actor can [keep a secret](typescript.md#keep-a-secret). A `reload` starts a new module and keeps the store, so a test can check that a sign-in outlives the app. `stored secret` seeds a token before launch.
- `expect no failures` allows every caller of a request to fail with it.
- For an [iOS account app](sign-in.md#keep-records-per-account) with `dataActor`, pass `--target ios`, because `exact test` without a target refuses it.

### Answer a WebSocket from TypeScript

`answer socket` plays the server for each `WebSocket` that a session actor opens at an address with this prefix. It accepts the connection and sends each message at its time, in milliseconds after opening. A quoted string is a text message. Anything else is sent as the text of that JSON. In this test, the `latest` source of [the guide](typescript.md#share-typescript-state-across-calls) answers the `Refresh` button:

```contract-test
test "The screen shows the last price":
  answer socket "wss://feed.example.com/" with [at 0 "1.08", at 100 "1.09"] close 1001 at 500
  tap "refresh"
  expect sent "wss://feed.example.com/" times == 1
  expect sent "wss://feed.example.com/" == {"watch":"EUR"}
  clock +100
  tap "refresh"
  expect text "price" == "1.09"
```

- `close CODE at MS` ends the connection with that code, or 1000 without one. `error at MS` drops it, so the app gets `error` and then `close` with code 1006. Leave both out to keep the socket open.
- `expect sent "<prefix>" times == N` counts the messages that the app sent since the test began. `expect sent "<prefix>" == …` compares the last one, as text or as JSON.
- Each new socket starts the schedule again. A new `answer socket` for the same prefix during the test also gives the sockets that are already open the new schedule, counted from that step.
- A test that opens a socket without a matching `answer socket` fails and names the address.

### Pass a reply to TypeScript

Declare the HTTP source in `app.contract` and pass the decoded value to a function in `app.ts`. Use this for reads. Only the sources that [`dataActor`](typescript.md#share-typescript-state-across-calls) names can answer a resource through `exact:http`.

```contract
type Item = { title: string }

source loadItem() -> Item:
  url "https://fixture.invalid/item"

component App:
  resource item = loadItem() as shape Item else empty(title="")
  resource label = formatTitle(item.title) as shape string else empty()
  view:
    column:
      text label testId="title"
      if failed(item):
        text "Could not load the item" testId="load-error"
      if failed(label):
        text "Could not format the title" testId="format-error"
```

In `app.ts`, format the title.

```ts
export function formatTitle(title: string): string {
  return title.toUpperCase();
}
```

In `app.test.contract`, check both the request and the text the function returned.

```contract-test
answer fetch "https://fixture.invalid/item" with 200 {"title":"ok"}

test "Show the title":
  expect request GET "https://fixture.invalid/item"
  expect text "title" == "OK"

test "Keep the reply selected when the request arrived":
  before data
  expect request GET "https://fixture.invalid/item"
  expect text "title" == ""
  answer fetch "https://fixture.invalid/item" with 200 {"title":"later"}
  clock data
  expect no requests
  expect text "title" == "OK"
```

`before data` lets you inspect the loading screen. `clock data` delivers the held reply and waits for TypeScript to finish. Changing the fixture affects only future requests.

## Test a live read

A resource whose source is [`live`](contract.md#keep-a-resource-up-to-date) keeps asking, so it never becomes idle. A test doesn't wait for it. Virtual time stands still between steps, and a live read asks again only when a `clock` step reaches the time it is due.

```contract-test
test "Another person's message appears":
  answer fetch "https://api.example.com/rooms" with 200 [{"id":"1","text":"Hi"}]
  reload
  expect text "last" == "Hi"
  answer fetch "https://api.example.com/rooms" with 200 [{"id":"1","text":"Bye"}]
  clock +1000
  expect text "last" == "Bye"
```

- `clock settle` ends even though the read continues. It includes an ask that is due now, such as the one after a write.
- `clock +1000` reaches the next ask after an answer that changed nothing. After a change, the next ask is due in 250 ms.
- Each ask counts in `expect fetch … times` and in the batch that `expect request` reads.
- One step can fire at most 4,096 times, which is about an hour of one live read. Split a longer wait into several steps.

## Test a request that takes too long

A [`timeout`](contract.md#limit-how-long-a-request-may-take) counts virtual time. Hold the reply back and move the clock:

```contract-test
test "A save that gets no answer":
  defer send saved
  tap "save"
  clock +19999
  expect text "note" == "Saving…"
  clock +1
  expect text "note" == "We could not confirm that this was saved."
  release send saved
  expect text "note" == "We could not confirm that this was saved."
```

`release` delivers the reply too late, so nothing changes.

## Run the tests

From the app's directory, run `exact test`. It runs `app.test.contract`, or the files you name.

```sh
exact test
exact test failure.test.contract
```

```text
2 tests, 0 failed
```

Name several files, or a folder to run every `*.test.contract` file in it and in the folders below. Hidden folders and `node_modules` are skipped.

```sh
exact test tests/home.test.contract tests/search.test.contract
exact test tests
```

```text
tests/home.test.contract: 4 tests, 0 failed
tests/search.test.contract: 7 tests, 1 failed
11 tests, 1 failed
```

Exact compiles the app once for all of its files, so one command for many files is much faster than a command for each. If one file cannot be read or has a mistake in its syntax, the others still run. The command fails if any test fails or any file did not run. Keep tests that need a browser in a folder of their own, because `exact test` reports them as `unknown`. Do the same with tests that only `exact test` can run, such as those with `emit`, and leave their folder out of `exact test web`.

A file tests the app in its own folder, then the app in the directory you run from, then the nearest app in a folder above the file. From another directory, name the app's folder: `exact test apps/counter`. `exact check` and `exact verify` take the folder of one app.

The app can use anything that only a host shows or performs, such as an SVG filter, `showPicker` or a `drop` handler. The test starts, and that part does nothing:

- A style that only paints has no effect. A style that changes the layout keeps its initial value while `exact test` cannot apply it, as with `field-sizing`, or cannot read its value, as with `row-gap="10vw"`. `expect layout` on a box that the style can move is `unknown`, and names the style and its line.
- `visibility="hidden"` works. The control takes no tap or focus and has no name, and a visible element inside it still works.
- A command such as `showPicker` or `saveFile` asks a host for something, so it does nothing. The rest of the action runs. `selectText` moves the focus as `focus` does and selects nothing, so a `paste` step still adds its text at the end. `setSelectionRange`, `setRangeText` and `format` make the test `unknown`, because later steps read what they change.
- `toggle` runs when a step or a command opens or closes a popover, and when a step opens or closes a `details`. Tapping, typing in or calling `close` on the search field of a route's `header` does not run it. `beforeinput`, `playing`, `waiting` and `drop` never run.
- `stopPropagation()` keeps a key, a touch or a focus change from the elements around the control. A `keydown` handler that takes only the key’s name does so too, as on iOS and macOS. Add a `KeyboardEvent` parameter to let the key go on.

- A virtualized list inside a row of another scrolls on its own. A test finds only the rows within one height of its viewport, but every row is mounted, so the resources of all its rows load at once.

A few apps still cannot start, such as one where that inner list has `reachend`, `reachstart`, `scroll-start` or `scrollFollowEnd`. The error says what stops the test in the web's model and in iOS's, with each line. Run that file with `exact test web`.

An `app.ts` that only a browser can run, for example one whose resource uses `navigator`, stops the test too. The error lists every reason with its place. If the web build accepts the app, the last line sends you to `exact test web`.

When a step fails, `exact test` reports the test name, what it found and the step's file, line and column. The command exits with status 1.

```text
error[verify.false] finding: A fact the app does not hold
  Add one raises the count: expected text "count" to be "2", got Some("3")
  at        app.test.contract:7:3 (bytes 168..174)
```

If a step names a test ID that no element on screen has, the message says why. It suggests the nearest test ID in the source for a misspelt one. For one the source has, it says that the element is not on screen at that step, so look for the state or reply that shows it.

Add `--json` for each test's file, inputs, failures, injected replies and checkpoint. The [command reference](../../@main/cli/REFERENCE.md#test) has the full result schema.

On Windows, run `exact test windows` in the app folder to open a real window on a private desktop. Each test starts with fresh app storage. Install the [Windows build tools](platforms/windows.md) and the matching Windows host source. Exact builds a test program for the app.

Use a plain `tap` to press the center of a visible element by `testId`, including a Rust canvas. Check the text the window presented after the tap. For example, in the meter app, run this test.

```contract-test
test "The meter receives the tap":
  tap "meter"
  expect text "taps" == "Taps 1"
```

A tap waits for the window to present after pointer down and again after release. For a link that wraps, the tap lands on its first visible fragment. A Rust surface or an app call can reply later. If the next tap depends on that reply, put an `expect text` between the taps to wait for the update. Exact reads the visible text inside the named element and reports a mismatch after three seconds without a change. Each wait has a 15-second limit.

To check what a canvas or a control draws, compare a part of it before and after an action. In the meter app with `width=320` on its canvas, the bar ends at 128 pixels, left of this crop. A tap changes the counter and leaves the bar alone:

```contract-test
test "A tap leaves the bar alone" on windows:
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "meter"
  expect text "taps" == "Taps 1"
  expect screenshot "meter" at 144 12 size 32 24 matches before
```

To see that the test can fail, add `tap "high"` before the last line. The bar then covers the crop.

The [offsets, sizes and `within N`](../../@main/contract/reference/docs/contract-grammar.md#steps-that-need-a-host) are those of `exact test web`. At a display scale such as 150%, Exact compares every physical pixel of the crop and names the first difference in CSS pixels. The picture includes native fields, so keep the caret outside the crop. Exact waits until each canvas in the crop shows its latest arguments and input. A canvas in the crop that draws on every display frame makes the test `unknown` after 15 seconds. One that draws at later times, such as a clock, is compared as it looks in between. If a canvas starts to draw later by itself, for example after it has read a file, first wait with `expect text` for something it reports.

Windows gives no picture of an `iframe` on the private desktop, nor of an app with the uniform renderer. A crop over one makes the test `unknown`, as does a crop over a password field.

The Windows driver supports these steps. It reports other steps as `unknown` before opening the window. Use `exact test --target windows` to exercise Windows branches without opening a window.

### Run the tests as another platform

Run `exact test` on Windows, macOS or Linux. The computer running the tests does not select the target. For example, `exact test --target windows --strict` runs the Windows branches on all three systems.

By default, a `use … by platform` line loads the file it names, such as `links.contract`, and `exactPage().platform` is `"web"`. `exact open` and `exact verify` do the same. An `if` on `exactPage().platform` keeps only the branch for that platform.

To load a platform's own files and answer with its name, use `--target`. Suppose `links.macos.contract` opens a link with [`openBrowser`](../../@main/modules/PACKAGES.md#exactin-app-browser) and `links.contract` shows a plain link. This test covers the Mac's file:

```contract-test
test "A link opens in the app's browser":
  answer call "openBrowser" with {"dismissed":true}
  tap "open-link"
  expect text "status" == "Dismissed"
```

```sh
exact test macos.test.contract --target macos
```

```text
macos: 1 tests, 0 failed
```

Without `--target`, a step such as `answer call "openBrowser"` is refused if the app makes that call on other platforms only. The refusal names those platforms and the option to add.

The platforms are those of [`by platform`](styles.md#give-a-platform-its-own-styles): `ios`, `macos`, `tvos`, `android`, `web`, `linux` and `windows`. The target also decides `formatShortcut` labels, and the app does not run if it uses an element, attribute or package call that the platform does not support. To check everything that a build for the platform refuses, run `exact check macos`. If `host` in `app.json` names platforms and leaves this one out, a warning says so. Repeat the option to run the files once for each platform, as in `exact test --target ios --target macos`. Each line of the report then starts with its platform.

The run still has no host. No simulator or device starts, and a test marked `on ios` stays `unknown`. On a Mac with Xcode, [`exact test ios`](#run-a-file-on-the-iphone-simulator) runs that test in UIKit if it uses only the steps listed there.

`exact open` and `exact verify` take the same option, for one platform:

```sh
exact verify --target macos
exact open / --target macos
```

- `exact verify` walks the Mac's files and runs the authored tests on them. If `app.json` names several platforms, it checks the Mac alone. The commands it prints for a false claim open the app with `--target=macos`.
- `exact show`, `exact inspect`, `exact set-token` and the other commands that name no host act on the platform the session opened with.
- A session keeps its platform. To switch, or to go back to no target, run `exact close` first.
- `exact open web` and `exact open ios` run on those hosts and refuse `--target`.

### Run a file on the iPhone simulator

On a Mac with Xcode, run `exact test ios phone.test.contract` beside `app.contract` to test the app in UIKit. Omit the file to run `app.test.contract`. Each test without `on`, or with `ios` in its list, starts from a fresh install.

```contract-test
test "Read the title after scrolling" on ios:
  tap "list" drag 0 -80 over 300
  expect text "title" == "Title"
```

A test can use these steps:

- `at "/notes/1"` chooses the URL that the app opens. Put it before the other steps. The default is `/`.
- `tap "id"` presses a control, `type "id" "text"` replaces the text of a field, and `back` leaves a screen. A disabled control fails the step, and so does `back` on the first screen.
- `tap "id" drag 0 -80 over 300` drags a scroll view along the axis that it scrolls. The time is a whole number from 1 to 10,000 milliseconds. Without `over`, it is 300.
- `expect text "id" == "…"` compares the text that UIKit shows. An element that is hidden or missing fails, even for `""`.

Any other step or form of `tap`, `type` or drag makes the test `unknown`, and the app does not open for it. Keep tests that need `clock`, `answer fetch` or `expect state` in another file, without `on ios`, and run them with plain `exact test`.

### Run a file in a browser

On macOS or Linux, run `exact test web screen.test.contract` beside `app.contract` and `app.json` to test the web development build in Chrome or Chromium. Make sure Bun 1.2 or later is on your path and set `CHROME` to the browser executable. Omit the file to run `app.test.contract`, or name several files or a folder. Plain `exact test FILE` stays hostless. To name a directory called `web`, write `exact test ./web`.

Use `exact test --target web screen.test.contract` to select the web branch in the shared engine. Use `exact test web screen.test.contract` to check browser input, such as Tab moving focus out of a radio group.

Exact publishes the app once for all of its files. Each test opens in a fresh browser context with its own history and storage. Interactive sessions stay open. An unqualified test and a test that lists `web` both run in the browser.

As in `exact test`, a test goes on after an `expect` that does not match, and reports each one. A failed input or a lost browser ends the test. If the web build refuses the app, the report has each of its errors once, with the file and line, and every test is `unknown`.

```contract-test
test "Add one in the browser" on web:
  size 390x844
  prefer prefers-color-scheme dark
  tap "increment"
  expect text "count" == "2"
```

Put [launch lines](../../@main/contract/reference/docs/contract-grammar.md#launch-lines) before the first input or check. The browser opens `/` by default. If several mounted elements share a test ID, Exact uses the first in tree order that no other route covers. `exactTime().seed` is 0, as in a hostless test.

| Step | What must happen for the step to pass |
| --- | --- |
| `at "/notes/1"` | Choose the launch URL. The app must accept the URL, present a frame and agree with the browser’s address. If a guard or a `redirect` sends the visitor elsewhere, the test goes on from that page, as a person would. The same rules apply to `/`. |
| `size 390x844` | Set the viewport in CSS pixels. |
| `prefer prefers-color-scheme dark`, `prefer prefers-reduced-motion reduce` | Set the opening media preferences. The other values are `light` and `no-preference`. |
| `prefer pointer coarse` | Open the page as on a touch screen, which also matches `hover: none`. `tap` still sends a mouse click. The default is `fine`. |
| `prefer permission.notifications granted` | Give or refuse (`denied`) the browser’s permission for notifications. |
| `epoch "2026-03-08T06:59:59Z"`, `time-zone "America/New_York"`, `locale "fr-FR"` | Set the instant at clock zero, time zone and language. The defaults are Unix time zero, UTC and `en-US`. |
| `stored draft "unfinished"` | Restore a root state declared with `persist` or `restore` before the app initializes. The value must match the declared type and fit what the page saves: 16,384 bytes of JSON for a `restore` state or one in `web_settings`, 65,536 UTF-16 code units for any other. An app with [web sign-in](sign-in.md#sign-in-on-the-web) keeps these values for the signed-in account, so the line makes its test `unknown`. |
| `before data` | Hold the responses, the failures from `fail fetch` and the results of calls so you can check the loading screen, as in a hostless test. `clock data` or the first input releases them. `clock +300` does too, after the timers that are due. |
| `answer fetch "url" with 200 {…}`, `fail fetch "url"`, `pass fetch "url"` | [Answer requests](#answer-requests) as in a hostless test. The page receives the response or the lost connection from the browser’s network, and nothing reaches a server. The response counts as admitted for the page’s origin, so the test does not check the server’s CORS headers. These steps also answer [the requests that `app.ts` or compiled app code makes](#answer-the-requests-of-appts-in-a-browser). |
| `answer events "message" with [at 100 {…}]` | [Give a stream its events](#answer-a-stream) as in a hostless test, for a resource in `event_streams` that reads server-sent events, NDJSON or a WebSocket. The page gets each one at its time on the test’s clock. An `idle_ms` in `app.json` runs on that clock too, so give a silent stream an event before it ends. A stream of a local module or a standard package runs the module’s own browser code, and this step on one gives `unknown`. |
| `answer call "save" with {…}`, `fail call "save" as unavailable times 1` | [Answer a source or module](#answer-a-source-or-module) as in a hostless test. Other calls run the app’s own function, or the module’s browser code. `as error "busy"` gives a module call the code `busy`. Without a code it has `refused`, as in the published page. |
| `defer send saved`, `defer fetch "url"`, `defer call "name"` and their `release` steps | [Hold a send](#press-save-while-a-send-is-pending), [the replies to matching requests](#deliver-an-old-reply-late) or [those to a source](#check-the-screen-while-a-read-is-pending) as in a hostless test. |
| `expect fetch`, `expect request`, `expect no requests` | Check the app’s requests as in a hostless test. |
| `clock data`, `clock settle`, `clock +300` | Release what `before data` held, run the work that is due, or move the page’s clock by milliseconds. No time passes in the browser. The step fails if the app refuses a timer’s update. |
| `resize 844x390` | Change the viewport and wait for the frame that has the new size. What `before data` holds stays held, as in a hostless test. |
| `reload` | Load the page again at the launch URL, with the storage, date and viewport that the test has reached. Its replies are not held, even if `before data` was active. |
| `tap "id"` | If a press at the control’s center would miss it, Exact first [scrolls to it as a person can](#point-type-and-drag-in-a-browser). The center must then hit the control, its label or a decoration. A trusted click must reach the requested control. Hitting a nested control fails the tap and identifies that control. A covered, disabled, inert or hidden control fails. |
| `tap "id" action "name"` | The browser gives the names of the buttons in `aria-actions`. The one with this name is clicked without the pointer, so it can be covered or out of view. |
| `type "id" "text"` | The field must receive the press, take focus and receive a trusted edit. Both the delivered value and the value read back from that field must match the entire string. Failures show the expected and actual values except for password fields. In a `select`, it chooses the enabled option with this value, as in a hostless test. In a date, time or range input, it chooses a value that the browser’s picker offers. |
| `type "id" key "Enter"` | A trusted Enter key press submits the focused single-line input. Give it a `submit` handler. Check the effect separately, for example with `expect tree missing "id"`. On any other element, Enter is a key like the rest and needs the focus there. |
| Other `tap` forms, `scroll`, `pick`, other keys, `append`, `paste`, `copy`, `cut` | [Send the browser’s own pointer, keys, clipboard and files](#point-type-and-drag-in-a-browser). |
| `burst` | Send the taps, edits and key presses of the block before the page gets any reply. |
| `expect tree has "id"`, `expect tree missing "id"` | The target must be mounted or absent respectively. |
| `remember screenshot`, `expect screenshot` | [Compare two crops](../../@main/contract/reference/docs/contract-grammar.md#steps-that-need-a-host) of the presented page. Each reference stays in memory for one test. |
| `back` | The browser must reach the previous history entry from this publication and present its URL. An empty history fails. |
| `expect text "id" == "…"` | Exact checks the mounted target and reads its text in one observation of the presented page. For an input or text area it reads the current field value. For other targets it joins the text in tree order. A missing target fails even for `""`. A password field reports only whether it has a value. Comparing a password or the text of a container with any field in its mounted or declared subtree gives `unknown`. |
| `expect state`, `expect sent` | Check the app’s values and its mutation sends as in a hostless test. The page cannot count subscriptions to a stream of a local module or a standard package, so `expect sent` on one gives `unknown`. |
| `expect refusal "slot"`, `expect no failures` | Check failed sends, failed resources and refused updates as in a hostless test. |
| `expect layout "id" width == 200` | Measure the box that the browser laid out, in CSS pixels from the top left of the viewport. The text has real fonts and an image its real size, so a measure can differ from a hostless test. |
| `remember layout "id" as start` | [Keep the box](../../@main/contract/reference/docs/contract-grammar.md#compare-with-an-earlier-box) and compare with it later, as in `expect layout "id" top == layout start top`. |
| `expect name "id" == "…"` | Compare the name that the browser gives to assistive technology. |
| `expect focused "id"`, `expect enabled "id"`, `expect disabled "id"` | Check the mounted element. |

After input and before each observation, Exact waits two animation frames for a stable, presented revision. It repeats that wait up to eight times if the revision changes or presentation is pending. It never retries a comparison until the expected text appears.

If a step starts loading a local `app.ts` module, Exact waits for the module and its relative imports before checking the frames. You can assert the result of a synchronous mutation on the next line. An asynchronous call has 10 seconds to finish before the next step.

A step also ends when only `clock` can let the call go on: no reply is on its way, the browser has no work left to do for the page, and a `setTimeout` or `setInterval` of the page is waiting. So you can test a function that pauses before it tries again:

```ts
export const grants = "net.fetch https://api.example.com";

export async function loadTitle(): Promise<string> {
  for (;;) {
    try {
      return await (await fetch("https://api.example.com/title")).text();
    } catch {
      await new Promise((done) => setTimeout(done, 1000));
    }
  }
}
```

```contract-test
test "The second try succeeds" on web:
  fail fetch "https://api.example.com/title" times 1
  expect fetch "https://api.example.com/title" times == 1
  answer fetch "https://api.example.com/title" with 200 "Tea"
  clock +1000
  expect state title == "Tea"
```

If a call is still running after 10 seconds, the test is `unknown`. The message names the requests without a reply or the next timer of a page that stayed busy, or says that there is neither. While a `setTimeout` or `setInterval` is waiting, Exact cannot tell that a call will never finish. The step ends, and your next check has to find it. A stream of a module or a package stays open, so a step waits only for its first value.

The page’s clock starts at zero and moves only with `clock`. It drives `task … after` and `task … every`, request time limits, `exactTime()`, and `Date`, `setTimeout` and `setInterval` in the page. An `every(frame, …)` task runs 60 times in each second of this clock, as in a hostless test. CSS transitions and animations keep the browser’s time, so check a moving box after it has come to rest.

The app’s HTTP requests stay in the page until the test answers them. After the launch, each input and each `resize`, Exact answers the new requests in order, then those that a reply leads to. A request without a reply stays pending, and if any `answer fetch` rule is active it fails the test. Name a request to the page’s own origin by its path, such as `"/api/note"`. A stream declared in `event_streams` counts as a request and stays open without events until `answer events` gives it some. An app with [web sign-in](sign-in.md#sign-in-on-the-web) opens signed out, a sign-in is cancelled, and these requests are not counted. To open it signed in, use `answer call "exactAccount"`, as in a [hostless test](#test-an-account-collection). After a sign-in the page asks for the account again, and `fail call "exactAccount"` gives an account whose state is `"error"`. In a hostless test the account keeps its first answer, and the failure makes the resource `Failed`.

For a screenshot comparison, pick a target that survives the action. Keep the caret and changing controls outside the crop. A crop that overlaps a visible password field gives `unknown`. Check the content before the action and its effect afterwards so that two blank frames or a missed submission cannot pass unnoticed. Start with an exact match. If two renderers smooth edges differently, try `within N` and verify that moving the drawing one pixel still fails.

Every other step makes the whole case `unknown`. This includes `mediasession`, `midi`, `expect sound`, `emit`, also in a `burst`, a drag that reads `tree`, `layout`, `state`, `logs` or `screenshot` in `during`, `expect drag`, authorization, stored secrets, changes to preferences after launch, device and keyboard changes, `clock +5 real`, `clock until`, `clock held`, close, saving screenshots to files, MIDI, performance measurements and all other assertions. A test limited to other hosts is also `unknown`. Exact checks the whole case before opening a browser for it. The first unsupported step appears with its file, line and column in `verify.incomplete`. Failed and unknown cases both give exit status 1.

After the file runs, Exact closes the browser and server and removes the private directory even when a step fails. Each browser exchange has a 30-second limit. A test that times out or loses its browser is `unknown`, and the next test starts another browser on the same publication. A timeout during launch, presentation, input, observation or cleanup gives `unknown` and a `verify.incomplete` finding naming the stage. Publication runs separately. Ctrl-C during publication takes effect when publication finishes.

#### Answer the requests of `app.ts` in a browser

A [trusted browser source](../../@main/web/DATA.md#trusted-browser-sources) or compiled app code (`app.rs`, `app.c`, `app.kt`) can send `fetch` requests, and a trusted browser source can also call `XMLHttpRequest` or `navigator.sendBeacon`. `answer fetch`, `fail fetch`, `pass fetch` and `defer fetch` match these requests, and `expect fetch` and `expect request` check them.

```contract-test
test "Save a note and log the visit" on web:
  answer fetch "/api/note" method POST with 201 {"id":"1"}
  answer fetch "https://log.example.com/visit" with 204
  tap "save"
  expect request POST "/api/note" {"title":"Tea"}
  expect fetch "https://log.example.com/visit" times == 1
```

- **Another origin:** the request needs a reply. Without one the function gets a lost connection, and the test fails and names the method and URL. If `app.ts` asks while it loads, the test fails once a function has waited ten seconds.
- **The page’s own origin:** name the path. The step then replaces a published file at that path, and any other request gets the published files and is not counted. `defer fetch` holds only a reply that `answer fetch` or `fail fetch` gives, so a published file is never held. `"/"` leaves the page’s files in `/assets/` and `/exact-texts/` alone.
- **A `ReadableStream` as the body:** the request counts once the app has sent the last chunk, and `expect request` compares the whole body.
- **`XMLHttpRequest`:** its `timeout` runs on the test’s clock. A synchronous request throws a `NetworkError`.
- **`navigator.sendBeacon`:** it returns at once. It is `false` for more than 64 KiB, and such a beacon counts for no check. A beacon that no step answers fails the test, whichever origin it goes to.

#### Point, type and drag in a browser

`exact test web` sends these steps as the browser’s own input, so your app receives the events that a person’s mouse, finger or keyboard would cause. The [grammar reference](../../@main/contract/reference/docs/contract-grammar.md#steps-that-need-a-host) lists every form.

```contract-test
test "A hint opens under the pointer" on web:
  tap "save" hover
  clock +1000
  expect tree has "save-hint"

test "Shift-click selects a range" on web:
  tap "row-1"
  tap "row-4" modifiers "Shift"
  expect text "selected" == "4"

test "Drag a card to the bin" on web:
  tap "card" drag to "bin" over 200 mouse
  expect tree missing "card"

test "Attach a file" on web:
  pick "attach" "note.txt"
  tap "inbox" drop file "note.txt"
  expect text "files" == "2"

test "The card follows the finger" on web:
  tap "card" drag 40 0 during "expect state left == 40" then -40 0
  expect state left == 0

test "Two fingers enlarge the photo" on web:
  tap "photo" pinch 2
  expect layout "photo" width >= 590
```

- **A step hits what a person would hit.** If another element covers the point, or the element has `pointer-events: none`, the step fails and names the element that takes the pointer.
- **A step that names only a control scrolls to it first.** A plain `tap` or one with `modifiers`, `hover`, `dblclick` or `contextmenu`, each `type` that edits, copies or cuts, and `pick` scroll the page and the boxes around the control until a press would reach it. The app gets the `scroll` events, as from a person. A box with `overflow="hidden"` stays where it is, and if it hides the control, the step fails and names the box.
- **A step about a place does not scroll.** This holds for `at`, `wheel`, `drag`, `dragenter`, `drop` and `pinch`. Use `scroll "id"` first if the place is outside the viewport.
- **The pointer stays where a step leaves it.** After `hover`, compare a [screenshot](../../@main/contract/reference/docs/contract-grammar.md#steps-that-need-a-host) to check the `:hover` style.
- **A key goes to the element with the focus.** Press the element first, or name the page’s `main` when nothing has the focus. A key held with `for` or `down` doesn’t repeat.
- **A drag uses one finger unless you add `mouse`.** Its times pass in the browser and on the page’s clock. A finger’s drag scrolls the page unless the element sets `touch-action`.
- **`during` checks a drag before the pointer lifts.** Write up to 32 checks in quotes after a move: `expect state`, `expect tree` or `expect text`. `clock data`, `clock settle` and `clock +500` also work there.
- **A pinch uses two fingers.** They spread or close inside the visible part of the element. The element needs room for both.
- **`into keyboard` needs the focus in a text field.** The finger can then end below the page. The test’s browser shows no keyboard, so the page keeps its size.
- **Paths of files start at the test file’s directory** and can’t leave it.

## Look inside the app you have open

With `exact dev ios` running, open a second terminal in the same folder. These commands read the app in that Simulator, with your data and your sign-in:

```sh
exact show ios
exact inspect ios count
exact requests ios
exact wait ios --state 'count == 2' --within 5000
```

`exact style ios` and `exact lookup ios` read it too. Each command answers from the screen as it is now, and again after a save. `exact requests ios` lists the HTTP requests still waiting for an answer. It leaves out calls to `app.ts`.

To let a command or an agent act in the app, press `a` in the `exact dev` terminal. The terminal prints that agent input is on. Then these commands work, with your account and your data:

```sh
exact press ios increment
exact type ios search --text "Milk"
exact scroll ios list --to end
exact back ios
```

Press `a` again to turn input off. Each `exact dev` starts with it off. Without a terminal to press keys in, run `exact dev ios --agent-input`.

Commands that would replace what you have on screen are refused: `open`, `clock`, `reopen`, `answer`, `undo`, `set-style` and `set-token`. To run them, use a copy of the app. `exact close ios` lets go of your app and leaves it open, and `exact open ios /` then starts the copy in a Simulator of its own. When you are done with the copy, run `exact close ios` and press `i` in the `exact dev` terminal. The commands then read your app again.

This works for an app that runs in the prebuilt host of `exact dev ios`. If the app uses something that this host lacks, such as its own Swift code or [`keep-mounted`](platforms/ios.md#link-the-whole-app-from-a-checkout), `exact dev ios` links the whole app. It then prints that `exact show ios` and `exact press ios` cannot reach the app, and those commands refuse with the same reason. Use the app by hand, and run `xcrun simctl io booted screenshot screen.png` for a picture. For commands that read and press, run the app in a browser with `exact open web /`, `exact show web` and `exact press web`.

## Walk the app with exact verify

`exact verify` opens the app at every route its walk reaches, presses each control, scrolls each list and goes Back. In separate runs it fails each request, and delivers replies late, twice and out of order. It prints one claim for each fact:

- `no-runtime-error`: no input made the engine fail.
- `termination`: every loop the view renders has a bound. When it is `unknown`, the claim lists each cause once with its places, those that an edit can bound first. An `outlet` keeps every visit and takes no limit, so an app with an `outlet` never has this claim `held`. When nothing else is open, the claim is `not proven`.
- `urls`: each state the walk reached matches a cold open at its URL. When a [guard](sign-in.md#show-screens-only-to-signed-in-people) redirects a new visitor, the walk opens the URL again with the values that the state keeps with `persist`, as the app's next launch does. If the guard still redirects, the claim holds and names those URLs, because the walk has not shown that their pages open again. A URL that opens another page fails, and so does a redirect that loses the address. If the page is blank, the claim is `unknown`.
- `reachability`: the walk or a passing test in `app.test.contract` reached every declared route. The walk types nothing and gets no answers, so it cannot sign in with a form. In an app with a [guard](sign-in.md#show-screens-only-to-signed-in-people), write a test that signs in and opens each page behind it. Until then the claim is `unknown` and names the pages that are left. One of them can be the not-found page: open an address that no route has.
- `controls`: every control has a role and a name.
- `requests`: each request the walk reaches fails once in a separate run, with each kind of failure.
- `single-results`: replies arrive late, twice and newer first.

Each claim has one of four outcomes:

- `held`: the claim names its evidence.
- `false`: the claim carries a counterexample, which is the inputs from launch and a failing test you can add to `app.test.contract`.
- `unknown`: the claim names what would decide it, such as a limit on a list or a reply for a request.
- `not proven`: the analysis cannot decide the claim, and no edit of the app changes that. The claim gives the reason. JSON spells it `not-proven`.

A false or unknown claim makes the command exit with status 1. Otherwise the verdict is `verified (hostless)`. A claim that is not proven does not fail the command, but it is no proof: the verdict counts it, as in `verified (hostless): 6 held, 0 false, 0 unknown, 1 not proven`.

`exact verify` also reports a claim for each test in `app.test.contract`. Each test starts in a fresh session with request counts at zero. It runs the same steps and fixtures as `exact test`, even when the walk has a lower depth limit. A test that needs a host is `unknown`.

The walk does not run native modules, neither your own nor the `@exact/` packages. It leaves a call to one waiting for an answer, checks everything else, and adds a `native-calls` claim that is always `not proven` and names the operations. When a function in `app.ts` calls a module, that call fails instead, and the function decides what follows. The `native-calls` claim does not name it. In both cases `protocol-coverage` is `not proven` and names each module the app uses that has no model for the walk. A module imported only for its types is not one of them. An app cannot supply such a model. Separate runs fail each call. Show that failure, or `requests` can stay `unknown`. Use `if failed(reply)`, where `reply` is the mutation, or let `on failed` set a state that changes something on the screen. A handler that only sets a waiting flag back shows no failure. An operation that answers nothing needs no such view. Cover the replies of a module with [`answer call`](#answer-a-source-or-module) in your tests, and run the app on its platform.

Each run compiles the app again with the settings of the command you run: its environment first, then `.env.local` and `.env`. You can change a setting without closing the session.

The walk also does not run a command that needs a host, such as `saveFile` or `share`. It runs the rest of the action and adds a `host-commands` claim that is `not proven` and names each command. An app that uses another construct the walk cannot run gets `verify.incomplete` and no walk.

The walk stops at 6 inputs after an open and 400 states. Change those bounds with `--depth` and `--states`.

`exact verify` waits for the verdict. Every five seconds it prints the walk’s handle and elapsed time to stderr. Pressing Ctrl-C stops the command and leaves the walk running. Use `exact handles` to find its handle.

To return immediately, run `exact verify --handle`. Exit 0 means the walk started. Run `exact wait <handle> --within <ms>` in the app folder to get the receipt and its exit code. If the wait expires, you can wait again.

Starting another walk in the same session stops the previous one, even if the options differ. The previous handle names the new one and returns exit 1. `exact close` stops the walk and ends the session.

A session keeps running the `exact` that started it. After you update Exact or switch to another copy of it, `exact verify` refuses to walk in the old session and leaves its work alone. Run `exact close`, then verify again.

The walk has no host. It withholds HTTP replies in its main run, holds time still unless the app declares timers (when it may advance to the next timer deadline), and measures text in a monospace font. For an origin collection, each hostless replay starts a fresh writer in a temporary directory. The walk begins signed out and treats sign-in as cancelled. Run the app on a host to check what it looks like.

## State properties

Properties go in the same test file. A property holds after every step of every run, not only in the tests you wrote.

```contract-test
always "the count is at least one":
  expect state count >= 1

after "increment" "increment adds one":
  expect state count == old + 1

after "reset" "reset writes only the count":
  only writes count
```

- `always` checks a state or a derive after every step. A derive it reads must depend only on state and pure functions.
- `after "<action>"` checks each commit of that action. `old` is the value before it.
- `only writes` and `writes none` list the states an action may change.
- `never refuses "<action>"` states that the action is never refused.

`contract verify` checks properties. From the checkout, run:

```sh
cargo run --locked -p contract -- verify path/to/app.contract
```

It runs your tests and 20 random walks of up to 40 events, and prints each property as held or false with the number of steps it checked. It also prints properties it observed, which you can copy into the file if the app means them.

In `app.test.contract`, `exact verify` checks properties made up entirely of `only writes`, `writes none` and `expect <expr>` lines. It can prove write limits from the source alone. It skips `never refuses` and any property containing `expect state` or `command`. `exact verify` also checks [properties written inside a component](../../@main/contract/reference/docs/contract-grammar.md#properties). `exact test` does not check properties.

Some walks start from other stored values of each `persist` state, so a property must hold for any value the store could give back. For the counter above, `always "the count is at least one"` is false: one walk starts with a stored count of -1. Without `persist` on `count`, it holds.

## Check values when the app compiles

An `assert` checks a pure function or a component each time the app compiles. A false one is a compile error, so `exact check` fails. Assertions add nothing to the built app.

```contract
fn clampStep(n: number) -> number = max(0, min(10, n))

component App:
  view:
    Stepper()

component Stepper(start: number = 0):
  state count = 0
  derive full = count == 10
  action add(by: number):
    requires by > 0
    count = clampStep(count + by)
  action clear:
    count = 0
  view:
    column(gap=8):
      text(`${start + count}`)
      button("Add one", press=add(1))
      button("Clear", press=clear)

assert clampStep(12) === 10

assert Stepper():
  expect count === 0
  do add(4)
  expect count === 4
  do add(20)
  expect full
  do clear
  expect count === 0
```

- `assert clampStep(12) === 10` compares two values. Any `bool` expression works too.
- `assert Stepper():` starts the component on its own. Pass its props by name, as in `Stepper(start=2)`. `do` runs one of its actions, and `expect` checks its state, derives and props.
- `requires by > 0` says which arguments the action expects. A `do` that breaks it fails the assertion. The built app does not check it.

To see these errors, change one expected value at a time and run `contract check app.contract`. Use `12` in place of `10` for the first error and `5` in place of `4` for the second. The second error names the action and shows how it changed `count`.

```text
app.contract:21:1 [assert-failed] compile-time assertion failed: expected `12`, got `10`
app.contract:26:3 [assert-state-failed] turn 1 (do add): expected `5`, got `4`; slots: count: 0 -> 4
```

A component assertion runs without a host or data, which limits what it can check:

| Id | When |
| --- | --- |
| `assert-component-impure` | The component or a child reads the router or declares a resource, a mutation, an injected value, a task or a sequence. |
| `assert-action-effectful` | A `do` runs an action that sends a request, runs a host command or calls an action prop. |
| `assert-budget` | The assertion has more than 64 `do` steps. |

Use `exact test` for those parts of the app.

## Preview a component

A `preview` block sets up one component with fixed props. `contract previews` lists the previews. Add `--verify` to check their layout and accessibility without a host. Name `app.contract` or the file that holds the previews. They use the app's design and icons in both cases. Previews add nothing to the built app.

```contract
type Item = {
  id: string,
  title: string,
}

component App:
  state items: Item[] = []
  action clear:
    items = []
  view:
    ItemList(items=items, clear=clear)

component ItemList(items: Item[], clear: action()):
  view:
    column(gap=8, padding=16):
      if items.length == 0:
        text("Nothing here yet")
      for item in items key=item.id:
        text(item.title)
      button("Clear", press=clear, testId="clear")

preview "List · Empty":
  ItemList(items=[])

preview "List · Dark, large text" (width=320, height=640, scheme="dark", text-scale=1.5):
  ItemList(items=[Item(id="1", title="Bread"), Item(id="2", title="Milk")])
```

An action prop you leave out, such as `clear` here, does nothing. The options go in parentheses after the name:

| Option | Default | Value |
| --- | --- | --- |
| `width`, `height` | `390`, `844` | The size of the screen in points. |
| `scheme` | `"light"` | `"light"` or `"dark"`. |
| `text-scale` | `1` | How much larger to draw text. |
| `reduced-motion` | `false` | Whether the person asks for less motion. |
| `now` | `0` | The time in milliseconds since the Unix epoch. |

If the component uses `inject`, start the preview with a `provide:` block that gives the values:

```contract
component App:
  provide:
    accent = "teal"
  view:
    Tag()

component Tag():
  inject:
    accent: string
  view:
    text(accent)

preview "Tag · Plum":
  provide:
    accent = "plum"
  Tag()
```

From the checkout, list the previews in a file and its imports as JSON, or check them with `--verify`:

```sh
cargo run --locked -p contract -- previews path/to/app.contract
cargo run --locked -p contract -- previews path/to/app.contract --verify
```

```text
ok: List · Empty (4 nodes)
ok: List · Dark, large text (5 nodes)
```

`--verify` exits with status 1 when a preview does not compile, has a control with no name or sets an unknown option. `exact check` does not check the options, so run `--verify` after you change them. `--filter Dark` checks only the previews whose name contains `Dark`, with the same capital letters. If no name matches, the command prints nothing and exits with status 0.

- Add `--json` for each node's role, label and position. Its `overflows` list names what runs past the right edge of the screen. Overflow does not fail the command, so read that list.
- Previews ask no source for data. Pass the data as props.
- Text is measured in a monospace font. Run the app on a host to see what it looks like.

## Before you call it done

1. `exact check` reports no errors.
2. `exact test` reports 0 failed.
3. `exact verify` reports `verified (hostless)`, or each unknown claim is one you can explain.
4. `contract verify` reports every property held, when the test file has properties.
5. The app works on each host it ships to. `exact dev` serves it on the web, iOS, macOS and Linux. You can also [try a Mac app from a script](platforms/macos.md#try-the-app-from-a-script).
