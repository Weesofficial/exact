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

A step finds a node by its `testId`. Give each control and each value you check its own test ID.

## Steps

Put `prefer` lines first to set preferences before the app opens, or between steps to change them while it runs. A reload keeps the latest preferences and viewport.

| Step | What it does |
| --- | --- |
| `at "/notes/1"`, `before data` | Sets the launch URL or skips the wait for initial data. Put these lines at the start of the test. |
| `prefer prefers-reduced-motion reduce` | Requests reduced motion. Use `no-preference` to clear the setting. |
| `prefer prefers-color-scheme dark` | Sets the color scheme to `dark` or `light`. |
| `prefer root-font-size "24px"` | Sets the size of `1rem`. Quote a positive number with or without `px`. |
| `prefer visibility-state hidden` | Hides the page and clears its focus. Use `visible` to show it and restore focus. |
| `prefer safe-area "47 0 34 0"` | Sets the top, right, bottom and left insets in logical points. Use four nonnegative numbers. |
| `prefer hinge "390 24"` | Sets the hinge start and gap along the long axis, measured from the left or top in points. Leave room for both panes. Rotation turns the hinge with the safe edges. |
| `fold 130` | Splits the long axis into adjacent halves by default. Use `fold 0` or `fold 180` for one pane. Set the display size separately with `size` or `resize`. Run `contract vocab exactViewport` for a complete layout test. |
| `rotate landscapeLeft` | Turns the viewport and its safe area to `landscapeLeft`, `landscapeRight`, `portrait` or `portraitUpsideDown`. |
| `tap "id"` | Presses the node. A disabled control fails the step. |
| `type "id" "text"` | Sets a field's text. |
| `pick "photo" "photo.jpg"` | Selects a nonempty JPEG or PNG for a file input. Give a path under the test file's directory. |
| `pick "album" "cover.png" "photo.jpg"` | Selects files in the order given. The input must have `multiple=true`. |
| `pick "photo" cancel` | Cancels the picker and keeps the previous selection. |
| `back` | Goes Back, as the platform's Back does. |
| `reload` | Reloads the app on the same storage. |
| `defer send saved`, `release send saved` | Keeps replies to the mutation `saved` pending, then delivers them. |
| `clock data`, `clock settle`, `clock +5000` | Lands replies, ends transitions, or moves virtual time forward in milliseconds. |
| `expect text "id" == "…"` | Checks the text the node shows. |
| `expect name "increment" == "Add one"` | Checks a control's full accessible name by test ID. Both strings must be nonblank. |
| `expect focused "search"` | Checks that the node with this test ID has keyboard focus. |
| `expect tree has "id"`, `expect tree missing "id"` | Checks that the node is or is not on screen. |
| `expect state count == 2` | Checks a state, derive or resource. `>=` and `<=` also work. |
| `expect disabled "id"`, `expect enabled "id"` | Checks a control's `disabled`. |
| `expect fetch "https://api.example.com/" times == 1` | Counts requests with this URL prefix since the test began, including across reloads. Add `method GET` before `times` to count only GETs. |
| `expect fetch "https://notes.example/" method PATCH has header "Content-Type"` | Checks the last matching request for that header name, ignoring case. Omit `method PATCH` to include every method. |
| `expect request GET "https://api.example.com/meal"` | Requires a batch of exactly one request. Match its method and full URL, then its JSON body if present. |
| `expect no requests` | Checks that the latest batch is empty. |
| `fail fetch "url" times 1` | Fails the next matching request, as a lost connection does. |

For each photo, `pick` supplies a file handle, name, media type and byte count. Opening or decoding the photo requires a host.

