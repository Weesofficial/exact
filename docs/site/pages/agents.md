# Agent resources

Use these instructions for a checkout of [expo/exact](https://github.com/expo/exact) on `main`. For an older project, use the [Exact 2 index](https://exact.expo.dev/docs/exact2/llms.txt).

## Start prompt

```prompt Start with Exact
{{START_PROMPT}}

Build the Hello example in a new directory. Open the generated page and verify that it displays Hello world. Tell me which file to edit and how to rebuild it.
```

To build something of your own, copy the prompt for [an app](start.md) or [a website](../../@main/web/AUTHORING.md). Both have the agent check, test and verify its work.

## Choose where code goes

Write each part of an app in the first layer that can express it:

1. **Contract** (`app.contract`): views, state, actions, routes, types, HTTP sources, local collections and tests.
2. **TypeScript** (`app.ts`): logic that Contract cannot express, as one named export for each source. It runs on `ibex3` on iOS, Android, macOS and Linux, and as a browser module on the web. See [Call TypeScript from Contract](typescript.md).
3. **Rust**: deterministic games and simulations, codecs, and work that needs a Rust crate. See [Write a game](../../@main/game/GUIDE.md) and [Answer data requests in Rust](rust-data.md).
4. **A module**: a platform API that no layer above reaches. List an `@exact/*` package or your own `local/<name>` module under `packages` in `app.json`, with the `grants` it needs. See [Build an app-owned module](../../@main/modules/AUTHORING.md).

## Look up the language

`contract vocab` prints the [Contract lookup card](../../@main/contract/reference/CARD.md) with functions, tags, parts, common test steps, session commands and short how-tos. The [authored test reference](../../@main/contract/reference/docs/contract-grammar.md#authored-tests) lists every step and the commands that run it. Run `contract vocab <name>` for one function, tag, style or recipe, and `contract vocab --all` for every table. From the checkout, run it as `cargo run --locked -p contract -- vocab`.

## Drive the app

`exact open` starts a session for the `app.contract` in the current directory and keeps it under `.exact/`. Every later command reaches the same session. Name a host (`web` or `ios`) before the target to drive that host, or none for the session's own engine. With [the testing guide's counter](testing.md#write-a-test):

```sh
exact open /
exact press increment
exact show count
exact checkpoint
exact why count
exact close
```

- **Act:** [`press`](../../@main/cli/REFERENCE.md#press), [`type`](../../@main/cli/REFERENCE.md#type), [`back`](../../@main/cli/REFERENCE.md#back), [`scroll`](../../@main/cli/REFERENCE.md#scroll) and [`clock`](../../@main/cli/REFERENCE.md#clock) move the app forward and report the requests each turn released.
- **Move time:** `exact clock +5000` moves the session's engine by five seconds and runs the timers that come due, in order. `exact clock settle` goes to the next deadline: a task, a live read or the limit of a request. Name `web` or `ios` to move that app instead. An open web page also follows real time, so its timers run while you look at it. `exact clock web +5000` skips ahead from there. `Date`, relative times and the page's own timers move with it, and the page keeps the new time after a reload. CSS transitions and animations keep the browser's time.
- **Read:** [`show`](../../@main/cli/REFERENCE.md#show) prints the screen's or a node's text, [`style`](../../@main/cli/REFERENCE.md#style) a style value, and [`wait`](../../@main/cli/REFERENCE.md#wait) blocks until a node shows a text or a state holds.
- **Answer the network:** [`requests`](../../@main/cli/REFERENCE.md#requests) lists the requests the app is waiting on, and [`answer`](../../@main/cli/REFERENCE.md#answer) replies to one with a body file or a failure. A `fetch` in `app.ts` waits for its answer the same way, under the ticket of the call that made it. `app.ts` runs one call at a time, so a later call can send its request only when the earlier one has ended. A call to an `@exact/` package fails, because the session has no host to run it. `requests` names the operation. Give it a reply [in a test](testing.md#answer-a-source-or-module), or run the app on a host.
- **Explain:** [`why`](../../@main/cli/REFERENCE.md#why) names the turn and source line that set a state, node, request or style. [`record`](../../@main/cli/REFERENCE.md#record) prints what turns did, and [`inspect`](../../@main/cli/REFERENCE.md#inspect), [`provenance`](../../@main/cli/REFERENCE.md#provenance) and [`lookup`](../../@main/cli/REFERENCE.md#lookup) map nodes to source.
- **Return to a checkpoint:** [`checkpoint`](../../@main/cli/REFERENCE.md#checkpoint) prints where the session stands, and [`reopen`](../../@main/cli/REFERENCE.md#reopen) replays a fresh engine to an earlier checkpoint. A function in `app.ts` that was waiting for a reply there starts again, so answer its first request again.

A session keeps the app it compiled at its first `open`. After you edit the source or change a setting, run `exact close` and open it again.

To drive the files of one platform without its host, open with `--target`, as in `exact open / --target macos`. [Run the tests as another platform](testing.md#run-the-tests-as-another-platform) lists the platforms and what the option decides.

## Test and verify

Write tests in `app.test.contract` and run them with `exact test`. `exact verify` walks the app's screens, URLs and requests on its own. See [Test and verify an app](testing.md).

Before you report a change as done, `exact check` reports no errors, `exact test` reports 0 failed, and `exact verify` reports `verified (hostless)` or every unknown claim is explained. Then run the app on each host it ships to. `exact dev` serves it on the web, iOS, macOS and Linux. To press, type and take a picture of a Mac app from a command, [try it from a script](platforms/macos.md#try-the-app-from-a-script).

If an app builds but looks or acts wrong, find what you see in [Pitfalls](pitfalls.md) or [Game pitfalls](game-pitfalls.md).

## Check Contract over MCP

`exact-agent-mcp` is a local MCP server that type-checks Contract files with the compiler. Build it from the checkout:

```sh
cargo build --locked -p exact-agent-mcp
```

Add a stdio server to your MCP client that runs it on your app's directory:

```json
{
  "command": "/path/to/exact/target/debug/exact-agent-mcp",
  "args": ["dev-preflight", "/path/to/my-app"]
}
```

You can also start it with `exact dev-preflight [workspace_root]`, where the directory is the current one by default. The command runs the file that `EXACT_AGENT_MCP` names. If the variable is not set or names no file, the command looks for `exact-agent-mcp` beside `exact`, in `target/release` and `target/debug` of the current directory, and on `PATH`.

The server offers three read-only tools:

- `check` type-checks a file in the app's directory (`app.contract` by default) and returns its diagnostics.
- `check_source` type-checks unsaved source at a path, without writing it.
- `list_contract_files` lists the `.contract` files in the directory, 64 by default and at most 128.

It reads no file outside that directory and no source over 16,384 bytes, and a session answers at most 1,024 tool calls.

This server runs on your machine. To search these guides, use the docs site's own server.

## Declare tools in your app

A `tool` describes one of the root component's actions to an agent. A site built with `exact --static-web build` can offer its tools to the assistant of a browser that supports WebMCP. Before a `destroys` tool runs, the page asks the person to approve the call. You can also [export the descriptions](#export-the-tool-list).

`exact check web` checks the declarations. For a standalone iOS app, set `"minimumOS": "17.0"` or later in `host.ios`, add an `apple` object (such as `"apple": {"phrases": ["Add a note in ${applicationName}"]}` or `{}`) to each tool in `intents.tools`, and include `"apple"` if you set `doors`. The native build generates an App Intent for each tool and an App Shortcut for each one with `apple.phrases`. The intent runs the action once and returns a number if you specify `returns`. It can answer before a window opens. Calls share the same session until the first window takes it over. The session reads kept answers at startup and saves changed widget values and rows after each call. If startup cannot open a session without a window, the intent asks iOS to continue in the foreground. Save anything you need across launches because iOS can end the process between calls.

Use one window and a local action with one or more required arguments. The intent asks for unrestricted strings, finite numbers, safe integers or widget entities in action parameter order. Use `string` for free text. String enums are unsupported. For an entity, build the app with `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` so it saves widget rows. The app checks the ID against the current widget rows before running the action.

The action cannot navigate, show or hide a pane, send a mutation, refresh a resource or run an external command. Leave out recording controls, custom widget bundles, signed plan updates (`delivery.json`) and the `destroys` and `available when` clauses. Run `exact check ios` before building.

If the tool's `fails when` condition is true after the action, the intent reports an error even if the tool has no `returns` clause.

These settings in the tool's `intents.tools` entry are optional:

- `parameters.<name>.prompt` is the question Siri asks when the value is missing.
- `"openOnFailure": true` under `apple` offers to open the app when the `fails when` condition is true after the action. The tool must declare `fails when`.
- `systemImage` under `apple` names the SF Symbol of the App Shortcut. It needs at least one phrase in `phrases`.

`exact check` refuses tools for macOS, Android, Linux and Windows (`table.tools`). In an app for those hosts, leave out the `tool` lines with their clauses and the `intents` entry in `app.json`.

```contract
routes nav:
  home "/" render=build

component App:
  state items: string[20] = []
  state lastFailed = false
  tool listItems reads "The shopping list, one item per line." = listItems
    returns items.join("\n")
  tool addItem writes additive closed "Add an item. Fails for an empty name." = addItem
    returns `${items.length} on the list`
    fails when lastFailed
    available when items.length < 20
  tool clearList destroys "Remove every item." = clearList
    available when items.length > 0
  action listItems
  action addItem(name: string, aisle: enum<"produce", "dairy", "other">, quantity: number):
    let refused = name.trim() == ""
    lastFailed = refused
    if !refused:
      items = items.concat([`${quantity} × ${name.trim()} (${aisle})`])
  action clearList:
    items = []
  view:
    main:
      text "Shopping" role="heading" aria-level=1
      for item, i in items key=i:
        text item
```

- After the name, write `reads`, `writes` or `destroys`. Only `writes` takes `additive` (a write that never overwrites). Use `idempotent` if repeating the call changes nothing and `closed` if the tool touches only the app's data.
- `returns` is the answer to the caller. `fails when` is true after the action if it failed. `available when` is false while the tool cannot be called. Write them in this order.

Give each tool a title under `intents.tools` in `app.json`. Here is the complete file for the shopping list.

```json app.json
{
  "name": "Shopping",
  "app": { "id": "com.example.shopping", "name": "Shopping" },
  "intents": {
    "tools": {
      "listItems": { "title": "List Items" },
      "addItem": {
        "title": "Add Item",
        "parameters": {
          "name": { "title": "Name", "description": "The item to buy." },
          "aisle": { "title": "Aisle" },
          "quantity": { "title": "Quantity", "type": "integer" }
        }
      },
      "clearList": {
        "title": "Clear List",
        "doors": ["apple", "web"],
        "confirm": { "message": "Remove every item from the list?" }
      }
    }
  }
}
```

The `doors` list on each entry selects which exports include that tool. It defaults to `["apple", "android", "web"]` for `reads` and `writes`, and to `["apple"]` for `destroys`. A tool with no entry has no doors.

To offer a `destroys` tool on the web, set `doors` to `["web"]` or `["apple", "web"]` and add `confirm`, as `clearList` does above. The `android` door refuses these tools.

- `confirm.message` is required. Write what the tool deletes.
- `confirm.cancel` labels the button that declines the call. It defaults to "Cancel".

If the tool is available and the arguments are valid, the page shows an alert with the message, the call's arguments and two buttons. The action runs only after the person presses the button labeled with the tool's `title`. If the person refuses, or the page cannot ask, the action does not run.

A site built with `exact --static-web build` offers its `web` tools to the browser's assistant through [WebMCP](https://webmachinelearning.github.io/webmcp/). Chrome has it behind `chrome://flags/#enable-webmcp-testing`. A call runs the action as a press does and answers an object with its `outcome`, the `value` of `returns` and a `message`. An argument of the wrong type is refused and changes nothing. A page over plain `http` has no tools, except on `localhost`.

### Export the tool list

`exact-agent-mcp manifest <app-dir>` prints the routes, query parameters (`query_params`), shapes and `tools` the app declares, as JSON. Add `--projection <name>` for the form one kind of caller takes:

```sh
exact-agent-mcp manifest /path/to/my-app --projection webmcp
```

| Projection | What it prints |
| --- | --- |
| `manifest` | Everything the app declares. This is the default. |
| `public` | The routes, query parameters, tools with the `web` door and shapes those tools use. A `destroys` tool with that door is included with its `confirm` object. |
| `webmcp` | The same tools as a list. Each entry has a `tool` field with the name, description, schemas and hints the site registers with [WebMCP](https://webmachinelearning.github.io/webmcp/). For a `destroys` tool, `confirm` sits beside `tool`. |
| `apple` | The tools with the `apple` door. |
| `android` | The tools with the `android` door. It leaves out `destroys` tools. |
| `mcp` | The five tools and three resources of an [operations server](#serve-operations-from-a-rust-program), and counts of what the app declares. |

To publish the `public` form with a site, add `--agent-manifest` to its build. It writes `.well-known/exact-agent.json` beside the pages:

```sh
exact --static-web build . --out dist --agent-manifest
```

### Serve operations from a Rust program

`McpSession` in the `exact-agent-mcp` crate is an MCP server that you build into your own Rust program. It runs operations and queries you register in Rust. It does not run the Contract actions listed in the manifest. An agent can try a write, see what would change and then ask to commit it. The crate is unpublished, so use a path dependency on `agent/mcp` in the checkout.

Implement `OperationHost` for your data:

| Method | What it does |
| --- | --- |
| `snapshot` | Returns a read-only view of the data. |
| `approve` | Asks a person to accept a change, given the values before and after. Return `Err` to refuse. |
| `commit` | Applies the accepted change in one step. |
| `query` | Runs one of your declared reads. |

Create the session with `McpSession::new(manifest, policy, delegate_id, host)`, add each write with `register_operation` and each read with `register_query`, then call `session.serve_stdio(std::io::stdin().lock(), std::io::stdout().lock())`. See the [in-memory host and session](https://github.com/expo/exact/blob/main/agent/mcp/tests/mcp.rs) for a working example.

The policy limits which collections an operation can use and how many rows it can change. It can also require a receipt from `dry_run` before a write. `redact_field` hides a field's value in `dry_run` and `query` results.

The agent sees five tools:

- `describe` lists the operations and queries.
- `probe` tries up to 32 sets of arguments and says which would work.
- `dry_run` shows what one operation would change and returns a receipt.
- `invoke` evaluates the operation and asks `approve` before committing changes.
- `query` reads up to 64 rows at a time.

A session allows 1,024 calls, 64 commits, 256 changed rows and 1,024 changed fields. Change those limits with `set_session_budget`. `audit_log` and `commit_audit_log` return the latest calls and commits to your program, and the agent cannot read them.

### Serve an open Mac app over HTTP

A Mac app with a native store can serve MCP clients that connect while it is open, several at once. Grant the listener in `app.json` with the URL that clients will use. Choose a port from 1024 to 65535.

```json
{
  "host": {
    "macos": { "store": true, "mcpHttp": "http://localhost:7391/mcp" }
  }
}
```

Nothing listens until `store.rs` asks. Open the listener once, with the text of `app.json` and a token, and keep the handle for as long as clients may connect:

```rust
let token = LocalMcpHttp::new_token()?;
let server = LocalMcpHttp::bind(include_str!("app.json"), &token, move |cancelled| {
    ask_the_user(cancelled).then(|| new_session())
})?;
```

The function runs for each new client, one at a time. Return a new `McpSession`, or `None` to refuse. Call `cancelled(wait)` while you wait for an answer, and return `None` when it returns `true`. Dropping the handle closes the listener.

To name the client in your question, or to accept a file inside a message, open the listener with options:

```rust
let server = LocalMcpHttp::options(include_str!("app.json"), &token)
    .max_message_bytes(24 * 1024 * 1024)
    .bind(move |client, cancelled| {
        ask_the_user_about(&client.name, cancelled).then(|| new_session())
    })?;
```

`client.name` and `client.version` are what the client says about itself, and any program can claim any name. The limit is 65,536 bytes unless you set it, and at most 67,108,864. Set what your largest operation needs, because the app holds up to 16 messages at once.

To show which object a call acts on, name the argument that identifies it with `session.set_subject("renameNote", "id")`. Its value is then the `subject` of the `ApprovalRequest` and of the entry in `audit_log()`.

Give the client the URL that `server.url()` returns, which can differ from the one in `app.json`, and the token, which it sends as `Authorization: Bearer <token>`. Other accounts on the Mac can reach the port, so keep the token where they cannot read it, such as the Keychain. The listener refuses requests from web pages, requests without the token and messages over the limit.

`store.rs` reaches `LocalMcpHttp` through the Rust library that `rust.module.package` names, which must depend on `exact-agent-mcp` and export it. App Sandbox blocks a listener unless the app is signed with `com.apple.security.network.server`.

## Search these docs

An agent can search the docs without a checkout or a key:

- **MCP:** `https://exact.expo.dev/mcp` is a read-only server with the tools `search_docs`, `get_page_markdown`, `get_page_info`, `get_site_overview` and `list_sections`. To read part of a long page, call `get_page_info` for its headings, then `get_page_markdown` with a heading's `section`. The server card, `https://exact.expo.dev/mcp/server-card`, lists the protocol versions it supports.
- **HTTP:** `https://exact.expo.dev/ask` answers a keyword search with up to 10 matching sections as JSON, in the [NLWeb](https://github.com/nlweb-ai/website/blob/main/NLWEBSPEC.md) format. Every word except English stop words must match, so send keywords rather than long questions.
- **WebMCP:** in a browser that supports `document.modelContext`, each page offers the tools `search_docs`, `get_page_markdown`, `get_page_info`, `get_site_overview`, `list_sections` and `navigate_page`.

```sh
curl -fsSL 'https://exact.expo.dev/ask?query=haptics'
```

The [agent catalog](https://exact.expo.dev/.well-known/ai-catalog.json) lists the server card, `/ask`, the agent guides and the Markdown indexes. `/.well-known/ard.json` serves the same file.

## Markdown pages

Add `.md` to a page URL or request Markdown directly.

```sh
curl -fsSL -H 'Accept: text/markdown' https://exact.expo.dev/docs/start
```

## llms.txt

[The guide index](https://exact.expo.dev/llms.txt) links to the latest Markdown pages. Use it to find a guide by topic.

## sitemap.md

[The sitemap](https://exact.expo.dev/sitemap.md) includes summaries, modification dates and prerequisites.

## Terminal lookups

After [installing the CLI](start.md#install-exact), run `exact help` to list its commands. Use `exact help build` to inspect build options, `exact ops build --json` for schemas and `exact explain` followed by a diagnostic ID to look up an error.

## Feedback

Check `exact feedback status` before recording any notes. Respect the user's settings. Review notes locally with `exact feedback preview` and ask before sending anything. See the [command reference](../../@main/cli/REFERENCE.md#feedback).
