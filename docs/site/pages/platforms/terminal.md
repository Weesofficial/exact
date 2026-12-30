# Develop and build for the terminal

A terminal app draws its views as text in character cells and runs its TypeScript in Exact's own runtime. `exact tui dev` runs it with live reload, and `exact tui build` packs it into one executable.

## Install the runner

On a Mac or Linux computer, follow [Install Exact](../start.md#install-exact), then install the terminal runner from the clone.

```sh
cargo install --locked --path host/tui-stub
```

This installs `exact-tui-build` and `exact-tui-stub` beside `exact`, where `exact tui` looks for them. `exact setup` does not check the terminal.

## Write a terminal app

A terminal app has its own Contract file, `terminal.contract`, and a TypeScript file, `app.ts`, for its data. Sizes are in character cells: `ch` for columns and `lh` for rows.

```contract
component App:
  resource greeting = hello() as shape string
  view:
    column padding="1lh 2ch" border="1px solid" border-radius=1:
      text greeting
```

```ts
export function hello(): string {
  return "Hello from the terminal";
}
```

A terminal can only draw some styles. The terminal compiler refuses the rest with these IDs:

- `terminal-length`: a length that is not `Nch`, `Nlh`, a percentage, `auto` or 0. A bare number means pixels.
- `terminal-refused`: a style a terminal cannot draw, such as `opacity`, `font-size`, `transform` or `box-shadow`.
- `terminal-tag`: an element a terminal cannot show: `canvas`, `video`, `audio`, `iframe`, `svg` or `picture`.

## Run and build it

```sh
exact tui dev terminal.contract app.ts
exact tui build terminal.contract app.ts -o my-app
./my-app
```

`exact tui dev` takes over the terminal and reloads in place after you save either file, then shows `Reloaded gen 1` and the time the reload took. Pass `--mode inline` to draw below the prompt and keep the terminal's scrollback, instead of the default full screen. Press Ctrl+C to quit. `exact tui build` writes one executable at the `-o` path.

## Read what a person types

A terminal app reads text with `input`, as other apps do. An exported function in `app.ts` answers a `resource` or a `send`, and `tui.invalidate` asks for a resource again. This app keeps a list and adds a line to it when you press Enter:

```contract
type Ack = { ok: bool }

component App:
  resource items = getItems() as shape string[]
  mutation added as shape Ack
  state draft = ""

  action write(value: string):
    draft = value
  action onKey(key: string):
    if key == "Enter" && draft != "":
      send added = addItem(draft)
      draft = ""

  view:
    column padding="0 1ch":
      for item in items key=item:
        text `- ${item}`
      row gap="1ch":
        text ">"
        input value=draft input=write keydown=onKey flex=1 aria-label="New item"
```

```ts
const store = tui.hot.state("items", () => ({ items: ["Milk"] }));

export function getItems(): string[] {
  return store.items;
}

export function addItem(item: string): { ok: boolean } {
  store.items = [...store.items, item];
  tui.invalidate("getItems");
  return { ok: true };
}
```

`tui.hot.state` keeps its value when `exact tui dev` reloads `app.ts`, so an edit does not empty the list. The second argument makes the first value. In a built app it runs once, at launch. To stop a timer before the next version starts, pass a function to `tui.hot.dispose`.

## Add keyboard shortcuts

`aria-keyshortcuts` on a button presses it from the keyboard. Write the modifiers in any order and the key in either case. `Mod` is Control in a terminal app, also on a Mac:

```contract
component App:
  state saved = 0
  action save:
    saved = saved + 1
  view:
    column padding="0 1ch":
      button "Save" press=save aria-keyshortcuts="Mod+S"
      text `Saved ${saved} times`
```

While a text field has the focus, only Escape and shortcuts with Control or Meta press a button.

Your app can disable or remove that field, for example to ask a question. Nothing has the focus then. A disabled field gets it back when it works again. To move on to another field, call `focus("id")`.

Until the person stops typing for half a second, Enter, Space and shortcuts such as `1` press nothing, so the rest of a sentence cannot answer the question. Escape, Tab and shortcuts with Control or Meta work at once. When a wrong answer does harm, use a shortcut that typing does not produce, such as `Control+Y`.

An element can also hear keys itself, with [`keydown`](../interactions.md#keyboard). A key goes from the focused element out to the page, or to the page when nothing has the focus:

- An action that takes only the key's name keeps the key from the elements around it.
- An action that takes the `KeyboardEvent` or calls `preventDefault()` lets it go on.
- `stopPropagation()` ends the key's way there. Call it when a row and the page around it run the same action.

An open dialog keeps keys from the page behind it.

Which keys reach the app depends on the terminal. Exact asks for the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/), which reports each modifier. A terminal without it has these limits:

- Control+Shift+S arrives as Control+S, and presses the button for `Control+S`.
- Control+I arrives as Tab, Control+M as Enter, Control+H as Backspace and Control+[ as Escape.
- Command, the `Meta` modifier, usually does not arrive.

A terminal can also keep a key for itself, such as Command+S for its own menu. Give each action a shortcut that every terminal reports, such as `Control+S` or a single letter, and list others after it: `aria-keyshortcuts="Control+S Meta+S"`.

## Control reloads

`exact tui dev` accepts these flags:

| Flag | What it does |
| --- | --- |
| `--mode inline` | Draws below the prompt instead of filling the screen |
| `--profile <auto\|cli\|crypto\|net>` | Selects the runner by what it supports. `auto`, the default, means `net` here, so you can add network calls without a restart. `net` looks for `exact-tui-stub-dev-net` first and the others for `exact-tui-stub-dev`; each falls back to the other, then to the runners of [`exact tui build`](#package-files-and-types) |
| `--target <name>` | Looks for the runner in the folder of this name, such as `linux-x64` or `macos-arm64` |
| `--bundler <auto\|native\|bun>` | Selects the TypeScript bundler (`auto` uses the built-in one, also for `node_modules`, and falls back to Bun for imports it cannot resolve and for cyclic imports; `native` never runs Bun; `bun` always uses `Bun.build`) |
| `--stub <path>` | Uses this copy of `exact-tui-stub` as the runner. Without `--no-watch`, it must be built with the `dev-reload` feature, as `cargo install` does |
| `--reload manual` | Holds each edit until you press Ctrl+Alt+R |
| `--debounce-ms <ms>` | Waits this many milliseconds after a file change before recompiling (default `80`) |
| `--overlay errors-only` | Hides normal reload messages while still showing error and rollback banners |
| `--overlay off` | Hides all automatic overlays, including error banners (`Ctrl+Alt+D` still opens them) |
| `--emit-dts <file>` | Writes the types that `terminal.contract` expects from `app.ts` |
| `--watch <path>` | Also reloads when this file or directory changes (repeatable) |
| `--kernel <name>=<path.ibx.ts>` | Replaces a part of the terminal renderer with this file and reloads it on each change. The only name is `raster`, which draws pixels as characters. The file cannot import other files. Cannot be combined with `--no-watch` |
| `--no-watch` | Runs the app without watching its files |
| `-- <arguments>` | Passes the rest of the line to the app |

If a new version fails as it starts, the last working one returns and shows the error. Ctrl+Alt+D shows the details, and Ctrl+Alt+Z goes back one version.

The [terminal harness](../terminal-harness.md) is a larger terminal app. It edits its own files while it runs and keeps TypeScript values across reloads with `tui.hot.state`.

## Package files and types

`exact tui build` accepts these flags:

| Flag | What it does |
| --- | --- |
| `-o <path>`, `--outfile <path>` | Required output path for the packaged executable |
| `--mode inline` | Makes the built app draw below the prompt |
| `--profile <auto\|cli\|crypto\|net>` | Selects the runner by what it supports. `auto`, the default, picks `net` when the app uses `tui.serve`, network or SQLite APIs, and `crypto` otherwise. `net` looks for `exact-tui-stub-net` first and the others for `exact-tui-stub`; each falls back to the other runner |
| `--target <name>` | Builds for another system, such as `linux-x64` or `macos-arm64`, from a runner you put in `$EXACT_TUI_STUBS_DIR/<name>/` |
| `--bundler <auto\|native\|bun>` | Selects the TypeScript bundler, as for [`exact tui dev`](#control-reloads) |
| `--embed <path>` | Adds a file or directory to the executable. Use `--embed <path>=<mount>` to pick its mount path, and repeat for more |
| `--emit-dts <file>` | Writes the types that `terminal.contract` expects from `app.ts` |
| `--stub <path>` | Uses this copy of `exact-tui-stub` as the runner |
| `--snapshot` | Runs the top-level code of `app.ts` at build time and stores the result, so the app does not run it at launch |
| `--no-gzip` | Stores the app and its embedded files uncompressed |
| `--no-minify` | Turns off minification when Bun bundles the app |
| `--no-lockdown` | Lets code change built-in objects such as `Array.prototype`, which some packages need |

`app.ts` reads an added file under `/$ibex/`, by the file's own name. For example, after `--embed note.txt`:

```ts
import { readFileSync } from "node:fs";

export function readNote(): string {
  return readFileSync("/$ibex/note.txt", "utf8");
}
```

## Environment variables

| Variable | What it sets |
| --- | --- |
| `EXACT_TUI_BUILD` | The `exact-tui-build` that `exact tui` runs. If it is not set or names no file, `exact tui` looks beside `exact`, in the build folders of an Exact checkout and on `PATH` |
| `EXACT_TUI_STUB` | The runner to use when `--stub` is not given. If it names no file, `exact tui` searches as if it were not set |
| `EXACT_TUI_STUBS_DIR` | The first folder to search for a runner: its `<name>` folder with `--target <name>`, then the folder itself. `IBEX_STUBS_DIR` is used when this is not set |