The [authored test reference](../../@main/contract/reference/docs/contract-grammar.md#authored-tests) lists every step and which commands run it. `exact test` names the step when it cannot run one without a host.

## Press Save while a send is pending

If a button uses `disabled=pending(saved)`, a local function can finish
before the test gets to the second tap. Put `defer send saved` before the
first tap. In `send saved = save()`, `saved` names the mutation and `save`
names the function. The function runs as usual.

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

These steps answer one-shot calls in ordinary apps. The reply must fit
the declared type. Use `null` for a command with no result. To fail a
call once, use `fail call "normalize" as unavailable times 1`.

For local notifications, set `prefer permission.notifications granted`
or `prefer permission.notifications denied`. The permission belongs to
one test. The denied case reports `PermissionDenied` and the test never
shows a system prompt.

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
has one isolated partition. Reloading in the case keeps its rows. Use
separate cases for different identities. The fixture controls the
account answer only. It does not contact a provider, switch stores or
supply a bearer token. Use `answer fetch` for API data. Without an
override, `exactAccount` returns signed out, `exactSignIn` returns
cancelled and `exactSignOut` succeeds.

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

To send a request as a fixture user, add `as shopper` before `expect`
and supply a JSON object mapping `shopper` to a test bearer token in
`EXACT_TEST_PERSONAS`. Use disposable credentials. The driver follows
no redirects and leaves the server's data in place. Setup requests
stay outside the app's request count and fetch fixtures.

## Answer requests

The app’s hostless HTTP requests stay local. Put `answer fetch` above the first test to share a reply across tests. The URL is a prefix.

```contract-test
answer fetch "https://api.example.com/meal" method GET with 200 {"title":"Breakfast"}

test "The meal loads":
  expect text "title" == "Breakfast"
  expect request GET "https://api.example.com/meal"
  expect fetch "https://api.example.com/" times == 1
```

Each launch, reload or user input starts a new batch of HTTP requests. `expect request` and `expect no requests` read and clear that batch, including requests a fixture answered.

While any `answer fetch` rule is active, every request needs a matching `answer fetch` or `fail fetch`. A missing reply fails the test and names the method and URL. To inspect requests without answering them, leave out the replies. Use `pass fetch "prefix"` to clear all rules at that prefix.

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

### Pass a reply to TypeScript

Declare the HTTP source in `app.contract` and pass the decoded value to a function in `app.ts`. A [stateless TypeScript function](typescript.md#what-a-function-can-use) has no `fetch` global in the app or in a test.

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

## Run the tests

From the app's directory, run `exact test`. It runs `app.test.contract`, or the file you name.

```sh
exact test
exact test failure.test.contract
```

```text
2 tests, 0 failed
```

When a step fails, `exact test` reports the test name, what it found and the step's file, line and column. The command exits with status 1.

```text
error[verify.false] finding: A fact the app does not hold
  Add one raises the count: expected text "count" to be "2", got Some("3")
  at        app.test.contract:7:3 (bytes 168..174)
```

Add `--json` for each test's inputs, failures, injected replies and checkpoint. The [command reference](../../@main/cli/REFERENCE.md#test) has the full result schema.

### Run a file in a browser

Run `exact test web screen.test.contract` beside `app.contract` and `app.json` to test the web development build in Chrome or Chromium. Make sure Bun is on your path and set `CHROME` to the browser executable. Omit the file to run `app.test.contract`. Plain `exact test FILE` stays hostless. To name a directory called `web`, write `exact test ./web`.

Each test gets a fresh publication and browser context. It leaves any interactive session alone. An unqualified test and a test that lists `web` both run in the browser.

```contract-test
test "Add one in the browser" on web:
  tap "increment"
  expect text "count" == "2"
```

The browser opens `/` by default. If several mounted elements share a test ID, Exact uses the first in tree order.

| Step | What must happen for the step to pass |
| --- | --- |
| `at "/notes/1"` | Put this first to choose the launch URL. The app must accept the URL, present a frame and agree with the browser’s address. The same checks apply to `/`. |
| `tap "id"` | The center must be in the viewport and hit the control, its label or a decoration. A trusted click must reach the requested control. Hitting a nested control fails the tap and identifies that control. A covered, disabled, inert or hidden control fails. Exact does not scroll it into view. |
| `type "id" "text"` | The field must receive the press, take focus and receive a trusted edit. Both the delivered value and the value read back from that field must match the entire string. Failures show the expected and actual values except for password fields. |
| `type "id" key "Enter"` | A trusted Enter key press submits the focused single-line input. Give it a `submit` handler. Check the effect separately, for example with `expect tree missing "id"`. |
| `expect tree has "id"`, `expect tree missing "id"` | The target must be mounted or absent respectively. |
| `remember screenshot`, `expect screenshot` | [Compare two crops](../../@main/contract/reference/docs/contract-grammar.md#steps-that-need-a-host) of the presented page. Each reference stays in memory for one test. |
| `back` | The browser must reach the previous history entry from this publication and present its URL. An empty history fails. |
| `expect text "id" == "…"` | Exact checks the mounted target and reads its text in one observation of the presented page. For an input or text area it reads the current field value. For other targets it joins the text in tree order. A missing target fails even for `""`. A password field reports only whether it has a value. Comparing a password or the text of a container with any field in its mounted or declared subtree gives `unknown`. |

After input and before each observation, Exact waits two animation frames for a stable, presented revision. It repeats that wait up to eight times if the revision changes or presentation is pending. It never retries a comparison until the expected text appears.

If a step starts loading a local `app.ts` module, Exact waits for the module and its relative imports before checking the frames. You can assert the result of a synchronous mutation on the next line. Asynchronous calls and timers can still be pending. The test browser withholds HTTP replies.

For a screenshot comparison, pick a target that survives the action. Keep the caret and changing controls outside the crop. A crop that overlaps a visible password field gives `unknown`. Check the content before the action and its effect afterwards so that two blank frames or a missed submission cannot pass unnoticed. Start with an exact match. If two renderers smooth edges differently, try `within N` and verify that moving the drawing one pixel still fails.

Every other step makes the whole case `unknown`. This includes modified and point taps, other gestures, drag and drop, other key sequences, clipboard operations, appends, pickers, authorization, refusal checks, launch settings other than `at`, device and keyboard changes, data and clock controls, requests and fixture replies, reload, close, saving screenshots to files, MIDI, performance measurements and all other assertions. A test limited to other hosts is also `unknown`. Exact checks the whole case before opening a browser for it. The first unsupported step appears with its file, line and column in `verify.incomplete`. Failed and unknown cases both give exit status 1.

Each case rebuilds the site and starts a browser. On a shared Mac, the release CLI took 3.28 to 3.74 seconds per case across five runs that read the last row of a 79,472-node example. Exact closes the browser and server and removes the private directory even when a step fails. Each browser exchange has a 30-second limit. A timeout during launch, presentation, input, observation or cleanup gives `unknown` and a `verify.incomplete` finding naming the stage. Publication runs separately. Ctrl-C during publication takes effect when publication finishes.

## Walk the app with exact verify

`exact verify` opens the app at every route its walk reaches, presses each control, scrolls each list and goes Back. In separate runs it fails each request, and delivers replies late, twice and out of order. It prints one claim for each fact:

- `no-runtime-error`: no input made the engine fail.
- `termination`: every loop the view renders has a bound.
- `urls`: each state the walk reached matches a cold open at its URL.
- `reachability`: the walk reached every declared route.
- `controls`: every control has a role and a name.
- `requests`: each request the walk reaches fails once in a separate run, with each kind of failure.
- `single-results`: replies arrive late, twice and newer first.

Each claim is `held`, `false` or `unknown`. The verdict is `verified (hostless)` only when no claim is false and none is unknown. An unknown claim names what would decide it, and a false one carries a counterexample: the inputs from launch and a failing test you can add to `app.test.contract`. Either one makes the command exit with status 1.

`exact verify` also reports a claim for each test in `app.test.contract`. Each test starts in a fresh session with request counts at zero. It runs the same steps and fixtures as `exact test`, even when the walk has a lower depth limit. A test that needs a host is `unknown`.

The walk stops at 6 inputs after an open and 400 states. Change those bounds with `--depth` and `--states`. A long walk can return a handle at once (`--handle`); take its receipt with `exact wait`.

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

In `app.test.contract`, `exact verify` checks properties made up entirely of `only writes`, `writes none` and `expect <expr>` lines. It can prove write limits from the source alone. It skips `never refuses` and any property containing `expect state` or `command`. `exact test` does not check properties.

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

A `preview` block sets up one component with fixed props. `contract previews` lists the previews. Add `--verify` to check their layout and accessibility without a host. Previews add nothing to the built app.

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
5. The app works on each host it ships to. `exact dev` serves it on the web, iOS, macOS and Linux.
