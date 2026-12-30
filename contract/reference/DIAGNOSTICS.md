# Compiler diagnostic reference

For a [`check.finding`](../../diag/REFERENCE.md#check.finding) message such as `[type-unknown-name] unknown name`, look up the ID in brackets, or run `exact explain type-unknown-name` to read its entry in the terminal. In the output of `contract build app.contract --json`, look for the `id` field. If `exact check` reports the ID directly, as it does for `analyze-read-after-assign`, see the [diagnostic reference](../../diag/REFERENCE.md#compiler).

This reference is generated from `contract/corpus/rejects.txt`, `contract/corpus/warnings.txt` and the compiler's source. An entry with an example shows the first program for that ID and the report from compiling it or baking its first frame. The report includes the line and column when available. For other IDs, the reference shows the messages it can extract from the compiler source. Each `…` stands for a value from your program. Some messages appear only in the compiler output.

Choose a section by ID prefix.

- [Syntax A to K](#syntax-a-to-k): `syntax-a*` to `syntax-k*`
- [Syntax L to Z](#syntax-l-to-z): `syntax-l*` to `syntax-z*`
- [Types A to L](#types-a-to-l): `type-a*` to `type-l*`
- [Types M to R](#types-m-to-r): `type-m*` to `type-r*`
- [Types S to Z](#types-s-to-z): `type-s*` to `type-z*`
- [Analysis](#analysis): `analyze-*`
- [Routes](#routes): `route-*`
- [Lowering A to C](#lowering-a-to-c): `lower-a*` to `lower-c*`
- [Lowering D to L](#lowering-d-to-l): `lower-d*` to `lower-l*`
- [Lowering M to R](#lowering-m-to-r): `lower-m*` to `lower-r*`
- [Lowering S to Z](#lowering-s-to-z): `lower-s*` to `lower-z*`
- [Imports and blocks](#imports-and-blocks): `contract-*`
- [First frame](#first-frame): `bake-*`
- [App manifests](#app-manifests): `manifest-*`, `app-*`, `grant-*`, `intents-*`, `module-*`, `quick-actions-*`, `search-index-*`, `strings-*`
- [Hosts and targets](#hosts-and-targets): `android-*`, `character-range-*`, `event-field-*`, `event-stream-*`, `focus-*`, `ios-*`, `mouse-*`, `ndjson-*`, `orientationlock-*`, `page-platform-*`, `permission-*`, `screenshot-*`, `send-key-*`, `share-*`, `style-undrawn`, `surface-*`, `target-*`, `unbounded-*`, `warn-*`, `web-plan-*`
- [Design files](#design-files): `forma-*`
- [Data and sources](#data-and-sources): `data-*`, `source-*`, `call-*`
- [Widgets, watch and terminal](#widgets-watch-and-terminal): `snapshot-*`, `watch-*`, `terminal-*`
- [Previews, assertions and tools](#previews-assertions-and-tools): `preview-*`, `assert-*`, `tool-*`, `fmt-*`, `lean-*`, `migrate-*`

## Syntax A to K

### `syntax-app-unknown-root`

```text
`app …` names no component declared in this file
```

### `syntax-bad-dedent`

```contract
component A:
  view:
    if x:
      text "a"
   text "b"
```

```text
5:1 [syntax-bad-dedent] indentation does not match any enclosing level
```

### `syntax-bad-escape`

```contract
component A:
  view:
    text "a\
```

```text
3:10 [syntax-bad-escape] a `\` ends the line, escaping nothing; a string accepts \n \t \" \\ \` \$ and \u{…}, a Unicode code point in hex (`\u{2011}`, `\u2011`)
```

### `syntax-bad-number`

```contract
type Row = { x: number = 1e400 }
component App:
  view:
    text "ok"
```

```text
1:26 [syntax-bad-number] `1e400` is too large for a number, whose largest is about 1.8e308
```

### `syntax-call-ambiguous`

```contract
component App:
  state scheme = "light"
  action setScheme(s: string):
    scheme = s
    setScheme(s)
  view:
    button press=setScheme("dark") testId="dark":
      text scheme
```

```text
5:5 [syntax-call-ambiguous] `setScheme()` names both a host command and action `App.setScheme`. Rename the action and update its bindings. Call the renamed action to invoke it; keep `setScheme()` to invoke the host command
  3:3: the action `setScheme` is declared here
```

### `syntax-call-cycle`

```contract
component A:
  state n = 1
  action go:
    n = 2
    go()
  view:
    button press=go:
      text "a"
```

```text
5:5 [syntax-call-cycle] calling `go` comes back to an action already on the way: go → go; an action never calls itself, directly or through others
```

### `syntax-call-size`

```text
`…` expands past the limit of … ….
`…` expands to … …. The limit is ….
```

### `syntax-call-target`

```contract
component App:
  state n = 1
  view:
    Child(cb=n + 1)
component Child:
  props:
    cb: action
  state m = 0
  action go:
    cb()
  view:
    button press=go:
      text "a"
```

```text
4:14 [syntax-call-target] `cb` is called by an action, so it must name an action, as `cb=act` or `cb=act(args)` does
```

### `syntax-callback-view`

```contract
component A:
  resource xs = xs() as shape string[]
  view:
    text xs.map(x => text x).join("")
```

```text
4:22 [syntax-callback-view] a callback returns one value, not a view node: repeat children with `for x in xs key=x.id` under their parent
```

### `syntax-case-arrow`

```contract
component App:
  state n = 0
  state found: number? = none
  action pick:
    match found:
      case some(r) => n = r
      case none => n = 0
  view:
    button "go" press=pick
```

```text
6:20 [syntax-case-arrow] a block `match` takes no `=>`: end the line at `case some(r)` and write its statements on the indented lines under it; `=>` is the inline `match`'s, which is a value: `x = match subject { case some(v) => v, case none => 0 }`
```

### `syntax-child-request-place`

```contract
component App:
  view:
    column:
      for id in [1, 2] key=id:
        if id == 1:
          Row()
component Row:
  resource title = read() as shape string
  view:
    text title
```

```text
6:11 [syntax-child-request-place] `Row` cannot own a read here. Keep it mounted for the whole row of one nonvirtualized `for`, or declare the resource in the root and pass its value as a prop.
```

### `syntax-child-request-state`

```contract
component App:
  view:
    column:
      for id, i in [1, 2] key=i:
        Row(id=id)

component Row:
  props:
    id: number
  resource name = getName(id) as shape string
  view:
    text name
```

```text
10:3 [syntax-child-request-state] Row resource `name` needs a key and inputs from the row item or the root. Use the item instead of the row index or another row answer.
```

### `syntax-children-without-slot`

```contract
component App:
  view:
    column:
      children
```

```text
4:7 [syntax-children-without-slot] `children` belongs in a component that declares `slot`
```

### `syntax-chrome-field`

```text
unknown `chrome` field `…`: expected `title`, `tab-bar`, `bar`, or `scroll-edge`
```

### `syntax-chrome-value`

```text
`scroll-edge` expects `primary`
```

### `syntax-collection-authority`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id shared:
  order (id)
component Notes:
  view:
    text "ok"
```

```text
5:31 [syntax-collection-authority] this collection requires `origin` authority, or `from <source>()` for a declared source's rows
```

### `syntax-collection-key`

```text
a collection key has one field (`key a`) or two (`key (a, b)`)
use two distinct key fields, not `(…, …)`
write a single key without parentheses: `key …`
```

### `syntax-collection-operation`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.update("a")
  view:
    text "ok"
```

```text
9:17 [syntax-collection-operation] use `add`, `put`, `set` or `remove`
```

### `syntax-collection-order-field-count`

```contract
type Note = {
  id: string,
  updatedAt: number,
  title: string,
}
collection notes: Note key id origin:
  order (id, updatedAt desc)
component Notes:
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for n in notes:
        row height=48:
          text n.title
```

```text
7:12 [syntax-collection-order-field-count] order by one field: write `order (field)` or `order (field asc)` or `order (field desc)`
```

### `syntax-collection-order-key`

```contract
type Note = {
  id: string,
  updatedAt: number,
  title: string,
}
collection notes: Note key id from fetchNotes():
  order (id desc)
component Notes:
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for n in notes:
        row height=48:
          text n.title
```

```text
7:10 [syntax-collection-order-key] order the collection by its key: `order (id)`
```

### `syntax-collection-partition`

```text
only an `origin` collection declares `partition account keep-sealed` in this slice
partition … `…` is unavailable: use `partition account keep-sealed` in this slice
```

### `syntax-collection-write-cycle`

```contract
type Note = {
  id: string,
}
collection notes: Note key id origin:
component Notes:
  action add:
    add()
    write notes.add(Note(title=draft))
```

```text
8:5 [syntax-collection-write-cycle] a recursive call reaches this write; move the write to a bounded action
```

### `syntax-color-profile-name`

```contract
color-profile brand src="a.icc"
component App:
  view:
    column
```

```text
1:15 [syntax-color-profile-name] a color profile's name is a dashed ident, as CSS's: `--brand`, found `brand`
```

### `syntax-commit-text-range`

```contract
component App:
  state saved: TextRange? = none
  mutation result as shape RangeResult
  action insert:
    match saved:
      some(range):
        send result = commitTextRange(range, "Buy milk")
      none:
        saved = none
  view:
    button "Insert" press=insert
```

```text
7:39 [syntax-commit-text-range] Write `commitTextRange(range=saved, replacement=some(text))`, or `replacement=none` to only check the range. To include surrounding text, give both `start=` and `end=`.
```

### `syntax-continuation-indent`

```contract
component A:
  view:
    column gap=8:
      text "a"
    width=40
```

```text
5:5 [syntax-continuation-indent] `width=` continues an element's attributes only on a line indented deeper than the element's; a child begins with a tag or component name
```

### `syntax-contract-block`

```contract
component A:
  contract:
    has text "first"
  view:
    text "a"
```

```text
2:3 [syntax-contract-block] a component's `contract` section is not part of Contract: write the assertions as `test` blocks in `app.test.contract`
```

### `syntax-derive-depth`

```text
derives in `…` expand more than … levels deep: shorten the chain or lift shared derives to the parent
```

### `syntax-derive-size`

```text
derives in `…` expand past … expressions: reduce repeated conditional reads or lift shared derives to the parent
```

### `syntax-duplicate-attr`

```contract
routes nav:
  home "/"
  chooser "/chooser" modal detents="large" android.detents="medium":
    android.detents="large"
component App:
  view:
    text "a"
```

```text
4:5 [syntax-duplicate-attr] duplicate `android.detents=` attribute on route `chooser`
```

### `syntax-duplicate-declaration`

```contract
component A:
  props:
    a: string
  props:
    b: string
  view:
    text "a"
```

```text
4:3 [syntax-duplicate-declaration] component section `props` is declared twice; first declared at 2:3
```

### `syntax-else-keyword`

```contract
component A:
  state n = 0
  action a:
    if n > 0:
      n = 1
    else when n < 0:
      n = 2
  view:
    text "a" press=a
```

```text
6:10 [syntax-else-keyword] write `elif`
```

### `syntax-empty-block`

```contract
component A:
  view:
    if true:
    text "always"
```

```text
3:5 [syntax-empty-block] `if` needs a non-empty indented body
```

### `syntax-empty-component`

```text
a component needs a body
```

### `syntax-enum`

```contract
enum Status =
  | *"uploaded"
  | draft
```

```text
3:5 [syntax-enum] shorthand `enum` members must be quoted strings (e.g. `enum Sort = *"featured" | "price-asc"`)
```

### `syntax-enum-empty`

```text
`enum …` must declare at least one variant
```

### `syntax-enum-match`

```text
`match` must have at least one case
expected a `match` case, found …: write `some(x)` or `none` for an option, a name for an enum or a resource, a quoted string, or `_`; compare any other value with `==`
expected a string literal pattern, found …
```

### `syntax-enum-variant`

```text
enum variant `…` must start with an uppercase letter
```

### `syntax-expected`

```contract
component App:
  state s = ""
  view:
    text "hi" bind=s
```

```text
4:15 [syntax-expected] `bind=` on `text` requires an `input`, `textarea`, `select`, virtualized `list` or `dialog`
```

### `syntax-expected-attr`

```contract
component A:
  view:
    text "a":
      width=40 "b"
```

```text
4:16 [syntax-expected-attr] a continued attribute line holds `name=value` pairs only, found a string
```

### `syntax-expected-declaration`

```contract
type S = {
  a: string,
}
whatever
```

```text
4:1 [syntax-expected-declaration] expected `routes`, `font`, `sound`, `type`, `enum`, `data`, `style`, `decoration`, `atom`, `keyframes`, `timeline`, `color-profile`, `theme`, `fn`, `source`, `use`, `component`, or `members`, found `whatever`
```

### `syntax-expected-expression`

```contract
fn gone() -> number =
```

```text
1:22 [syntax-expected-expression] a fn's expression starts on its `=` line; a long one is wrapped in parentheses opened there, `= (…`, with the rest of it on the lines under it
```

### `syntax-expected-name`

```contract
component
```

```text
1:10 [syntax-expected-name] expected a name, found end of line
```

### `syntax-expected-newline`

```contract
component App:
  state n = 0
  state m = 0
  derive doubled = n * 2
  action show(value: number):
    m = value
  action increment snapshot:
    let prior = doubled
    n = n + 1
    show(doubled)
  view:
    button "go" press=increment
```

```text
7:20 [syntax-expected-newline] expected end of line, found `snapshot`
```

### `syntax-expected-node`

```text
expected a view node, found …
```

### `syntax-expected-path`

```text
expected a file path in quotes, found …
expected a relative file path in quotes after `from`, found …
expected the members file's path in quotes, like `members "./composer.contract"`
```

### `syntax-expected-section`

```contract
component App:
  state n = 0
    view:
      text "a"
```

```text
3:1 [syntax-expected-section] expected a section, found an indented block
```

### `syntax-expected-statement`

```contract
component A:
  state on = false
  action play:
    on = true
  action toggle:
    play
  view:
    button "t" press=toggle
```

```text
6:5 [syntax-expected-statement] write `play()` to call the action or command `play`; a name alone is not a statement (`play = expr` assigns a state)
```

### `syntax-expected-step`

```contract
test "t":
  jump "a"
component A:
  view:
    text "a"
```

```text
2:3 [syntax-expected-step] expected `tap`, `scroll`, `type`, `burst`, `pick`, `clock`, `fold`, `rotate`, `keyboard`, `await`, `resize`, `reload`, `close`, `back`, `screenshot`, `remember layout`, `remember screenshot`, `defer send`, `release send`, `defer fetch`, `release fetch`, `defer call`, `release call`, `emit`, `defer emit`, `release emit`, `prefer`, `request`, `expect`, or a launch line (`size`, `stored`, `epoch`, `time-zone`, `locale`, `seed`, `fresh`, `before data`), found `jump`
```

### `syntax-expected-string`

```contract
test "t":
  expect mediasession title == none
```

```text
2:32 [syntax-expected-string] expected a string in quotes, found `none`
```

### `syntax-expression-depth`

```contract
component A:
  derive d = (((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1)))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))
  view:
    text "a"
```

```text
2:78 [syntax-expression-depth] expressions nest more than 64 deep here: name the inner ones with `derive`
```

### `syntax-font-faces`

```text
`font "…"` needs at least one face
```

### `syntax-font-weight`

```contract
font "Bad":
  1001 = "assets/Bad.ttf"
```

```text
2:3 [syntax-font-weight] font face weight `1001` is not a whole number from 1 to 1000
```

### `syntax-forget-name`

```contract
component A:
  state start = 1
  state count = start + 1 persist
  action reset(start: number):
    forget count
  view:
    button count.toString() press=reset(2)
```

```text
5:12 [syntax-forget-name] the initial value of `count` reads `start`, which is another value in `reset`. Rename it in the action
```

### `syntax-forget-target`

```contract
component A:
  state units = "C"
  action reset:
    forget units
  view:
    button units press=reset
```

```text
4:12 [syntax-forget-target] `forget` removes a kept value; `units` is not kept. Assign its initial value
```

### `syntax-fragment-cycle`

```contract
component App:
  fragment loopA(n: number):
    loopB(n=n)
  fragment loopB(n: number):
    loopA(n=n)
  view:
    loopA(n=1)
```

```text
5:5 [syntax-fragment-cycle] local fragment `loopA` calls itself recursively; fragments must be acyclic
```

### `syntax-heading-level`

```text
an `…` is a heading of level …: drop its `…`, or write `text … role="heading" aria-level=…` for a level the app computes
```

### `syntax-id-carrier`

```text
`Id` carrier must be `string` or `number`, found `…`
```

### `syntax-inline-copies`

```contract
component App:
  state on = false
  view:
    column:
      Wrap(on=on):
        Wrap(on=on):
          Wrap(on=on):
            Wrap(on=on):
              Wrap(on=on):
                Wrap(on=on):
                  Wrap(on=on):
                    text "leaf"
component Wrap(on: bool):
  slot
  view:
    column role="group" aria-label="wrap":
      if on:
        children
        children
      else:
        children
        children
```

```text
12:21 [syntax-inline-copies] The page holds more than 4096 copies of this, because the calls around it draw `children` at several places: `Wrap`. Draw `children` at one place in each and put the conditions on what surrounds it
```

### `syntax-inline-depth`

```text
component `…` nests too deeply (a cycle?)
component `…` uses itself…: a component cannot recurse; draw a tree's levels as rows of a `for` over its flattened list
inlined views nest more than 256 sites deep
```

### `syntax-json-depth`

```text
a JSON value nests more than … levels deep
```

### `syntax-keyframe-selector`

```contract
keyframes grow:
  halfway opacity=1
component A:
  view:
    text "a"
```

```text
2:3 [syntax-keyframe-selector] a keyframe starts with `from`, `to` or a percentage (`50%`), found `halfway`
```

### `syntax-keyword-as-value`

```contract
component App:
  resource value = source() with as shape number
  view:
    text value
```

```text
2:34 [syntax-keyword-as-value] `as` is reserved in Contract (it shapes an expression), so it is not a value
```

## Syntax L to Z

### `syntax-legacy-boolean-op`

```contract
component A:
  derive x = not true
  view:
    text "a"
```

```text
2:14 [syntax-legacy-boolean-op] `not` was retired in Contract Slate v1: write `!`
```

### `syntax-legacy-brace-block`

```contract
component A {
  view {
    text("a")
  }
}
```

```text
1:13 [syntax-legacy-brace-block] braced `{ ... }` component bodies were retired in Contract Slate v1: write `component Name:` with an indented body
```

### `syntax-legacy-else-if`

```contract
component A:
  view:
    if true:
      text "a"
    else if false:
      text "b"
```

```text
5:10 [syntax-legacy-else-if] `else if` was retired in Contract Slate v1: write `elif <cond>:`
```

### `syntax-legacy-enum`

```contract
enum E:
  A
  B
```

```text
1:1 [syntax-legacy-enum] legacy block `enum Name` was retired in Contract Slate v1: write `enum Name = Variant | Variant(field: Type)`
```

### `syntax-legacy-fn-return`

```contract
fn f(x: number): number = x
```

```text
1:16 [syntax-legacy-fn-return] legacy `: ReturnType` on `fn` was retired in Contract Slate v1: write `fn name(...) -> ReturnType`
```

### `syntax-legacy-shape`

```contract
shape S:
  id: string
```

```text
1:1 [syntax-legacy-shape] `shape Name` was retired in Contract Slate v1: write `type Name = { field: Type, ... }`
```

### `syntax-list-empty-no-loop`

```text
`@empty` requires a `for` loop in `@rows` or `@grid` to check emptiness
```

### `syntax-list-maximum`

```contract
type Feed = {
  rows: number[0],
}
```

```text
2:16 [syntax-list-maximum] a list maximum is a positive integer literal up to 4294967295, as in `number[64]`
```

### `syntax-list-type`

```contract
type S = {
  xs: list<number>,
}
component A:
  view:
    text "a"
```

```text
2:7 [syntax-list-type] write `number[]`: a list type is `T[]`, as in TypeScript
```

### `syntax-local-id`

```contract
component Entry:
  derive fieldID = localId("field")
  action edit:
    focus(fieldID)
  view:
    column:
      input aria-label="Title"
      button "Edit" press=edit
```

```text
2:20 [syntax-local-id] Bind this localId to one element in this component with `id=fieldID`.
```

### `syntax-map-view`

```contract
component A:
  resource xs = xs() as shape string[]
  view:
    column:
      map(xs, x => text x)
```

```text
5:7 [syntax-map-view] `map` makes a value, not view nodes: repeat children with `for x in xs key=x.id`
```

### `syntax-match-default`

```contract
component A:
  state name = "b"
  derive label = match name { case "a" => "first", else => "other" }
  view:
    text label
```

```text
3:52 [syntax-match-default] write `case _ =>` for the default match arm
```

### `syntax-media-unsupported`

```contract
component App:
  view:
    text("a"):
      @media (min-width: 2em):
        opacity=0.5
```

```text
4:26 [syntax-media-unsupported] write a nonnegative pixel width such as `@media (min-width: 900px)`
```

### `syntax-members-section`

```contract
members App:
  state step = 1
  view:
    text "x"
```

```text
3:3 [syntax-members-section] a `members` block holds `state`, `derive`, `resource`, `mutation`, `action`, `task` and `sequence`; write `view` in the component's own body
```

### `syntax-method-call`

```contract
component A:
  resource xs = xs() as shape number[]
  view:
    text xs.reduce(x => x * 2).toString()
```

```text
4:13 [syntax-method-call] `.reduce(…)` is a method call: `reduce` is refused: a total is `sum(xs)`, or `sum(xs.map(x => …))` over a field; compute any other fold in the data source and hand the view the result
```

### `syntax-method-form`

```contract
component A:
  state s = " a "
  view:
    text trim(s)
```

```text
4:10 [syntax-method-form] write `s.trim()`: `trim` is called on its value, as the web's method is
```

### `syntax-method-shadowed`

```contract
fn trim(s: string) -> string = "x"
component A:
  state s = " a "
  view:
    text s.trim()
```

```text
5:12 [syntax-method-shadowed] rename this file's `trim`: `.trim(…)` is the built-in method, as in TypeScript, where a function named `trim` never replaces it
```

### `syntax-migrate-fit`

```text
Replace `-exact-fit` with `text-fit` and make each value `none` or `shrink` with a minimum size such as `shrink 50%`.
```

### `syntax-migrate-press`

```text
cannot migrate `…`: it was a factor over the node's own `scale`, and `:active`'s `scale` is the scale held, but a node in any file may name the style `…` over a `scale` of its own, which this file does not show; write `:active` with the held scale by hand (the resting scale times the factor)
cannot migrate `…`: it was a factor over the node's own `scale`, and `:active`'s `scale` is the scale held, but the factor is computed over a resting `scale` of …; write `:active` with the held scale by hand (the resting scale times the factor)
cannot migrate `…`: it was a factor over the node's own `scale`, and `:active`'s `scale` is the scale held, but the node rests at a `scale` of 0; write `:active` with the held scale by hand (the resting scale times the factor)
cannot migrate `…`: it was a factor over the node's own `scale`, and `:active`'s `scale` is the scale held, but the scale it held, … times …, is not a positive number; write `:active` with the held scale by hand (the resting scale times the factor)
cannot migrate `…`: it was a factor over the node's own `scale`, and `:active`'s `scale` is the scale held, but …; write `:active` with the held scale by hand (the resting scale times the factor)
cannot move `…`: …
cannot rename `…` in `:active`: its name is not where the parser put it
cannot rename `…` in `:active`: the same paint is already there as `…`; keep one value before migrating
```

### `syntax-missing-prop`

```contract
component A:
  view:
    B()
component B:
  props:
    label: string
  view:
    text label
```

```text
3:5 [syntax-missing-prop] `B` needs `label`
```

### `syntax-missing-provide`

```contract
component App:
  view:
    column:
      Label(text="a")
component Label:
  props:
    text: string
  inject:
    accent: string
  view:
    text text color=accent
```

```text
4:7 [syntax-missing-provide] `Label` injects `accent`, and no component above this use provides it: in this component or one that uses it, write a `provide` section with `accent = …` indented under it
```

### `syntax-named-argument`

```contract
component App:
  view:
    canvas surface=world(seed: 7)
```

```text
3:30 [syntax-named-argument] named arguments use `seed=value`, not `seed: value`
```

### `syntax-nested-optional`

```contract
component App:
  state nested: string?? = none
  view:
    text("ok")
```

```text
2:17 [syntax-nested-optional] nested optional `string??` is refused to prevent silent collapse of `none`; write `string?`, or, when two layers of absence are intended, declare `type Maybe = { value: string? }` and write `Maybe?`
```

### `syntax-no-out-member`

```contract
component App:
  view:
    Child()
component Child:
  out total: number = 1
  view:
    text `${total}`
```

```text
5:3 [syntax-no-out-member] `out` has been retired: use `derive` for internal computed values, or an `event` / `action(...)` callback prop to notify a parent
```

### `syntax-no-slot`

```contract
component App:
  view:
    column:
      Plain():
        text "under"
component Plain:
  view:
    text "plain"
```

```text
5:9 [syntax-no-slot] `Plain` declares no `slot`, so nothing can be indented under it
```

### `syntax-no-two-way-binding`

```contract
component App:
  state x = 1
  view:
    Bad(x=x)
component Bad:
  in-out x: number
  view:
    text `${x}`
```

```text
6:3 [syntax-no-two-way-binding] `in-out` two-way bindings violate single-owner state: declare `in` prop plus an `event` callback instead
```

### `syntax-outlet-key`

```contract
routes nav:
  one "/" One:
    two "/two" Two
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component One:
  view:
    column navigationKey=`${top(nav).id}`:
      text "One"
component Two:
  view:
    column:
      text "Two"
```

```text
10:12 [syntax-outlet-key] Remove `navigationKey` from this screen. `outlet` gives each screen the ID of its own visit. `top(nav).id` is the ID of the open screen, so every screen would claim to be open, and a tab could show another tab's screen. Write it on the root element alone.
```

### `syntax-param-attribute`

```text
param `…`'s `…` is a string or a number
param `…`: `…=` is no param attribute here (…; a range is `in low..high`)
param `…`: `…` is no param attribute (…)
```

### `syntax-param-default`

```text
param `…`'s default is a string: a token's value, as a row writes it (`"radius.md"`)
```

### `syntax-part`

```text
`::` begins a part, `::placeholder`; found …
```

### `syntax-part-groups`

```text
part `…` names the row groups it takes (`…: paint space`)
```

### `syntax-persist-derive`

```contract
component A:
  state x = 1
  derive d = x persist
  view:
    text "a"
```

```text
3:16 [syntax-persist-derive] a derive is recomputed from what it reads, so `derive d` has nothing to keep: write `persist` on the `state` it reads
```

### `syntax-placeholder-call`

```contract
type Todo = {
  title: string,
}
component A:
  state draft = ""
  resource todos = todosOf() as shape Todo[] else []
  view:
    column:
      text "a"
```

```text
6:51 [syntax-placeholder-call] a resource's `else` is a call: `else empty()` is its shape's zero (`[]` for a list, `""` for text), with `field=constant` overrides for a record, or `else source(values…)`
```

### `syntax-property-component`

```contract
always "p":
  expect state n whole
component App:
  state n = 1
```

```text
1:1 [syntax-property-component] a property lives in the test file beside the app
```

### `syntax-property-form`

```contract
always "p":
  expect state n approximately 1
```

```text
2:18 [syntax-property-form] a property tests `==`, `in`, `>=`, `<=`, `whole`, or `stays`
```

### `syntax-property-frame`

```contract
always "p":
  writes none
```

```text
2:3 [syntax-property-frame] frame lines are admitted only inside `after`; `always` takes `expect state` lines
```

### `syntax-property-name`

```contract
always "p":
  expect state n[0] whole
```

```text
2:17 [syntax-property-name] a property names a state or a derive by its bare name; fields are stage 2
```

### `syntax-property-old`

```contract
always "p":
  expect state n == old
```

```text
2:21 [syntax-property-old] `old` is admitted only inside `after`
```

### `syntax-property-stays`

```contract
after "a" "p":
  expect state n stays true
```

```text
2:18 [syntax-property-stays] `stays` is admitted only inside `always`
```

### `syntax-property-value`

```text
a property value is a number, string, bool, `none`, or `[]`; `in` also admits `some`
```

### `syntax-provide-in-view`

```contract
component App:
  view:
    column:
      provide accent = "#fff":
        Label()
component Label:
  inject:
    accent: string
  view:
    text accent
```

```text
4:7 [syntax-provide-in-view] `provide` is a component section, not a view node: write `provide` beside `props` and `inject`, with `accent = …` (or `accent` alone, for the value of that name) indented under it; it reaches the component's whole view
```

### `syntax-record-empty-update`

```contract
type F = {
  a: string,
  b: number,
}
component App:
  state f = F(a="hi", b=1)
  state s = "text"
  derive d = f with {}
  view:
    text d.a
```

```text
8:16 [syntax-record-empty-update] empty record update `with {}`: provide at least one `field: expr` update, or use the base expression directly
```

### `syntax-record-field-colon`

```contract
type F = {
  a: string,
  b: number,
}
component App:
  state f = F(a="hi", b=1)
  state s = "text"
  derive d = f with { a }
  view:
    text d.a
```

```text
8:23 [syntax-record-field-colon] record update fields require explicit `: value` (no field punning): write `a: a`
```

### `syntax-refinement-range`

```text
range refinement `…..…` has lower bound greater than upper bound
```

### `syntax-refused-idiom`

```contract
component A:
  state name: string? = none
  view:
    text (name?.toUpperCase() ?? "anonymous")
```

```text
4:17 [syntax-refused-idiom] `?.` reads a field, and `toUpperCase(…)` is a call: write `match x { case some(v) => some(v.toUpperCase(…)), case none => none }`
```

### `syntax-remote-profile`

```text
`as remote …` is not allowed: a remote resource must declare `as remote X3RS`
`as remote …` is not allowed: a remote source must declare `as remote X3RS` (`X3WD` is sandboxed-only)
expected `X3RS` after `as remote`
```

### `syntax-resource-for-else`

```contract
type G = {
  phase: string,
}
component A:
  state urls = ["a"]
  resource got = receive(u) for u in urls as shape G else empty()
  view:
    text "a"
```

```text
6:54 [syntax-resource-for-else] a resource over a list takes no `else`: each element shows its shape's zero until its answer
```

### `syntax-resource-for-when`

```text
a resource over a list takes no `when`: its list already leaves out what it should not ask
```

### `syntax-resource-for-with`

```contract
type G = {
  phase: string,
}
component A:
  state urls = ["a"]
  resource got = receive(u) for u in urls with "x" as shape G
  view:
    text "a"
```

```text
6:43 [syntax-resource-for-with] a resource over a list takes no `with`: write the context among the call's arguments
```

### `syntax-resource-pages-else`

```contract
component App:
  resource feed = fetch(c) pages c: string next p => p.token limit 2 as shape Page else empty()
  view:
    text "ready"
```

```text
2:84 [syntax-resource-pages-else] remove `else` from a paginated resource. Its unloaded value is an empty list
```

### `syntax-resource-pages-for`

```contract
component App:
  resource feed = fetch(c) for x in xs pages c: string next p => p.token limit 2
  view:
    text "ready"
```

```text
2:40 [syntax-resource-pages-for] choose `pages` for sequential requests or `for` for requests over a known list
```

### `syntax-resource-pages-keep`

```contract
component App:
  resource feed = fetch(c) pages c: string next p => p.token limit 2 keep
  view:
    text "ready"
```

```text
2:70 [syntax-resource-pages-keep] remove `keep` from a paginated resource. Pages live only in the current session
```

### `syntax-resource-pages-limit`

```contract
component App:
  resource feed = fetch(c) pages c: string next p => p.token limit 0
  view:
    text "ready"
```

```text
2:68 [syntax-resource-pages-limit] supply a positive integer literal for the page bound, as in `limit 16`
```

### `syntax-resource-pages-next`

```contract
component App:
  resource feed = fetch(c) pages c: string next () => none limit 1
  view:
    text "ready"
```

```text
2:55 [syntax-resource-pages-next] write `next page => …` or `next (page, prev) => …` with distinct parameter names
```

### `syntax-resource-pages-with`

```contract
component App:
  resource feed = fetch(c) with token pages c: string next p => p.token limit 2
  view:
    text "ready"
```

```text
2:39 [syntax-resource-pages-with] remove `with` from a paginated resource. Put query inputs in the source call
```

### `syntax-route-clause-order`

```contract
routes nav:
  folders "/" split FoldersList:
    note "/notes/:id" Note
    width=240
component FoldersList:
  view:
    text "Folders"
component Note:
  props:
    id: string
  view:
    text id
```

```text
4:5 [syntax-route-clause-order] indented `field=value` route clauses must appear before child routes
```

### `syntax-route-guard`

```text
a route may declare at most one `when ... else redirect` guard
expected `else redirect <targetRoute>` after `when <condition>`
expected `redirect <targetRoute>` after `else` in route guard
```

### `syntax-route-param`

```text
malformed typed route parameter `…`: expected `:name: type`
```

### `syntax-route-presentation`

```contract
routes nav:
  home "/" Home:
    sheet "/s" modal fullscreen Sheet
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
component Sheet:
  view:
    text "Sheet"
```

```text
3:22 [syntax-route-presentation] route `sheet` cannot combine presentation `modal` with `fullscreen`
```

### `syntax-route-query`

```text
expected a literal default value (`"..."`, number, `true`, `false`, or enum variant)
expected a numeric default after `-`
```

### `syntax-route-redirect`

```text
`status=` on `redirect` takes an HTTP status number (301, 302, 307, 308)
declare redirects outside route fragments
expected `-> <targetRoute>` after redirect pattern
unknown field `…` on `redirect`
```

### `syntax-route-restore`

```text
`restore=` on route `…` …, so name one unconditional local lookup with `restore=position`.
```

### `syntax-sizing-default`

```text
`style: sizing?` takes no default: write the sizes of `…` on its outer element, before `style`
```

### `syntax-sizing-name`

```text
`…` takes `style: sizing?`, so `style=[style]` is the size that a call passes: give this style another name
```

### `syntax-sizing-place`

```text
`style` sizes `…` for its caller, so it goes once, as an item of its own, on the one outer element: `style=[style]`. Put one element around a view that starts with several nodes, an `if` or a loop
`…` takes `style: sizing?` and places it nowhere: write `style=[style]` on its outer element
```

### `syntax-sizing-style`

```text
`flex` expects none, auto, or <grow> [<shrink>] [<basis>]
`…` in a call's style is a literal or a choice of literals: `cond ? a : b`
`…` is not a size, and a call's style sets only the size of a component's outer element: `flex`, …. Set `…` inside the component, or on an element around the call
a computed `…` in a call's style is a number; write a percentage or a keyword as a literal, or choose between literals: `cond ? "100%" : "50%"`
```

### `syntax-slashdash-placement`

```contract
component A:
  derive x = 1 + /- 2
  view:
    text("a")
```

```text
2:18 [syntax-slashdash-placement] `/-` disables a whole declaration, member, view node, or list item — not a binary operand
```

### `syntax-slot-name-taken`

```contract
component App:
  provide:
    tone = "light"
  view:
    Group():
      text "Item"
component Group:
  slot:
    tone = "dark"
  view:
    children
```

```text
5:5 [syntax-slot-name-taken] `Group` exposes `tone` already supplied here. Rename the slot bindings and their matching injects.
```

### `syntax-source-line`

```text
Keep only one `…` default on an `api`.
Move `live` from the `api` to each source whose answer must stay up to date.
Move `readonly` from the `api` to each source that is safe to repeat and asks for no change.
a `source`'s line is a key and its words in quotes (`url "https://…"`, `header "Accept" "text/csv"`), found …
expected a quoted path after `…`
unexpected … in `api` header
unexpected … in `api` source
use `{env:NAME}` as the entire API base URL in place of `…`
```

### `syntax-state`

```contract
component App:
  view:
    button appearance="none":
      :active:
        scale=0.8
      :active:
        scale=0.5
      text "b"
```

```text
6:7 [syntax-state] a second `:active` in `button`: write its rows in one block
```

### `syntax-state-storage`

```contract
component App:
  state selection = "" persist window
  view:
    text selection
```

```text
2:32 [syntax-state-storage] Write `restore`. It keeps the value with its window.
```

### `syntax-statement-depth`

```text
statements nest more than … levels deep
```

### `syntax-stray-keyword`

```contract
component App:
  state on = false
  view:
    column:
      if on:
        text "a"
        else:
          text "b"
```

```text
7:9 [syntax-stray-keyword] `else` without a matching construct: an `else` sits at its `if`'s indentation, on the line after the `if`'s block
```

### `syntax-style-args`

```text
parameterized style `…` requires arguments: `…(...)`
style `…` cannot extend parameterized style `…` with `with`
style `…` expects … argument(s), found …
style `…` takes no parameters: write `…` without `()`
```

### `syntax-style-cycle`

```text
style `…` inherits from itself in a cycle
```

### `syntax-style-depth`

```text
style `…` exceeds maximum inheritance depth (…)
```

### `syntax-style-item`

```text
expected a style name, `style(args...)`, `cond ? a : b`, or `none` inside `style=[...]`
```

### `syntax-tab-indent`

```text
indent with spaces, not tabs
```

### `syntax-task-start`

```contract
component A:
  state n = 1
  action tick:
    n = n + 1
  task t:
    after(60, tick)
  view:
    text "a"
```

```text
5:9 [syntax-task-start] `task t` starts at `mount`, or while a condition holds: `when cond`, `when cond key=expr` or `key=expr`
```

### `syntax-template-expr`

```text
a line comment cannot appear inside `${…}`. Use `/` to divide or move `//` outside the template
unexpected token in `${…}`
```

### `syntax-theme-entry`

```text
In `…-…`, the hyphen reads as subtraction. A hyphen in an inline theme name must precede a letter. Try `……`.
`…` in `theme` is a string literal, a colour as a row writes one: `…="light-dark(#d0e2f7, #27394f)"`
a theme line is `name="colour"`: `brand="#c8102e"`, `card="secondary-grouped-background"`; found …
```

### `syntax-tool-consequence`

```text
a tool says what it does, `reads`, `writes` or `destroys`, after its name; found …
```

### `syntax-tool-description`

```text
a tool's description is a string a caller reads, like `tool … … "What it does." = action`
```

### `syntax-tool-modifier`

```text
`additive` says how a tool writes: it follows `writes`
`…` is written twice
```

### `syntax-type-depth`

```text
types nest more than … levels deep
```

### `syntax-unexpected-char`

```contract
component App:
  view:
    text "x" color=#ggg
```

```text
3:20 [syntax-unexpected-char] unexpected `#`: a hex color is `#` and 3, 4, 6 or 8 hex digits (`#1f9d62`), and a comment starts with `//`
```

### `syntax-unit-mismatch`

```contract
component App:
  state n = 0
  action tick:
    n = n + 1
  task t mount:
    after(300px, tick)
  view:
    text `${n}`
```

```text
6:11 [syntax-unit-mismatch] timer duration expected milliseconds (`ms`) or seconds (`s`), not `px`
```

### `syntax-unknown-component`

```contract
routes nav shell=Shell:
  home "/" Home
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
1:12 [syntax-unknown-component] unknown component `Shell`; declared components: `App`, `Home`
```

### `syntax-unknown-section`

```contract
component App:
  view:
    Meter(pct=1)
component Meter:
  prop pct: number
  view:
    text "a"
```

```text
5:3 [syntax-unknown-section] unknown section `prop`: did you mean `props` (any component but the first in the file declares them)?
```

### `syntax-unknown-style`

```contract
style ActiveChip = BaseChip with:
  color="#FFFFFF"
component App:
  view:
    text "a" class=ActiveChip
```

```text
1:1 [syntax-unknown-style] style `ActiveChip` extends unknown style `BaseChip`
```

### `syntax-unquoted-length`

```contract
component A:
  view:
    column width=10foo:
      text "a"
```

```text
3:18 [syntax-unquoted-length] `width=10foo` needs quotes: a value with a unit is a string, `width="10foo"` (a bare number is pixels)
```

### `syntax-unterminated-string`

```contract
component A:
  state x = "open
```

```text
2:13 [syntax-unterminated-string] string never closes
```

### `syntax-unterminated-template`

```contract
fn tag(s: string): string = `[
```

```text
1:29 [syntax-unterminated-template] template string never closes
```

### `syntax-unterminated-template-expr`

```text
`${` never closes`}`
```

### `syntax-view-depth`

```text
views nest more than 256 sites deep
```

### `syntax-view-keyword`

```contract
component A:
  state n = 0
  view:
    when n > 0:
      text "a"
```

```text
4:5 [syntax-view-keyword] a view chooses with `if`: write `if <condition>:`, and `elif` for `else when`
```

### `syntax-visit-visible`

```contract
routes nav:
  home "/" Home
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      Clock()
      outlet
component Home:
  view:
    Clock()
component Clock:
  state beats = 0
  action beat:
    beats = beats + 1
  task clock when visitVisible():
    every(1000, beat)
  view:
    text `${beats}`
```

```text
15:19 [syntax-visit-visible] `visitVisible()` asks about a page that an `outlet` shows, and `Clock` is also used outside of one. Use `Clock` only on the page of a declared route, or pass the condition as a prop
```

### `syntax-with-style-non-inherited`

```contract
component App:
  view:
    with style(padding=16px):
      text("bad")
```

```text
3:16 [syntax-with-style-non-inherited] `with style(...)` only admits inherited/contextual properties (color, font-size, font-weight, font-family, font-style, line-height, letter-spacing, text-align, color-scheme, direction, accent-color); `padding` is a box property and must be set directly on an element or `style`
```

### `syntax-write-continuation`

```contract
component App:
  action run:
    write notes.remove("a") then done else refused
  view:
    text "ok"
```

```text
3:29 [syntax-write-continuation] read a named write's status with `pending(result)` or `failed(result)` after `write result = …`
```

### `syntax-write-outside-action`

```contract
component Notes:
  view:
    write notes.remove("a")
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
```

```text
3:5 [syntax-write-outside-action] put the collection write inside an action
```

### `syntax-writes-clause`

```contract
component A:
  state n = 1
  action bump writes n:
    n = 2
  view:
    text "a"
```

```text
3:15 [syntax-writes-clause] `bump`'s effects are inferred from its body: delete the `writes` clause
```

## Types A to L

### `type-account-keep`

```text
remove `keep` from `exactAccount()`
```

### `type-account-partition`

```text
declare `resource account = exactAccount() as shape Account` in the root component
```

### `type-account-resource`

```text
declare `resource account = exactAccount() as shape Account` in the root component
```

### `type-account-send`

```contract
component App:
  state signedIn = false
  action mark:
    signedIn = true
  view:
    Child(onSignIn=mark)
component Child:
  props:
    onSignIn: action
  action press:
    exactSignIn()
  view:
    button "Sign in" press=press
```

```text
11:5 [type-account-send] use `send attempt = exactSignIn()` with a declared mutation
```

### `type-account-shape`

```text
`…` cannot expose `…: …`: secrets never enter Contract values; use only its public fields
`…` requires a declared record shape with its public fields
```

### `type-action-arity`

```text
action `….…` expects … argument(s), got …
```

### `type-action-held`

```contract
component App:
  state n = 0
  derive fs = [bump]
  action bump:
    n = n + 1
  view:
    column:
      text `${n}`
```

```text
3:16 [type-action-held] `bump` is an action, which a list cannot hold: an action is passed to a component only as a prop or an inject (`run: action` under `props`) and bound by a handler (`press=run`); to act on a row, write one action that takes the row's id (`press=open(item.id)`)
```

### `type-action-prop-shape`

```contract
component App:
  state n = 0
  state flag = true
  action a:
  action b:
  derive chosen = flag ? a : b
  view:
    Child(tap=chosen)

component Child:
  props:
    tap: action
  view:
    button "go" press=tap
```

```text
8:11 [type-action-prop-shape] `tap` is an `action` prop and needs an action name or `action(args)`; write one action that chooses, and pass its name
```

### `type-action-provide-shape`

```contract
component App:
  state n = 0
  action bump:
    n = n + 1
  derive x0 = bump
  provide:
    tap = x0
  view:
    Child()
component Child:
  inject:
    tap: action
  view:
    button "Go" press=tap
```

```text
7:5 [type-action-provide-shape] `tap` is an `action` inject and needs an action name or `action(args)`; write one action that chooses, and pass its name
```

### `type-action-signature`

```contract
component App:
  state n = 0
  action done:
    n = n + 1
  view:
    Child(onDone=done)
component Child(onDone: action()):
  view:
    button("go", press=onDone(1))
```

```text
9:24 [type-action-signature] `onDone` is declared `action()`, but `press=` calls it with 1 explicit argument(s)
```

### `type-activity-result`

```text
… answers a record with only id: string
```

### `type-activity-send`

```text
endActivity(id, finalState, dismissalPolicy): immediate, default, or Unix milliseconds
startActivity received …. Pass the … record declared for this activity in app.json.
startActivity(kind, state)
updateActivity(id, state, alert, staleDate): alert is option<string>, staleDate is option<number> (Unix milliseconds)
…: a string kind or id, then a state record
```

### `type-argument`

```contract
component A:
  view:
    text formatTime("no", 0, "short")
```

```text
3:21 [type-argument] argument 1 of `formatTime` expects `number`, given `string`
```

### `type-arity`

```contract
component A:
  view:
    text formatTime(1, 2)
```

```text
3:10 [type-arity] `formatTime` takes 3 argument(s), given 2; expected `formatTime(number, number | string, "short" | "2-digit")`
```

### `type-arrow-parameters`

```contract
component A:
  resource xs = xs() as shape number[]
  view:
    text xs.map((a, a) => a).join(",")
```

```text
4:17 [type-arrow-parameters] a `map` callback takes the item and its index, two different names at most: `(item, index) => …`
```

### `type-arrow-position`

```contract
component A:
  view:
    text round(x => 1).toString()
```

```text
3:16 [type-arrow-position] an arrow function is only the callback of `map`, `filter` or `sortBy`: `xs.map((item, index) => …)`, `sortBy(xs, item => key)`
```

### `type-assert-mismatch`

```text
`assert` expects a `bool`, given `…`
`expect` expects a `bool`, given `…`
cannot assert `…` === `…`: sides have different types
cannot expect `…` === `…`: sides have different types
```

### `type-assign`

```contract
component A:
  state n = 1
  action bad:
    n = "one"
  view:
    text "a"
```

```text
4:5 [type-assign] `n` is `number`, cannot assign `string`
```

### `type-assign-const`

```contract
data LIMIT: number = 10

component App:
  action bump:
    LIMIT = 20
  view:
    button press=bump:
      text `${LIMIT}`
```

```text
5:5 [type-assign-const] `LIMIT` is a build-time `data` binding and cannot be reassigned
```

### `type-assign-not-state`

```contract
component App:
  action change:
    missing = 123
  view:
    text "ok"
```

```text
3:5 [type-assign-not-state] `missing` is not a state or a mutation
```

### `type-branches`

```contract
component A:
  state on = true
  view:
    text on ? "a" : 1
```

```text
4:10 [type-branches] branches disagree: `string` and `number`
```

### `type-call-action-arg`

```contract
component A:
  state n = 1
  action begin:
    n = 2
  action run(what):
    n = 3
  action go:
    run(begin)
  view:
    button press=go:
      text "a"
```

```text
8:9 [type-call-action-arg] an argument of `run` is an action: a call passes values; call the action itself, or bind it where the view passes it (`go=act`)
```

### `type-call-arity`

```contract
component A:
  state n = 1
  action set(x: number, y: number):
    n = x + y
  action go:
    set(1)
  view:
    button press=go:
      text "a"
```

```text
6:5 [type-call-arity] `set` takes 2 argument(s), given 1
```

### `type-call-value`

```contract
component A:
  state n = 1
  action begin:
    n = 2
  action go:
    let x = begin()
    n = 3
  view:
    button press=go:
      text "a"
```

```text
6:13 [type-call-value] `begin(…)` is a call of an action: a call is a statement and returns nothing; compute values with `fn`
```

### `type-callback-view`

```contract
component A:
  resource xs = xs() as shape string[]
  view:
    text xs.map(x => Row(label=x)).join("")
```

```text
4:22 [type-callback-view] a callback returns one value, not a view: repeat `Row` with `for x in xs key=x.id` under its parent
```

### `type-cannot-infer`

```contract
component A:
  state x = none
  view:
    text "a"
```

```text
2:3 [type-cannot-infer] cannot infer the type of `x`: nothing writes a value into it
```

### `type-child-resource`

```contract
component A:
  view:
    B()
component B:
  state on = false
  sequence s when on:
    play([], bpm=120)
  view:
    text "b"
```

```text
6:3 [type-child-resource] only the root, the root file's first component, may declare a `sequence`; `B` is a child. Move `sequence s` into the root and pass what `B` needs as props
```

### `type-class-limit`

```contract
style A:
  opacity=0.5
component App:
  state on = false
  view:
    text "x" class=(on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : on ? A : none)
```

```text
6:21 [type-class-limit] `class=` has 17 arms. Use at most 16, including `none`
```

### `type-class-name`

```contract
component A:
  view:
    column class="Card":
      text "a"
```

```text
3:18 [type-class-name] Write a style name, `none`, or a choice such as `class=(cond ? A : other ? B : none)`. A style with parameters goes in `style`, as in `style=[Chip(active)]`
```

### `type-close`

```text
`close()` closes the window this session shows, without asking its `beforeunload` again; `close(id)` closes the dialog with that `id`, or on iOS the search of a header whose field has it; nothing else
```

### `type-collection-count`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
collection archive: Note key id origin:
  order (id)
component App:
  view:
    text "ok"
```

```text
7:1 [type-collection-count] the first collection is `notes` at 5:1; keep it and remove `archive`
```

### `type-collection-field`

```contract
type Note = {
  id: string
  title: string
  subtitle: unit
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action drop:
    write notes.remove("k")
  view:
    text "ok"
```

```text
4:3 [type-collection-field] field `subtitle` of shape `Note` is `unit`, which collection `notes` (at 6:1) cannot hold: an origin's row holds a string, number or bool in each field, so make `subtitle` one of these
```

### `type-collection-key`

```contract
type Note = {
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  view:
    text "ok"
```

```text
4:28 [type-collection-key] give shape `Note` the key field `id: string`
```

### `type-collection-order-field`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (missing)
component Notes:
  view:
    text "ok"
```

```text
6:3 [type-collection-order-field] order `notes` by one declared string or number field of `Note`; declare `missing` as a required string or number, or use `order (id)`
```

### `type-collection-shape`

```contract
collection notes: Note key id origin:
  order (id)
component A:
  view:
    text "a"
```

```text
1:19 [type-collection-shape] `notes` needs a declared row shape; declare `type Note = { id: string }` and add the row's other fields
```

### `type-collection-width`

```text
shape `…` has … fields; a row of `…` holds at most …, the fields one instruction addresses: move the rest into another shape
```

### `type-collection-window`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  view:
    text notes
```

```text
9:10 [type-collection-window] read `notes` in one windowed list: put `for row in notes` directly under `list virtualized=true` with literal `height` and `estimated-item-height`, and omit `key=`
```

### `type-condition`

```contract
component A:
  state n = 0
  action go:
    if n:
      n = 1
  view:
    text `${n}`
```

```text
4:8 [type-condition] `if` needs a bool
```

### `type-current-argument`

```contract
component App:
  derive d = 1
  view:
    text (current(d) ? "y" : "n")
```

```text
4:19 [type-current-argument] `d` is not a resource
```

### `type-data-selector`

```contract
component A:
  state count = 0
  action read:
    count = querySelectorAll("button").length
  view:
    button press=read:
      text count.toString()
```

```text
4:30 [type-data-selector] `querySelectorAll` accepts only `[data-word~="value"]`
```

### `type-derive-cycle`

```contract
component A:
  derive a = b + 1
  derive b = a + 1
  view:
    text "a"
```

```text
3:3 [type-derive-cycle] cannot infer the type of `b`: it depends on itself through other derives
```

### `type-dial`

```contract
component App:
  state name = "hue"
  view:
    text `${dial(name)}`
```

```text
4:13 [type-dial] `dial` takes the name of a run-time dial of the design, in quotes: `dial("hue")`
```

### `type-duplicate-data`

```text
`data …` collides with an existing shape, enum, fn, or data binding
`fn …` collides with `data …`
```

### `type-duplicate-enum`

```contract
type Maybe = { value: number }
enum Maybe = "yes" | "no"
component A:
  view:
    text "a"
```

```text
2:1 [type-duplicate-enum] `Maybe` is declared twice, first at 1:1: types and enums share one set of names; rename one
```

### `type-duplicate-fn`

```text
`fn …` declared twice
```

### `type-duplicate-name`

```contract
component A:
  provide:
    x = "provided"
  view:
    B(x="prop")
component B:
  props:
    x: string
  inject:
    x: string
  view:
    text x
```

```text
10:5 [type-duplicate-name] `x` is declared twice in `B` (first on line 8): its props, injects, states, derives, resources, mutations and actions share one set of names; rename one
```

### `type-duplicate-shape`

```contract
type Geometry = {
  x: number,
}
component App:
  view:
    text "a"
```

```text
1:1 [type-duplicate-shape] `Geometry` is a shape the compiler declares; name the app's shape another way
```

### `type-each-key`

```contract
component App:
  state selected = 1
  state title = "first"
  view:
    Card(key=title) key=[selected]
component Card(key: string):
  state initial = key
```

```text
5:25 [type-each-key] a key must be a string, number, or bool, not `number[]`
```

### `type-each-list`

```contract
component A:
  state n = 1
  view:
    for x in n key=x:
      text "a"
```

```text
4:14 [type-each-list] `for` needs a list, given `number`
```

### `type-enum-comparison`

```contract
component App:
  state a: enum<"pen"> = "pen"
  state b: enum<"move"> = "move"
  view:
    text ([a, b].includes("mvoe") ? "yes" : "no")
```

```text
5:27 [type-enum-comparison] "mvoe" is not a declared member of `enum<"pen", "move">`; did you mean "move"?
```

### `type-enum-recursive`

```contract
enum NodeKind = Leaf | Branch(next: Boxed)
type Boxed = {
  kind: NodeKind,
}
component App:
  view:
    text "x"
```

```text
3:3 [type-enum-recursive] field `kind` makes a recursive type cycle (NodeKind -> Boxed -> NodeKind); plan values are finite trees
```

### `type-exit-fullscreen`

```text
`exitFullscreen()` takes no arguments: the page or window leaves full screen
```

### `type-failed-argument`

```contract
component App:
  derive outer = failed(saved) ? 1 : 0
```

```text
2:25 [type-failed-argument] `saved` is not a resource or mutation
```

### `type-failure-argument`

```contract
component App:
  derive outer = failure(saved)
```

```text
2:26 [type-failure-argument] `saved` is not a resource or mutation
```

### `type-file-picker-argument`

```contract
component A:
  action go:
    showSaveFilePicker("out")
  view:
    button press=go:
      text "a"
```

```text
3:5 [type-file-picker-argument] `showSaveFilePicker` takes `showSaveFilePicker(id, suggestedName)`
```

### `type-fn-param`

```text
parameter `…` of `fn …` needs a type
```

### `type-fn-recursive`

```contract
fn f(n: number) -> number = f(n)
component A:
  view:
    text `${f(1)}`
```

```text
1:1 [type-fn-recursive] `fn f` calls itself (f → f): a fn is expanded where it is called, so it cannot recurse — a traversal is the data crate's
```

### `type-fn-return`

```contract
fn f(n: number) -> string = n + 1
component A:
  view:
    text f(1)
```

```text
1:29 [type-fn-return] `fn f` declares `string` but its body is `number`
```

### `type-fn-shape-name`

```contract
type Fields = {
  title: string,
}
fn Fields(title: string) -> string = title
component A:
  view:
    text "a"
```

```text
4:1 [type-fn-shape-name] `fn Fields` has a shape's name, and `Fields(field=…)` builds that shape: pick another
```

### `type-format-style`

```contract
component A:
  state kind = "medium"
  view:
    text formatDate(0, 0, kind)
```

```text
4:27 [type-format-style] argument 3 of `formatDate` is one of `"medium"`, `"month-year"`, `"month-day"`, `"iso"`, `"weekday"`, `"weekday-narrow"`, `"month"`, `"month-short"`, `"weekday-short"`, `"full"`, written as a string literal; given an expression
```

### `type-frame-command`

```contract
component A:
  action back:
    traverseHistory("tab", "back")
  view:
    iframe "https://example.com" id="tab" partition="work"
    button "back" press=back
```

```text
3:28 [type-frame-command] `traverseHistory("frame-id", delta)`: the iframe's `id` and how far to move through its history, -1 back, 1 forward
```

### `type-game-message`

```text
sendGameMessage needs a literal canvas name, a literal nonempty topic and a payload, with an optional string request ID
```

### `type-geometry-argument`

```contract
type Port = { visibleKeys: string[] }
type Seen = { scroll: Port? }
component App:
  resource seen = exactGeometry("words", 0.5) as shape Seen
  view:
    list id="words" virtualized=true height=120 estimated-item-height=40:
      for word in ["A", "B"] key=word:
        text word
```

```text
4:42 [type-geometry-argument] after the element's id, `exactGeometry` takes one more argument, by its name: `threshold=0.5`, the share of a row that has to show before `scroll.visibleKeys` holds its key
```

### `type-geometry-outside-action`

```contract
component A:
  derive h = frame("box").height
  view:
    column id="box":
      text h.toString()
```

```text
2:14 [type-geometry-outside-action] `frame` reads layout, which only an action may do: a derive, a view or a `fn` that read it would feed layout back into the tree it lays out
```

### `type-geometry-threshold`

```contract
type Port = { visibleKeys: string[] }
type Seen = { scroll: Port? }
component App:
  resource seen = exactGeometry("words", threshold=50) as shape Seen
  view:
    list id="words" virtualized=true height=120 estimated-item-height=40:
      for word in ["A", "B"] key=word:
        text word
```

```text
4:42 [type-geometry-threshold] `threshold` is a number from 0 to 1 written in place, such as `threshold=0.5` for half of a row. Without it, any part of a row counts
```

### `type-handler-action`

```contract
component A:
  state v = ""
  action go(s: string):
    v = s
  view:
    B()
component B:
  view:
    button "go" press=go("x")
```

```text
9:23 [type-handler-action] `go` is an action of `A`, not in `B`'s scope: `press=` names an action of its own component or an `action` prop; pass it as one (`go: action` under `props`, `go=go` at the use) or `provide` it
```

### `type-handler-event`

```contract
component Region:
  props:
    setRegion: action(string)
  view:
    select value="us" select=setRegion aria-label="Region":
      option "US" value="us"
```

```text
5:23 [type-handler-event] `select` uses `change=handler` when an option is chosen (receiving the option's `value`); `select=` is the text-selection event (`MarkdownSelection` / `InputEvent`)
```

### `type-handler-payload`

```contract
component A:
  state value = 0
  action changed(next: number):
    value = next
  view:
    input change=changed
```

```text
6:11 [type-handler-payload] declare `next: string` in `changed`, and read the number with `match parseNumber(next)`: `change=` passes its captured arguments, then its payload, a `string`, which lands on `next`, declared `number`
```

### `type-haptic`

```contract
component App:
  state big = false
  action buzz:
    haptic(big ? "heavy" : "impact-light")
  view:
    button press=buzz:
      text "Buzz"
```

```text
4:18 [type-haptic] "heavy" is not a haptic kind; did you mean "impact-heavy"? `haptic(kind)` plays "selection", "impact-light", "impact-medium", "impact-heavy", "impact-soft" or "impact-rigid", or an outcome, "success", "warning" or "error"; a press plays one of the first six at touch-down, with no round trip, by `-exact-press-haptic`
```

### `type-hide-window`

```text
`hideWindow()` takes no arguments: the session's window is put away and the app keeps running, as when the person closes it under `keepRunning`; bare `focus()` shows it again
```

### `type-hole`

```contract
component App:
  view:
    column:
      ?
```

```text
4:7 [type-hole] typed hole `?` (view node): expected `node`; candidates: [(none)]; in scope: (none)
```

### `type-id-mismatch`

```contract
type Deck = { id: Id<Deck> }
type Card = { id: Id<Card> }
component A:
  state deck = parseId<Deck>("a")
  view:
    select bind=deck aria-label="Deck":
      option "Inbox" value=parseId<Deck>("a")
      option "Travel" value=parseId<Card>("b")
```

```text
8:29 [type-id-mismatch] this `option`'s `value` is `Id<Card, string>`, but its `select` chooses `Id<Deck, string>`; `Id<Card>` and `Id<Deck>` identify different entities
```

### `type-id-op`

```text
`sortBy` cannot order opaque `…`: sort by another field or explicitly format with `formatId(...)`
… is not allowed on opaque `Id<T>` (given `…` and `…`): `Id<T>` admits only `==`, `!=`, keying, `path(...)`, and explicit `formatId(...)`
```

### `type-id-parse`

```text
`parseId<…, …>` expects `…`, given `…`: pass a `…` value or declare the matching carrier
```

### `type-id-raw`

```contract
type Deck = { id: Id<Deck> }
component A:
  state deck = parseId<Deck>("a")
  view:
    select bind=deck aria-label="Deck":
      option "Inbox"
```

```text
6:7 [type-id-raw] give this `option` a `value` of type `Id<Deck, string>`, as its `select` has: without one, its value is its text
```

### `type-inferred-shape`

```text
cannot infer shape here: declare `source` shape or write `as shape T`
```

### `type-initializer-scope`

```contract
component App:
  state total = price + tax
  state tax = total * 0.1
  state price = 10
  view:
    text total.toString()
```

```text
2:25 [type-initializer-scope] The initializers for `total` and `tax` depend on each other, directly or through other states. Start one from a value and write it in an action
```

### `type-inject-untyped`

```text
inject `…` needs a type
```

### `type-legacy-record-copy`

```contract
type F = {
  a: string,
  b: number,
}
component App:
  state f = F(a="hi", b=1)
  state s = "text"
  derive d = F(f)
  view:
    text d.a
```

```text
8:14 [type-legacy-record-copy] `F(base, …)` was retired in Contract Slate: write `base with { field: value, … }` (or `base` directly when updating no fields)
```

### `type-let-before-declaration`

```contract
component A:
  state n = 0
  action go:
    n = a
    let a = 1
  view:
    text "a"
```

```text
4:9 [type-let-before-declaration] `a` is read before the `let` on line 5 declares it: a local is visible only to the statements after it
```

### `type-let-duplicate`

```contract
component A:
  state n = 0
  action go:
    let a = 1
    let a = 2
    n = a
  view:
    text "a"
```

```text
5:9 [type-let-duplicate] `a` is already declared by the `let` on line 4: a block declares a local once; give this value its own name
```

### `type-let-reassign`

```contract
component A:
  state n = 0
  action go:
    let a = 1
    a = 2
  view:
    text "a"
```

```text
5:5 [type-let-reassign] `a` is the `let` on line 4, and a local is never reassigned: choose its value where it is bound, `let a = cond ? this : that`; or give the new value its own `let`, or make `a` a `state`
```

### `type-let-shadow`

```contract
component A:
  state n = 0
  action go:
    let n = 1
  view:
    text "a"
```

```text
4:9 [type-let-shadow] `n` is already a state here: a `let` never shadows a name in scope; give the local its own name
```

### `type-link-href`

```contract
routes nav:
  home "/" Home
component App:
  view:
    link href="/missing":
      text "Bad"
component Home:
  view:
    text "Home"
```

```text
5:15 [type-link-href] no route or redirect matches `/missing`
```

### `type-link-window`

```contract
routes nav:
  home "/" Home
component App:
  view:
    link href="/" target="_blank" window="reuse":
      text "Conflict"
component Home:
  view:
    text "Home"
```

```text
5:35 [type-link-window] `link` cannot combine `target=` and `window=`
```

### `type-list-item`

```contract
component A:
  state xs = [1, "two"]
  view:
    text "a"
```

```text
2:18 [type-list-item] a list's items have one type: item 2 is `string`, the items before it `number`
```

### `type-literal-digits`

```contract
component A:
  view:
    text (1.5).toFixed(101)
```

```text
3:24 [type-literal-digits] argument 1 of `.toFixed(…)` is a whole number from 0 to 100, written as a number literal; given `101`
```

## Types M to R

### `type-match-arity`

```text
outcome variant `…` carries … payload value(s), but this arm binds …
variant `….…` carries … payload value(s), but this arm binds …
```

### `type-match-duplicate`

```contract
component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "A",
    case "home" => "B",
    case _ => "C",
  }
  view:
    text title
```

```text
5:5 [type-match-duplicate] value `"home"` is matched twice
```

### `type-match-nonexhaustive`

```contract
enum Sort = * "a" | "b"
component App:
  state s: Sort = "a"
  view:
    match s:
      "a":
        text("a")
```

```text
5:5 [type-match-nonexhaustive] `match` on enum is missing value(s): `"b"`
```

### `type-match-subject`

```contract
component A:
  state n = 1
  view:
    match n:
      some(x):
        text "a"
      none:
        text "b"
```

```text
4:11 [type-match-subject] `match` needs an option, given `number`
```

### `type-match-unreachable`

```contract
component A:
  state note: string? = none
  view:
    column:
      match note:
        some(text):
          text text
        _:
          text "Empty"
        none:
          text "None"
```

```text
10:9 [type-match-unreachable] match arm is unreachable after wildcard `_`
```

### `type-match-variant`

```text
`"…"` is not a member of this enum; allowed values: …
`match` on `string` expects string literal patterns or `_`, found `…`
`match` on `…` expects variant patterns, not string literals
`match` on outcome `…` expects `Ok(v)`, `Pending`, `Failed(err)`…
`match` on string enum expects string literal patterns or `_`, found `…`
`…` has no variant `…`; declared variants: …
arm names `….…`, but the match subject is `…`
arm names `….…`, but the match subject is an outcome `…`
unknown outcome variant `…`; expected one of …
```

### `type-measure-literal-id`

```contract
component A:
  state target = "box"
  state h = 0
  action size:
    h = measure(target).height
  view:
    button press=size:
      text h.toString()
```

```text
5:17 [type-measure-literal-id] `measure`'s id is written as a string literal: the runner answers it before the action runs
```

### `type-media-command`

```text
`presentation` is the literal "window" or "panel", `title` a string, `width` and `height` numbers of points: …
`requestPictureInPicture` has no option `…`: …
`title`, `width` and `height` describe Exact's window: they go with `presentation="window"` or `"panel"`: …
`…` is given twice
… takes no arguments: one image floats at a time
…: the element's `id`, as `focus` takes one
```

### `type-mismatch`

```text
argument to `….…` expects `…`, got `…`
prop `….…` expects `…`, got `…`
```

### `type-misplaced-slot`

```contract
component App:
  state long = true
  view:
    Row():
      if long:
        @footer:
          text "under"
component Row:
  slot footer
  view:
    column:
      text "row"
      @footer
```

```text
6:9 [type-misplaced-slot] `@footer` must stand directly under the component's use or `list` it fills; its condition goes on it there, as in `@footer when shown:`
```

### `type-missing-prop`

```text
`assert …` is missing required prop `…`
```

### `type-missing-slot`

```contract
component App:
  view:
    Row()
component Row(@footer: view):
  view:
    column:
      text "row"
      @footer
```

```text
3:5 [type-missing-slot] `Row` needs `@footer`
```

### `type-more-not-paginated`

```contract
type Page = { end: string?, count: number }
component App:
  resource feed = fetch() as shape Page[4]
  action advance:
    more feed
  view:
    text "ok"
```

```text
5:5 [type-more-not-paginated] `more feed` needs a resource declared with `pages`
```

### `type-motion`

```contract
component App:
  state x = 0
  action restore:
    motion(transition="opacity 200ms")
    x = 0
  view:
    button press=restore:
      text `${x}`
```

```text
4:5 [type-motion] `motion` has two forms: `motion(transition="none")` shows the changes of this action at once, and `motion("card", then=advance)` runs `action advance` when the element with that `id` has finished the motion that this action starts
```

### `type-named-argument`

```text
`source share` in `…` takes the place of the built-in `share` in the whole app: rename the source to send the built-in one, or pass the source's arguments in order, without names
`…` is not a name of this file, and only a module's operation takes named arguments here. If a module of the app declares `…`, add it to the names of that module's `use` line, as in `use … from "local/name"`. A function of the app's own code takes its arguments in order, without names
named arguments go to a component use, a shape's call (`Row(title=…)`), `empty(…)`, `t(…)`, a canvas `surface=` binding and `share`, `scrollIntoView`, `setSelectionRange`; another call's arguments are positional
```

### `type-not-a-record`

```contract
component A:
  state name: string? = none
  view:
    text `${name?.length ?? 0}`
```

```text
4:19 [type-not-a-record] `?.` reads a record's field, and `string` has none: write `match x { case some(v) => some(v.length), case none => none }`
```

### `type-now-renamed`

```contract
component A:
  state at = 0
  action stamp:
    at = now() + 7 * 86400000
  view:
    text "a"
```

```text
4:10 [type-now-renamed] `now()` is not in Contract: write `performanceNow()` for durations and timers (milliseconds since this launch of the app, restarting at 0 on every launch, the web's `performance.now()`), or `time.epochAtZero + performanceNow()` for the date, with `resource time = exactTime() as shape Clock` declared and `shape Clock` holding `epochAtZero: number`
```

### `type-observe`

```text
…: argument … is `…`
…: the attributes are a shape constructed here, every field named
```

### `type-open-url-argument`

```contract
component A:
  action go:
    openURL("https://example.com", "opened", "again")
  view:
    button press=go:
      text "a"
```

```text
3:5 [type-open-url-argument] `openURL` takes the URL, then optionally the `id` of the element whose `change` hears `opened` or `failed`: `openURL(url)`, `openURL(url, "opened")`
```

### `type-open-window`

```contract
routes nav:
  home "/" Home
component App:
  action bad:
    openWindow(path("home"), reuse="yes")
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
5:30 [type-open-window] `reuse=` in `openWindow(...)` must be a `bool`
```

### `type-operand`

```contract
component A:
  derive x = 1 + "a"
  view:
    text "a"
```

```text
2:14 [type-operand] `+` joins two strings, given `number` and `string`: write a template, `` `Total: ${n}` `` for `"Total: " + n`
```

### `type-option-option`

```contract
type Reply = {
  read: option<number?>,
}
component A:
  view:
    text "a"
```

```text
2:9 [type-option-option] `option<option<number>>` holds `option<number>` directly inside an option, and `some(none)` would be `none` on the web: hold the inner option in a record field instead; declare `type Maybe = { value: option<number> }` and write `Maybe` for the inner `option<number>`
```

### `type-outcome-subject`

```contract
component App:
  state x = 1
  view:
    text(x is Ok ? "y" : "n")
```

```text
4:12 [type-outcome-subject] `is Ok|Pending|Failed|Idle` requires an unshadowed `resource` or `mutation`, given `number`
```

### `type-page-zoom`

```contract
component App:
  action pick(n: number):
    setPageZoom()
  view:
    text "x"
```

```text
3:5 [type-page-zoom] `setPageZoom(factor)` takes the page zoom as a number above 0: `setPageZoom(1.25)` is 125%, `setPageZoom(1)` Actual Size
```

### `type-parallel-then`

```contract
component App:
  state note = ""
  mutation saved as shape number parallel then landed
  action save:
    send saved = store()
  action landed:
    note = "Saved"
  view:
    button note press=save
```

```text
3:43 [type-parallel-then] `saved` is `parallel`, so it can skip a reply that another overtakes. Declare `action landed(reply)` to run once with each reply, or `action landed(reply, key)` when each send has `key=`
```

### `type-pending-argument`

```contract
component App:
  derive outer = pending(saved) ? 1 : 0
```

```text
2:26 [type-pending-argument] `saved` is not a resource or mutation
```

### `type-performance-now-persisted`

```contract
type Ack = {
  ok: bool,
}
component App:
  mutation wrote as shape Ack
  action save:
    send wrote = keep(performanceNow())
  view:
    button "Save" press=save
```

```text
7:23 warning [type-performance-now-persisted] this argument to `keep` is computed from `performanceNow()`, the milliseconds since this launch, which start again at 0 on every launch, so a time the source keeps is wrong after a relaunch. Send the wall-clock time, `time.epochAtZero + performanceNow()` (with `resource time = exactTime() as shape T` and `epochAtZero: number` in `T`), or a duration, `performanceNow() - start` (docs/contract-grammar.md, `performanceNow()`)
```

### `type-permission-argument`

```contract
component A:
  action go:
    requestPermission("asked", "doc:/1/notes.md", "write")
  view:
    button press=go:
      text "a"
```

```text
3:51 [type-permission-argument] `requestPermission` takes three strings, `requestPermission("granted", path, "readwrite")`: the element whose `change` hears `granted` or `denied`, a `doc:/` path, and `"read"` or `"readwrite"`
```

### `type-persist-child`

```contract
component A:
  view:
    Row()
component Row:
  state open = false persist
  view:
    text "r"
```

```text
5:22 [type-persist-child] only root state can use `persist`. Move `state open = … persist` to `A` and pass it as a prop. To share edits, pair a value prop and its setter in `Row` with `bind shown = setShown` and call `Row(bind=open)`
```

### `type-persist-type`

```contract
enum Level = Low | High
type Item = {
  id: string,
  level: Level,
}
component A:
  state items: Item[] = [] persist
  view:
    text "a"
```

```text
7:28 [type-persist-type] `items` holds `Item.level`, which is the enum `Level`, and a launch could not tell a kept case that the app no longer declares: hold the case as a string with a fixed set of values, such as `enum<"low", "high">`
```

### `type-placeholder-duplicate`

```text
`….…` is given twice
```

### `type-placeholder-field`

```text
`…`'s placeholder: `…` has no field `…`
```

### `type-placeholder-fields`

```text
`…` is `…`, not a record: `empty()` takes fields only for a shape
`…`: `empty` takes `field=value` pairs; `…` got a positional argument
```

### `type-placeholder-reads`

```contract
type S = {
  a: string,
}
component A:
  state id = "x"
  resource s = s(id) as shape S else blank(id)
  view:
    text s.a
```

```text
6:44 [type-placeholder-reads] `s`'s placeholder reads `id`: a placeholder's arguments are values, answered once at build
```

### `type-placeholder-shape`

```contract
type Todo = {
  title: string,
}
component A:
  state draft = ""
  resource todo = todoOf() as shape Todo else Todo(title="…")
  view:
    column:
      text todo.title
```

```text
6:47 [type-placeholder-shape] `todo`'s placeholder calls the shape `Todo`: write `else empty(field=…)`, the shape's zero with `field=constant` overrides
```

### `type-placeholder-type`

```contract
type Choice = {
  value: option<enum<"a", "b">>[],
}
component App:
  resource choice = choice() as shape Choice else empty(value=[some("bad"), none])
  view:
    text "nested"
```

```text
5:69 [type-placeholder-type] `choice.value[0]` is `enum<"a", "b">`, given a string
```

### `type-placeholder-value`

```text
`…` must be a constant: a literal, `none`, `some(…)`, a list of constants (`[]`, `[a, b]`), or `empty(…)`; use `else source(…)` for a computed placeholder
```

### `type-play-sound`

```contract
component A:
  action go:
    playSound(src, gain=1.5)
  state src = "assets/kick.wav"
  view:
    button "go" press=go
```

```text
3:25 [type-play-sound] `gain=1.5` is outside 0–1: a gain is a linear multiplier, 1 the file's own level
```

### `type-popover-command`

```contract
component App:
  state v: bool = true
  action go:
    hidePopover(v)
  view:
    button("Go", press=go)
```

```text
4:5 [type-popover-command] Use showPopover("definition"), togglePopover("definition") or hidePopover("definition"). To point at part of a source, use showPopover("definition", source="page", sourceRect=DOMRect(x=20, y=32, width=64, height=18)). Both showPopover and togglePopover accept source= alone or with sourceRect=. For a plain text editor, use showPopover("reading", source="sentence", selectionStart=start, selectionEnd=end) with integer UTF-16 offsets 0 <= start < end <= text length.
```

### `type-post-message`

```contract
component App:
  state count = 0
  action buy(seed: string):
    count = count + 1
    postMessage("world")
  view:
    column:
      canvas surface=world() width=200 height=200
      button press=buy("carrot") testId="buy":
        text "Buy"
```

```text
5:5 [type-post-message] a canvas target is named literally; string expressions address iframe ids
```

### `type-prevent-default`

```contract
component A:
  state n = 0
  action k(name: string):
    if name == "ArrowDown":
      n = n + 1
      preventDefault(1)
  view:
    column keydown=k testId="grid"
```

```text
6:7 [type-prevent-default] `preventDefault()` takes no arguments: it prevents the default action of the event that ran this action (a key's, a wheel's scroll, a `beforeunload`'s close)
```

### `type-preview-prop`

```text
preview of `…` is missing required prop `…`
preview prop `…` expects `…`, given `…`
```

### `type-preview-unknown-component`

```contract
component App:
  view:
    text "ok"
preview "Bad":
  MissingWidget()
```

```text
5:3 [type-preview-unknown-component] unknown component `MissingWidget`; declared components: `App`
```

### `type-prop`

```contract
component A:
  view:
    B(label=1)
component B:
  props:
    label: string
  view:
    text label
```

```text
3:7 [type-prop] `label` expects `string`, given `number`
```

### `type-prop-hides-fn`

```contract
fn pick(xs: string[], i: number) -> string = match xs.at(i) { case some(s) => s, case none => "" }
component A:
  state chosen = ""
  action go(s: string):
    chosen = s
  view:
    B(pick=go)
component B:
  props:
    pick: action
  view:
    button "b" press=pick("b")
    text pick(["a"], 0)
```

```text
10:5 [type-prop-hides-fn] rename the action prop `pick` (as in `onPick`) or `fn pick`: in `B` the call `pick(…)` at line 13 cannot be both the prop and the fn
```

### `type-prop-untyped`

```text
prop `…` needs a type
```

### `type-property-action`

```text
`after` names unknown action `…` in `…`
`never refuses` names unknown action `…` in `…`
```

### `type-property-expr`

```text
property `expect` expects `bool`, given `…`
```

### `type-property-old`

```text
`old(...)` is not supported inside this subexpression
`old(...)` is only allowed inside `after` properties
`old(...)` takes one bare state or derive identifier
`old(…)` must name a state, derive, or mutation of `…`
```

### `type-property-slot`

```text
`only writes` names `…`, which is not a state or mutation of `…`
property names unknown state/derive `…`
```

### `type-provide`

```contract
component A:
  provide:
    accent = 1
  view:
    Label()
component Label:
  inject:
    accent: string
  view:
    text accent
```

```text
3:5 [type-provide] the provided `accent` is `number`, but `Label` injects `string`
```

### `type-record-base`

```contract
type Fields = {
  title: string,
}
component A:
  state name = "a"
  derive f = name with { title: "b" }
  view:
    text f.title
```

```text
6:14 [type-record-base] `with { … }` updates a record value, given `string`
```

### `type-record-duplicate`

```contract
type Fields = {
  title: string,
}
component A:
  derive f = Fields(title="a", title="b")
  view:
    text f.title
```

```text
5:32 [type-record-duplicate] `title` is given twice in `Fields(…)`
```

### `type-record-missing`

```contract
type Fields = {
  title: string,
  pinned: bool,
}
component A:
  derive f = Fields(title="a")
  view:
    text f.title
```

```text
6:14 [type-record-missing] `pinned` is missing from `Fields(…)`. Supply fields with no declared default or use `base with { field: value }` to copy the rest from `base`
```

### `type-record-unknown-field`

```contract
type Fields = {
  title: string,
}
component A:
  derive f = Fields(title="a", body="b")
  view:
    text f.title
```

```text
5:32 [type-record-unknown-field] `Fields` has no field `body`; its fields are title
```

### `type-refinement-type`

```contract
type Bad = { flag: bool where 0..10 }
component App:
  view:
    text("x")
```

```text
1:25 [type-refinement-type] `Bad.flag` has type `bool`, which does not admit `where 0..10`
```

### `type-refinement-unproved`

```contract
type User = { age: number where 0..150 }
component App:
  state x: number = 50
  derive u = User(age=x)
  view:
    text(`${u.age}`)
```

```text
4:23 [type-refinement-unproved] cannot prove `User.age` satisfies `0..150` (inferred `[-1.7976931348623157e+308..1.7976931348623157e+308]`): clamp with `max(0, min(150, …))` or guard with `if x >= 0 && x <= 150`
```

### `type-refinement-untrusted-ingress`

```text
… decodes `…` (`where …`) from untrusted external data, which is not validated against `where` refinements: decode into an unrefined wire shape and validate or clamp at the boundary
```

### `type-refinement-violated`

```contract
type Row = { x: number where 0..10 = 99 }
component App:
  view:
    text "ok"
```

```text
1:38 [type-refinement-violated] `Row.x` requires `0..10`, got `99`
```

### `type-refresh-not-resource`

```text
`…` is not a resource
```

### `type-refreshes-duplicate`

```contract
component App:
  mutation send as shape number refreshes chats, chats
  resource chats = chats() as shape number[]
  view:
    text `${chats.length}`
```

```text
2:50 [type-refreshes-duplicate] `chats` is already named in `refreshes`
```

### `type-refreshes-not-resource`

```contract
component App:
  state page = 0
  mutation send as shape number refreshes page
  view:
    text `${page}`
```

```text
3:43 [type-refreshes-not-resource] `page` is not a resource of this component. To refresh a root resource, declare the mutation in the root and pass the save action to the child.
```

### `type-refused-idiom`

```contract
component A:
  resource xs = xs() as shape number[]
  view:
    text reduce(xs, (a, x) => a + x, 0).toString()
```

```text
4:10 [type-refused-idiom] `reduce` is refused: a total is `sum(xs)`, or `sum(xs.map(x => …))` over a field; compute any other fold in the data source and hand the view the result
```

### `type-relaunch`

```contract
component App:
  action restart:
    relaunch(1)
  view:
    button press=restart:
      text "Restart"
```

```text
3:5 [type-relaunch] `relaunch()` takes no arguments
```

### `type-remove-all-ranges`

```text
`removeAllRanges()` takes no arguments
```

### `type-request-midi-access`

```contract
component A:
  action go:
    requestMIDIAccess(true)
  view:
    button "go" press=go
```

```text
3:5 [type-request-midi-access] `requestMIDIAccess()` takes no arguments: it asks for the MIDI ports `exactMIDI()` answers
```

### `type-requires`

```text
`requires` expects `bool`, given `…`
```

### `type-resource-for-key`

```contract
type G = {
  phase: string,
}
type R = {
  id: number,
}
component A:
  state rows = [R(id=1)]
  resource got = receive(r.id) for r in rows as shape G
  view:
    text "a"
```

```text
9:32 [type-resource-for-key] `got`'s elements are `R`: add `key=r.<its id field>`, a string, number or bool no two elements share
```

### `type-resource-for-list`

```contract
type G = {
  phase: string,
}
component A:
  state url = "a"
  resource got = receive(u) for u in url as shape G
  view:
    text "a"
```

```text
6:38 [type-resource-for-list] `got`'s `for` needs a list, given `string`
```

### `type-resource-pages-cursor`

```contract
type Page = { end: string?, count: number }
component App:
  resource feed = fetch(cursor)
    pages cursor: string?
    next page => page.end
    limit 4
    as shape Page
  view:
    text "ok"
```

```text
4:19 [type-resource-pages-cursor] declare a non-optional scalar or record after `pages cursor:`. The request receives an optional token.
```

### `type-resource-pages-next`

```contract
type Page = { end: string?, count: number }
component App:
  resource feed = fetch(cursor)
    pages cursor: string
    next page => page.count
    limit 4
    as shape Page
  view:
    text "ok"
```

```text
5:23 [type-resource-pages-next] `next` returns `number`. Return `option<string>` using `some(token)` or `none` at the end.
```

### `type-resource-pages-status`

```contract
type Page = { end: string?, count: number }
component App:
  resource feed = fetch() as shape Page[4]
  derive status = capped(feed)
  view:
    text "ok"
```

```text
4:26 [type-resource-pages-status] pass one resource declared with `pages` to `capped`
```

### `type-restart-session`

```contract
routes nav:
  home "/"
  login "/login"
component App:
  action signOut:
    restartSession(path("login"))
  action leave:
    signOut()
    blur()
  view:
    button "Leave" press=leave
```

```text
9:5 [type-restart-session] This statement can run after restartSession. Move it before the restart or into a branch that keeps the session.
```

### `type-retry-not-resource`

```contract
type Page = { end: string?, count: number }
component App:
  state busy = false
  action again:
    retry busy
  view:
    text "ok"
```

```text
5:5 [type-retry-not-resource] name a resource after `retry` instead of `busy`
```

### `type-root-font-size`

```contract
component App:
  action pick:
    setRootFontSize()
  view:
    text "x"
```

```text
3:5 [type-root-font-size] `setRootFontSize(px)` takes the root font size in px, above 0 (`rem` follows it, as `:root { font-size }`), `setRootFontSize("125%")` a percentage of the host's size above 0, which keeps following it, or `setRootFontSize("medium")` for the host's own size
```

### `type-route-guard-bool`

```contract
routes nav:
  home "/" Home:
    secret "/secret" Secret:
      when count else redirect login
  login "/login" Login
component App:
  state count = 1
component Secret:
  view:
    text "Secret"
component Login:
  view:
    text "Login"
```

```text
4:7 [type-route-guard-bool] guard condition on route `secret` must have type `bool`, got `number`
```

### `type-route-guard-scope`

```contract
routes nav:
  home "/" split Page:
    when splitCollapsed(nav, "home") else redirect login
    item "/item" Page
  login "/login" Page
component App:

  view:
    outlet
component Page:
  view:
    text "Page"
```

```text
3:10 [type-route-guard-scope] Route guards run before `splitCollapsed` is available. Read it in the view or in a `derive` that no route guard uses.
```

### `type-route-pages`

```contract
routes nav:
  tab home "/" render=build pages=posts()
component A:
  view:
    text "a"
```

```text
2:29 [type-route-pages] `pages=` lists the values of one parameter; route `home` has 0
```

### `type-route-pages-impure`

```text
`pages=` on route `…` cannot read component member `…`: `pages=` must be a pure compile-time expression over literals, `data`, `fn`, and stdlib
```

### `type-route-resource-keep`

```text
route resource `…` is visit-owned and cannot declare `keep`
```

### `type-row-slot`

```text
child state `…` has no owning region
```

## Types S to Z

### `type-save-file-argument`

```contract
component A:
  action go:
    saveFile("out", "app:/data/a.json")
  view:
    button press=go:
      text "a"
```

```text
3:5 [type-save-file-argument] `saveFile` takes three strings, `saveFile("export-file", "app:/data/export.json", "export.json")`, or the text to save, `saveFile("export-file", text=body, suggestedName="note.md")`
```

### `type-scroll-by`

```text
…: an `id` string if a box scrolls, and two numbers
```

### `type-scroll-into-view`

```contract
component App:
  action go:
    scrollIntoView("feed", 3)
  view:
    column:
      button "Go" press=go
      text "Empty"
```

```text
3:20 [type-scroll-into-view] a keyed reveal needs a `list virtualized=true` with `id="feed"`. To reveal an element, use `scrollIntoView("feed")` without a key
```

### `type-send-key`

```text
Declare `…` as `parallel` or remove `key=` from this send.
Remove `…` or supply `key=` on every send to `…`.
Supply `key=` on every send to `…`.
Use `on failed(e)` or supply `key=` on every parallel send to `…`.
Use a `…` key for `…` here as on its other sends. This key has type `…`.
Use a string, number or bool as the key for `…`. This expression has type `…`.
`…` receives the key of each send to `…`, of type `…`. This parameter has type `…`.
```

### `type-send-midi`

```contract
component A:
  action go:
    sendMIDI("out", [144, 60, 100, 62, 100])
  view:
    button "go" press=go
```

```text
3:21 [type-send-midi] byte 4 is 62, a data byte where a status byte belongs (no running status): `sendMIDI(output, [144, 60, 100], at=performanceNow() + 100)` (144 is 0x90, a note-on on channel 1): an output's `id` from `exactMIDI().outputs`, the bytes of one or more whole MIDI 1.0 messages (no running status, no SysEx), then `at=` (runner milliseconds, now if left out) by name
```

### `type-send-not-mutation`

```text
`…` is not a mutation: declare `mutation … as shape T`
```

### `type-sequence-play`

```contract
component A:
  state on = false
  sequence s when on:
    play([])
  view:
    text "a"
```

```text
4:10 [type-sequence-play] `play` needs `bpm=` or `clock=`: `play(tracks, bpm=120, from=-4, countIn=clicks, ended=finished)`: a list of tracks, then `bpm=` (beats a minute), `from=` (the beat at the start; below 0 a count-in), `countIn=` (steps played once over `[from, 0)`), `clock=` (a MIDI input to follow instead: `bpm=` is then its tempo until enough ticks came), `clockOut=` and `ended=` by name
```

### `type-set-locale`

```text
"…" is not a BCP 47 tag; …
`setLocale(tag)` takes the BCP 47 tag of the language the app's strings read, `setLocale("de")`, or `setLocale("")` for the host's locale
```

### `type-set-mode`

```contract
component App:
  state v: bool = true
  action go:
    setMode(v, v)
  view:
    button("Go", press=go)
```

```text
4:13 [type-set-mode] `setMode(axis, value)` takes two strings: `setMode("dark-style", "dim")`
```

### `type-set-range-text`

```contract
component App:
  state v: bool = true
  action go:
    setRangeText(v, v)
  view:
    button("Go", press=go)
```

```text
4:5 [type-set-range-text] `setRangeText(id, text[, start, end[, selectionMode]])`: the field's id and replacement strings, optional UTF-16 offsets, and optionally `select`, `start`, `end` or `preserve` (default)
```

### `type-set-selection-range`

```contract
component A:
  state at = 0
  action jump(k: string):
    setSelectionRange("editor", "4")
  view:
    textarea id="editor" value="text" keydown=jump
```

```text
4:5 [type-set-selection-range] `setSelectionRange("id", start, end)` or `setSelectionRange("id", start, end, "backward")`: the node's `id`, the UTF-16 offsets, and optionally `forward`, `backward` or `none`. `then=action` comes last
```

### `type-shape-recursive`

```contract
type Link = {
  next: Link?,
}
component A:
  view:
    text "a"
```

```text
2:3 [type-shape-recursive] shape field `next` makes a recursive type cycle (Link -> Link); plan values are finite trees
```

### `type-shape-reserved`

```contract
routes nav:
  home "/"
type Entry = {
  url: string,
}
component App:
  view:
    text "home"
```

```text
3:1 [type-shape-reserved] `Entry` is declared by `routes`
```

### `type-share-argument`

```contract
component A:
  action go:
    share("https://example.com")
  view:
    button press=go:
      text "a"
```

```text
3:11 [type-share-argument] `share` takes named arguments: `share(title=…, text=…, url=…)`
```

### `type-share-outcome`

```contract
component A:
  mutation shared as shape bool
  action go:
    send shared = share(url="https://example.com")
  view:
    button press=go:
      text "a"
```

```text
4:5 [type-share-outcome] `share` answers `"completed"`, `"cancelled"` or `"handoff"`: declare `mutation outcome as shape string`
```

### `type-show-file-argument`

```contract
component A:
  action go:
    showFile("app:/data/plan.pdf", "Plan.pdf")
  view:
    button press=go:
      text "a"
```

```text
3:5 [type-show-file-argument] `showFile` takes an `app:/` path and an optional name, `showFile("app:/data/plan.pdf", title="Plan.pdf")`
```

### `type-sound-undeclared`

```contract
component A:
  action go:
    playSound("assets/kick.wav")
  view:
    button "go" press=go
```

```text
3:15 [type-sound-undeclared] `assets/kick.wav` is not a declared sound; declare it at the top level: `sound "assets/kick.wav"`
```

### `type-source-declared`

```text
`…` is declared `(…) as shape …`, and called as `(…) as shape …`: a call passes the declared parameters and declares the same shape
```

### `type-source-signature`

```contract
type S = {
  a: string,
}
component A:
  resource one = same("x") as shape S
  resource two = same(1) as shape S
  view:
    text one.a
```

```text
6:3 [type-source-signature] `same` takes `number` as argument 0 here and `string` elsewhere: one source, one signature
```

### `type-state-initializer`

```contract
component App:
  state ks: enum<"apple", "b">[1] = ["aple"].slice(0, 1)
  view:
    text("x")
```

```text
2:46 [type-state-initializer] state `ks` is declared `enum<"apple", "b">[1]`, and its initializer is `string[1]`: start it from a value of the declared type, or declare the type it holds
```

### `type-state-reads-request`

```text
`state …` in `…` starts from a prop that reads the … `…` of `…`: with no `if`, `match` or `for` between the two, they start together, and a state's initializer runs once, before its instance's requests are asked, so it would see only …. Read the prop in a `derive` or in the view…, or use `…` inside an `if` that waits for the answer
```

### `type-stop-propagation`

```contract
component A:
  state n = 0
  action k(name: string):
    if name == "ArrowDown":
      n = n + 1
      stopPropagation(1)
  view:
    column keydown=k testId="grid"
```

```text
6:7 [type-stop-propagation] `stopPropagation()` takes no arguments: it stops the event that ran this action (a key, focus, the pointer's down or up, a wheel) at this handler, so no ancestor's handler hears it
```

### `type-strings-argument`

```text
"…" has no `{…}` in strings/….json
`…` fills in text, so it is a number, string, or bool, not `…`
`…` is given twice
a placeholder is filled by name: `t("key", name=value)`
strings/….json chooses "…" …
```

### `type-strings-key`

```text
`t` takes its key first, as a string literal the compiler can check: `t("greeting")`
```

### `type-strings-missing`

```contract
component App:
  view:
    text t("braces")
```

```text
3:10 [type-strings-missing] `t` reads the app's strings tables, `strings/<locale>.json` beside `app.contract`; there are none
```

### `type-strings-placeholder`

```text
"…" has `{…}` in strings/….json: give it, `…=…`
```

### `type-strings-unknown-key`

```text
strings/….json has no key "…"…
```

### `type-surface-argument`

```text
`color(…)` takes one literal, as in `color("board.dot")`. To choose while the app runs, pass each colour and a value that says which one to draw
duplicate surface argument `…`
use either named or positional surface arguments (`…` is named)
```

### `type-task-gate`

```contract
component A:
  state toast = ""
  action tick:
    toast = ""
  task t when toast:
    after(60, tick)
  view:
    text "a"
```

```text
5:15 [type-task-gate] `when` takes a bool; `toast` is a string; write `toast != ""`
```

### `type-task-key`

```contract
type P = {
  x: number,
}
component A:
  state p = P(x=1)
  action tick:
    p = P(x=2)
  task t key=p:
    after(60, tick)
  view:
    text "a"
```

```text
8:14 [type-task-key] a task's `key=` is a string, number or bool, as a `for` key is; this one is P
```

### `type-template-part`

```text
a template part must be a number, string, or bool, not `…`…
```

### `type-text-range`

```contract
component App:
  state saved: TextRange? = none
  mutation result as shape RangeResult
  action insert:
    match saved:
      some(range):
        send result = commitTextRange(range=range, replacement="Buy milk")
      none:
        saved = none
  view:
    button "Insert" press=insert
```

```text
7:64 [type-text-range] `replacement=` takes the new text as `some(text)`, or `none` to only check the range, not `string`
```

### `type-timer`

```contract
component App:
  state delayMs = "250"
  state attempt = 0
  action reconnect:
    attempt = attempt + 1
  task retry when attempt < 5 key=attempt:
    after(delayMs, reconnect)
  view:
    text attempt.toString()
```

```text
7:5 [type-timer] a task needs a number of milliseconds
```

### `type-too-deep`

```text
`…` nests … levels deep, and a value nests at most …
```

### `type-undrawn-slot`

```contract
component App:
  view:
    Row():
      @footer:
        text "under"
component Row:
  slot footer
  view:
    column:
      text "row"
```

```text
6:1 [type-undrawn-slot] `Row` declares `@footer` but never draws it in its view
```

### `type-unknown`

```contract
component A:
  props:
    callback: actionfoo
  view:
    text "a"
```

```text
3:15 [type-unknown] unknown type `actionfoo`; known named types: `number`, `string`, `bool`, `unit`, `action`, `AtomEvent`, `AtomFace`, `CharacterRange`, `ClipboardEvent`, `CompositionEvent`, `DOMRect`, `DOMRectReadOnly`, `DragDataItem`, `DragEvent`, `ExactAccount`, `ExactTime`, `Failure`, `FocusEvent`, `FrameCapture`, `FrameDownload`, `FrameMessage`, `FrameNavigation`, `FrameNewWindow`, `FrameUserPrompt`, `Geometry`, `Grapheme`, `HistorySwipeEvent`, `InputEvent`, `IntersectionObserverEntry`, `KeyboardEvent`, `KeyboardGeometryEvent`, `ListActionEvent`, `MIDIMessageEvent`, `MarkdownSelection`, `MediaMetadata`, `MediaSessionActionDetails`, `MouseEvent`, `Picked`, `PointerEvent`, `PointerSample`, `RangeResult`, `ReorderEvent`, `ScrollDragEvent`, `ScrollEvent`, `ScrollMetrics`, `Selection`, `SnapEvent`, `SnapTarget`, `TextDecorationSpan`, `TextDecorations`, `TextRange`, `ToggleEvent`, `WheelEvent`
```

### `type-unknown-action`

```text
component `…` has no action `…`
```

### `type-unknown-command`

```contract
component A:
  action go:
    beep("x")
  view:
    button press=go:
      text "a"
```

```text
3:5 [type-unknown-command] `beep` is not a host command; the hosts answer blur, copyImage, copyText, deliveryActivate, deliveryCheck, fastSeek, focus, format, haptic, motion, canOpenURL, openURL, restartSession, openWindow, showPane, hidePane, load, requestFullscreen, exitFullscreen, requestPictureInPicture, exitPictureInPicture, reload, navigate, traverseHistory, stopLoading, clearStorageData, replyMessage, captureScreenshot, openDevTools, openFind, relaunch, removeAllRanges, selectText, setSelectionRange, setRangeText, setScheme, setLocale, setRootFontSize, setPageZoom, setMode, showPicker, startTrace_EXPERIMENTAL, stopTrace_EXPERIMENTAL, showModal, showPopover, hidePopover, togglePopover, share, showFile, saveFile, showOpenFilePicker, showDirectoryPicker, showSaveFilePicker, requestPermission, scrollIntoView, flashScrollIndicators, scrollBy, postMessage, sendGameMessage, preventDefault, stopPropagation, observe, observeAttributes, observeError, close, setWindowOpacity, setWindowAlwaysOnTop, setWindowIgnoreMouseEvents, hideWindow, playSound, playSounds, stopSounds, setSounds, requestMIDIAccess, sendMIDI; add a module's operation to its `use` line
```

### `type-unknown-component`

```contract
component App:
  view:
    Notes()
```

```text
3:5 [type-unknown-component] unknown component `Notes`; declared components: `App`
```

### `type-unknown-enum`

```text
unknown enum `…`
```

### `type-unknown-field`

```contract
type S = {
  a: string,
}
component A:
  resource s = s() as shape S
  view:
    text s.b
```

```text
7:12 [type-unknown-field] `S` has no field `b`; available fields: `a`; did you mean `a`?
```

### `type-unknown-function`

```contract
type Router = {
  label: string,
}
component App:
  resource value = loadRouter() as shape Router
  derive invalid = open(value, "/")
  view:
    text "home"
```

```text
6:20 [type-unknown-function] declare `routes` to use `open`
```

### `type-unknown-name`

```contract
component A:
  view:
    text missing
```

```text
3:10 [type-unknown-name] unknown name `missing`
```

### `type-unknown-prop`

```contract
component Empty:
  view:
    text "No props"
component App:
  view:
    Empty(extra=true)
```

```text
6:11 [type-unknown-prop] `Empty` has no prop `extra`; this component declares no props
```

### `type-unknown-slot`

```contract
component App:
  view:
    Row():
      @fotter:
        text "under"
component Row:
  slot footer
  view:
    column:
      text "row"
      @footer
```

```text
4:7 [type-unknown-slot] `Row` has no slot `@fotter`; available slots: `@footer`; did you mean `@footer`?
```

### `type-unknown-variant`

```text
`…` has no variant `…`; declared variants: …
```

### `type-visit-visible`

```contract
routes nav:
  home "/" Home
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Home:
  view:
    text (visitVisible() ? "Shown" : "Covered")
```

```text
9:11 [type-visit-visible] `visitVisible()` takes no arguments and is read only in the `when` of a `task` or of a request, in the component of a page or one that the page uses. The root component is not a page
```

### `type-when-not-bool`

```text
`…`'s `when` is a `bool`, given `…`
```

### `type-window-opacity`

```text
`setWindowOpacity(opacity[, durationMs])` takes an opacity from 0 to 1 and an optional nonnegative duration in milliseconds
```

### `type-write-add-key`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.add(Note(id="a", title="b"))
  view:
    text "ok"
```

```text
9:26 [type-write-add-key] `add` generates `id`; omit it from `Note(…)` or use `put` with the key
```

### `type-write-argument`

```text
give a collection write exactly one argument
```

### `type-write-key-change`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.set("a", id="b")
  view:
    text "ok"
```

```text
9:26 [type-write-key-change] `set` cannot change the key `id`; `remove` the row and write it again with `add` or `put`
```

### `type-write-record`

```text
give the write a `…(field=value, …)` constructor
```

### `type-write-remove-key`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.remove(1)
  view:
    text "ok"
```

```text
9:24 [type-write-remove-key] give `remove` one string key
```

### `type-write-result-name`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit(saved: string):
    write saved = notes.remove(saved)
  view:
    text "ok"
```

```text
9:11 [type-write-result-name] `saved` is already visible here; choose a distinct write result name
```

### `type-write-result-value`

```contract
type Note = {
  slug: string
  title: string,
}
collection notes: Note key slug origin:
  order (slug)
component Notes:
  state lastId = ""
  action add:
    write made = notes.add(Note(title="new"))
    lastId = made.slug
  view:
    text lastId
```

```text
11:14 [type-write-result-value] read `made` with `pending(made)`, `failed(made)` or `failure(made)`
```

### `type-write-set-field`

```contract
type Note = {
  id: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.set("a")
  view:
    text "ok"
```

```text
8:17 [type-write-set-field] shape `Note` has no field but its key `id` for `set` to change
```

### `type-write-set-key`

```contract
type Note = {
  id: string
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action edit:
    write notes.set()
  view:
    text "ok"
```

```text
9:17 [type-write-set-key] give `set` the row's string key first: `notes.set(row.id, title=value)`
```

### `type-write-target`

```contract
component Rows:
  action change:
    write notes.remove("a")
  view:
    text "ok"
```

```text
3:11 [type-write-target] `notes` is not a collection here; declare the collection in the file that uses it
```

## Analysis

### `analyze-action-arity`

```contract
component A:
  state n = ""
  action pick(id: string):
    n = id
  provide:
    press = pick
  view:
    Row()
component Row:
  inject:
    press: action
  view:
    button press=press testId="r":
      text "r"
```

```text
13:18 [analyze-action-arity] `Row.press` requires 0 (or 1, the last its `MouseEvent`) action parameter(s), but this binding to `pick` supplies 0 of its 1
  11:5: action interface declared here
  6:5: bound to `pick` here; 1 parameter(s) remain
```

### `analyze-app-not-root`

```text
`app ... uses [...]` belongs to the app's root file
```

### `analyze-arranged-panes`

Read the full message for this ID in the compiler output for your program.

### `analyze-change-cycle`

```contract
enum Mode = A | B
component App:
  state mode: Mode = Mode.A
  state k = 1
  task t when k > 0 key=k:
    change(bump)
  action bump:
    match mode:
      A:
        k = k + 1
      B:
        let _x = 0
  view:
    text `${k}`
```

```text
5:3 [analyze-change-cycle] `task t` can change its own gate or key through its action or another change task. Use a derive for pure values; a change action must not write or refresh an input of its trigger
```

### `analyze-control-parent`

```text
`action` requires a button inside a canvas
```

### `analyze-duplicate-arg`

```text
`…` given twice
```

### `analyze-handler-arity`

```contract
component A:
  state n = 1
  action set(v: number):
    n = v
  view:
    button press=set:
      text "a"
```

```text
6:12 [analyze-handler-arity] `press=set` calls `set` with nothing; declare `action set`, or `action set(event: MouseEvent)` for its `MouseEvent`
```

### `analyze-handler-shape`

This example assumes `app.json` lists `step-strip` in `modules`. Without that declaration, the build reports `bake-unknown-module` first.

```contract
component A:
  view:
    step-strip width=320 playing=true
```

```text
3:26 [analyze-handler-shape] `playing=` needs an action name or `action(args)`; on `step-strip` `playing` is an event, so give the module prop another name
```

### `analyze-handler-type`

```text
`reorderdrop` supplies string and option<string>, then optionally a `ReorderEvent`. To move all the rows that the list's `bind` selects, take their keys as `string[]` in place of the string
`…` supplies only numeric payload parameters
```

### `analyze-no-component`

```contract
type Todo = {
  title: string,
}
```

```text
1:1 [analyze-no-component] a file needs a component
```

### `analyze-property-read`

Read the full message for this ID in the compiler output for your program.

### `analyze-resource-clock`

```text
resource `…`: performanceNow() changes its arguments every frame and re-requests data; sample the clock into state in an action, then pass that state (or refresh on one shared timer)
```

### `analyze-resource-pages-clock`

```contract
component App:
  state step = 1
  resource feed = fetch(cursor)
    pages cursor: number
    next(page, prev) => some(tick)
    limit 4
    as shape number
  derive tick = performanceNow()
  view:
    text "ok"
```

```text
4:5 [analyze-resource-pages-clock] the query for `feed` reads `performanceNow()`. Sample the clock into state in an action so the query stays stable between pages.
```

### `analyze-resource-pages-cycle`

```contract
component App:
  state step = 1
  resource feed = fetch(cursor)
    pages cursor: number
    next(page, prev) => some(size)
    limit 4
    as shape number
  derive size = feed.length
  view:
    text "ok"
```

```text
4:5 [analyze-resource-pages-cycle] `feed` reads its own result or status. Base the request and gate on independent inputs and use the reply parameter in `next`.
```

### `analyze-root-props`

```contract
component A:
  props:
    x: number
  view:
    text "a"
```

```text
1:1 [analyze-root-props] the root component (the first in the file) takes no props
```

### `analyze-routes-not-root`

```contract
routes nav:
  home "/"
type Shared = {
  label: string,
}
```

```text
1:1 [analyze-routes-not-root] `routes` belongs to the app's root file
```

### `analyze-send-assigned`

```contract
component App:
  mutation answer as shape number
  action ask:
    send answer = read()
    answer = none
  view:
    button "ask" press=ask
```

```text
5:5 warning [analyze-send-assigned] `ask` both sends `answer` and assigns it on one path: it sends in `ask` at line 4 and assigns in `ask` at line 5. A send is asked when the action runs; once the writes land, a request still in flight for a mutation the action assigned is forgotten and its reply dropped, and `answer` keeps the assigned value, whichever line comes first. To clear an old result before a retry, keep the send and hide the result while `pending(answer)`; to sign out, forget the sign-in mutation here and send the logout through a mutation of its own; to dismiss an answer, assign alone
```

### `analyze-send-twice`

```contract
component App:
  mutation saved as shape string
  action save:
    send saved = save("a")
  action enter:
    save()
    save()
  view:
    button press=enter testId="go":
      text "go"
```

```text
4:5 [analyze-send-twice] `enter` sends `saved` twice on one path: in `save` (called at line 6) and in `save` (called at line 7). Only the last send's reply reaches `saved`: send once, use a mutation per request, or declare `mutation saved … queue` to run both in order
  4:5: `saved` is sent here first
```

### `analyze-sequence-clock`

```contract
component A:
  state on = false
  sequence s when on:
    play([], bpm=60 + performanceNow())
  view:
    text "a"
```

```text
4:18 [analyze-sequence-clock] `sequence s`'s `bpm` reads `performanceNow()`. `play`'s arguments are re-read at commits, not as the clock moves; the runner times each step from the beat, so say where in the pattern a step falls (`beat=`), not when
```

### `analyze-shortcut-keys-stale`

```text
.shells/keys.json is older than …: it names the keys of the game's last GPU build; a web or native build rewrites it
no .shells/keys.json, so button shortcuts are not checked against the game's `Actions`; a web or native build writes it
```

### `analyze-shortcut-meta-only`

```text
`aria-keyshortcuts` "…" has no Control chord beside it: on Windows `Meta` is the Windows key, whose chords the shell takes before the app hears them, and a host matches a chord as written, so this shortcut never fires there; …
```

### `analyze-shortcut-web-off`

```text
`aria-keyshortcuts` "…" does nothing in a browser until app.json turns shortcuts on; add `"web_shortcuts": {}` to app.json
```

### `analyze-shortcut-windows-reserved`

```text
`aria-keyshortcuts` "…" is a chord Windows keeps for …, so on Windows it never activates this control; choose another
```

### `analyze-shortcut-world-key`

```text
`aria-keyshortcuts` "…" takes … pressed with … held: while this control shows, surface `…` does not hear that press as …, though … with other modifiers still reaches it; the shortcut activates the control first on every host; …
```

### `analyze-surface-arguments`

Read the full message for this ID in the compiler output for your program.

### `analyze-surface-declaration`

```text
expected surface names mapped to argument declarations with a `name` string
```

### `analyze-surface-shader`

```text
`exactSurface("…")` could read more than one shader canvas: give each canvas an `id` of its own
`shader` needs `src`, a WGSL file under assets/: `shader(src="assets/fog.wgsl")`
surface … takes no color(…). Only a Rust type under "surfaces" in app.json gets a colour.
```

### `analyze-task-delay-clock`

```contract
component App:
  state count = 0
  action retry:
    count = count + 1
  task backoff key=count:
    after(performanceNow(), retry)
  view:
    text count.toString()
```

```text
6:11 [analyze-task-delay-clock] `task backoff`'s computed `after` delay reads `performanceNow()`. Use a duration from state such as `after(backoffMs, …)`. The timer measures from the commit that arms it.
```

### `analyze-task-gate-clock`

```contract
component A:
  state n = 1
  action tick:
    n = n + 1
  task t when performanceNow() < 1000:
    every(60, tick)
  view:
    text "a"
```

```text
5:15 [analyze-task-gate-clock] `task t`'s gate reads `performanceNow()`. A gate is read at commits, not as the clock moves, so an `after` gated on `performanceNow()` cannot be dropped before it fires, and an `every` stops up to an interval late. Gate on state (`toast != ""`) and let `after(5000, …)` measure the time
```

### `analyze-theme-not-root`

```text
`theme` belongs to the app's root file: a package's views use the app's names
```

### `analyze-then-self-send`

```contract
component App:
  mutation saved as shape string on failed(e):
    commit()
  action commit:
    send saved = save()
  view:
    button "Save" press=commit
```

```text
5:5 [analyze-then-self-send] The failure handler for `saved` cannot send it again (it calls `commit` at line 3, which sends it). Retry from a separate action after user input
```

### `analyze-undeclared-capability`

```contract
app App uses []
component App:
  action copy:
    copyText("hi")
  view:
    button("Copy", press=copy)
```

```text
4:5 [analyze-undeclared-capability] `copyText(...)` requires `clipboard` in `app App uses [...]`
```

### `analyze-unknown-action`

```contract
component A:
  state n = 1
  view:
    button press=n:
      text "a"
```

```text
4:12 [analyze-unknown-action] `n` is not an action
```

### `analyze-unknown-capability`

```contract
app App uses [telepathy]
component App:
  view:
    text("hi")
```

```text
1:15 [analyze-unknown-capability] unknown capability `telepathy` in `app App uses [...]`: known capabilities are `http("origin")`, `routes`, `timers`, `storage`, `audio`, `camera`, `clipboard`, `files`, `haptics`, `midi`, `open-url`, `share`, `wakelock`, `window`, or a declared `module` name
```

### `analyze-unknown-component`

```text
unknown component `…`; …
```

## Routes

### `route-detent-target`

```text
Remove -exact-detent-change on … and display the requested stop or use responsive layout.
```

### `route-detents`

```contract
routes nav:
  home "/" Home detents="medium"
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
2:17 [route-detents] `detents=` belongs only on a `modal` or `modal-on-compact` route or an adaptive inspector (route `home`)
```

### `route-duplicate`

```contract
routes nav:
  home "/"
  home "/other"
component App:
  view:
    text "home"
```

```text
3:3 [route-duplicate] duplicate route home
```

### `route-guard-cycle`

```contract
routes nav:
  home "/" Home:
    when ok else redirect nested
    nested "/p/nested" Nested
component Home:
  view:
    text "Home"
component Parent:
  view:
    text "P"
component Nested:
  view:
    text "N"
```

```text
3:5 [route-guard-cycle] route guard redirect cycle involving `nested` -> `nested`: all its guards can refuse at once. Redirect to a page without a guard, or with the opposite one, as `!signedIn` is of `signedIn`. Opposites do not count if they read `nav`
```

### `route-guard-next-type`

```text
guard on route `…` redirects to `…` and passes the refused address in its query `next`, so `next` must be a `string` and not `…`. Rename the query if it means something else
```

### `route-guard-pending-pure`

```contract
routes nav pending=BadPending:
  home "/" Home
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
component BadPending:
  props:
    label: string
  view:
    text label
```

```text
1:12 [route-guard-pending-pure] `pending=` component `BadPending` on `routes` must be a pure view with no required props, resources, or mutations
```

### `route-guard-resource-shape`

```text
guard on route `…` reads resource `…`, which must be an ungated, zero-argument root resource without `for` or `pages`: guard on a state instead, and set it when the answer arrives
```

### `route-guard-static-render`

```contract
routes nav:
  home "/" Home:
    secret "/secret" Secret render=build:
      when ok else redirect login
  login "/login" Login
component Home:
  view:
    text "Home"
component Secret:
  view:
    text "Secret"
component Login:
  view:
    text "Login"
```

```text
3:29 [route-guard-static-render] guarded route `secret` cannot use `render=build` or `render=cached`
```

### `route-guard-target`

```contract
routes nav:
  notes "/" NotesList:
    when signedIn else redirect nonexistent
component NotesList:
  view:
    text "Notes"

component NotFound:
  view:
    text "404"
```

```text
3:5 [route-guard-target] guard on route `notes` redirects to unknown route `nonexistent`
```

### `route-guard-target-params`

```contract
routes nav:
  home "/" Home:
    secret "/secret" Secret:
      when ok else redirect errPage
  errPage "/err/:code" ErrPage
component Secret:
  view:
    text "Secret"
component ErrPage:
  props:
    code: string
  view:
    text code
```

```text
4:7 [route-guard-target-params] guard on route `secret` cannot redirect to `errPage` because target routes may not require path or query parameters
```

### `route-handoff-target`

```text
Remove handoff=true on … or build for iOS.
```

### `route-no-match`

```contract
routes nav:
  home "/"
  notfound
component App:
  action visit:
    nav = open(nav, "/missing")
  view:
    text "home"
```

```text
6:21 [route-no-match] no route matches `/missing`
```

### `route-pages-collision`

```text
`pages=` on route `…` produces `…`, which collides with a declared `redirect`
`pages=` on route `…` produces `…`, which collides with a page of route `…`
`pages=` on route `…` produces `…`, which collides with literal route `…`
```

### `route-pages-duplicate`

```text
`pages=` on route `…` contains duplicate or case-colliding segment … (`…`)
```

### `route-pages-eval`

```text
`pages=` on route `…` trapped during compile-time evaluation: …
failed to decode `pages=` bytecode on route `…`: …
```

### `route-pages-invalid-segment`

```text
`pages=` on route `…` item … (…) is not a valid URL segment
`pages=` on route `…` item … (…): …
```

### `route-pages-limit`

```text
`pages=` on route `…` brings the app total to … pages. Reduce the combined `pages=` lists to … entries or fewer
```

### `route-pages-param-type`

```text
`pages=` on route `…` item … (…): …
```

### `route-param-type`

```contract
routes nav:
  home "/"
  item "/item/:id" Item
component App:
  view:
    main:
      outlet
component Item(id: number):
  view:
    text(`Item ${id}`)
```

```text
3:3 [route-param-type] `Item` takes `id: number`, but `:id` on route `item` is a `string`: write `:id: uint`, or declare `id: string`
```

### `route-parent-param`

```contract
routes nav:
  home "/":
    post "/post/:post":
      edit "/edit"
component App:
  view:
    text "home"
```

```text
4:7 [route-parent-param] edit cannot supply its parent's parameters
```

### `route-pattern`

```contract
routes nav:
  home "/"
  wildcard "/posts/*"
component App:
  view:
    text "home"
```

```text
3:3 [route-pattern] invalid pattern for wildcard
```

### `route-query-duplicate`

```text
`path("…", ...)` sets query parameter `…` twice
```

### `route-query-unknown`

```text
`path("…", ...)` cannot set `_context` without multiple declared tabs
route `…` has no declared query parameter `…`
```

### `route-redirect`

```contract
routes nav:
  notes "/" NotesList:
    note "/notes/:id: uint" NoteDetail
  redirect "/notes/:id: uint" -> note
component NoteDetail:
  props:
    id: number
  view:
    text `${id}`

component NotFound:
  view:
    text "404"
```

```text
4:3 [route-redirect] Redirect /notes/:id to note and route note both match /notes/0. Choose disjoint patterns.
```

### `route-result`

```text
Declare the result parameter type, as in `action choose(value: string)`.
Name an action of this visit with one typed parameter that writes local state, such as `result=choose`.
No push supplies a result action for `…`. Add `result=choose` on push or use plain Back.
Push a named destination with a route component, as in `push(nav, path("pick"), result=choose)`.
The result has type `…`. Return `…` to match the receiving action.
Use `result` in a route component or open a visit-local `dialog`.
Use a receiving action on the routed editor that reads only local state and its result parameter.
Use the same result type for every push of `…`.
```

### `route-result-target`

```text
`…` cannot deliver `result=` on push or back. Open a visit-local `dialog` and pass the action directly.
```

### `route-root`

```contract
routes nav:
  tab search "/search"
component App:
  view:
    text "search"
```

```text
2:3 [route-root] the first tab's root must be `/`, or declare `notfound`
```

### `route-shadowed`

```contract
routes nav:
  home "/"
  person "/people/:person"
  newPerson "/people/new"
component App:
  view:
    text "home"
```

```text
4:3 [route-shadowed] person and newPerson both match /people/new. Declare newPerson first. Of two routes that match one URL, the first in the table opens it.
```

### `route-sheet-options`

```contract
routes nav:
  home "/"
  chooser "/chooser" modal detents="300 large" android.detents="300 300" undimmed="300"
component App:
  view:
    text "a"
```

```text
3:74 [route-sheet-options] use a stop that occurs exactly once in each declared detent list for `undimmed` on a modal or modal-on-compact route (route `chooser`)
```

### `route-sheet-target`

```text
Omit `-exact-sheet-placement` on … to use the platform placement.
```

### `route-shell`

```text
`shell=` on `routes` takes a component name (e.g. `shell=ShopShell`)
```

### `route-sizing`

```text
Use a positive number literal for form `width` or omit it.
`…` cannot set a form sheet’s preferred width. Omit `width` to use the platform size.
use one `sizing="form"` or `sizing="page"` on a modal or modal-on-compact route (route `…`)
```

### `route-split-depth`

```contract
routes nav:
  a "/" split A:
    b "/b" split B:
      c "/b/c" split C:
        d "/b/c/d" D
component B:
  view:
    text "B"
component C:
  view:
    text "C"
component D:
  view:
    text "D"
```

```text
4:7 [route-split-depth] `split` on route `c` exceeds maximum depth of two nested splits (three columns)
```

### `route-split-empty`

```text
`default=` component `…` on split route `…` must be a pure view with no required props, resources, or mutations
`default=` on split route `…` must name a component
`default=` on split route `…` names unknown component `…`
`empty=` component `…` on split route `…` must be a pure view with no required props, resources, or mutations
`empty=` on split route `…` must name a component
`empty=` on split route `…` names unknown component `…`
```

### `route-split-field`

```contract
routes nav:
  home "/" Home width=320
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
2:17 [route-split-field] `width` needs a split or a modal with `sizing="form"` (route `home`)
```

### `route-split-leaf`

```contract
routes nav:
  home "/" split Home
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
2:3 [route-split-leaf] `split` on route `home` has no non-modal child route to project into its detail column; nest a child route or remove `split`
```

### `route-split-modal`

```contract
routes nav:
  home "/" Home:
    sheet "/s" split modal Sheet:
component Home:
  view:
    text "Home"
component Sheet:
  view:
    text "Sheet"
component Child:
  view:
    text "Child"
```

```text
3:5 [route-split-modal] `split` on route `sheet` cannot be combined with `modal`, `fullscreen`, `modal-on-compact`, `inspector`, or `notfound`
```

### `route-split-target`

```text
This host cannot read splitCollapsed. Use empty= for the initial detail or a host bridge for the split state.
This host shows one screen of a split at a time, so `visitVisible()` cannot follow the panes. Remove `split` from the route in this entry, or move the task or request to the root component and compare `top(nav).name` in its `when`.
`…` cannot hide a split's pane. Keep … for iOS and macOS.…
```

### `route-split-width`

```contract
routes nav:
  home "/" split Home width=600 minWidth=500:
    child "/c" Child
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
component Child:
  view:
    text "Child"
```

```text
2:3 [route-split-width] `minWidth=500` on split route `home` must be greater than `width=600`
```

### `route-template`

```contract
routes nav:
  home "/":
    post "/post/:post"
component App:
  action visit(id: string):
    nav = push(nav, `/post/${id}`)
  view:
    text "home"
```

```text
6:21 [route-template] a computed location is `path("route", …)`, which encodes each parameter (a `/` or `%` in a template's would make another location): write `path("post", id)`
```

### `route-unknown`

```contract
routes nav:
  home "/"
component App:
  action visit:
    nav = push(nav, path("missing"))
  view:
    text "home"
```

```text
5:21 [route-unknown] unknown path route `missing`; available routes: `home`
```

### `route-window-policy`

```contract
routes nav:
  home "/" Home window=invalid
component App:
  view:
    outlet
component Home:
  view:
    text "Home"
```

```text
2:17 [route-window-policy] `window=` on route `home` must be one of `current`, `reuse`, `single`, or `new` (and cannot be set on `notfound`)
```

## Lowering A to C

### `lower-a11y-merge-conflict`

```contract
component App:
  action go:
    let _noop = 0
  view:
    button(press=go, a11y-merge=true, aria-label="Custom"):
      text("A")
```

```text
5:39 [lower-a11y-merge-conflict] `a11y-merge=true` conflicts with an explicit `aria-label=` on the same element; remove one
```

### `lower-a11y-merge-dynamic-list`

```contract
type X = { id: string }
component App:
  state xs = [X(id="1")]
  action go:
    let _noop = 0
  view:
    button(press=go, a11y-merge=true):
      for x in xs key=x.id:
        text(x.id)
```

```text
8:7 [lower-a11y-merge-dynamic-list] `a11y-merge=true` cannot merge across a `for` loop: provide an explicit `aria-label=` instead
```

### `lower-a11y-merge-empty`

```contract
component App:
  action go:
    let _noop = 0
  view:
    button(press=go, a11y-merge=true):
      column
```

```text
5:22 [lower-a11y-merge-empty] `a11y-merge=true` found no visible text or child `aria-label`/`alt` to merge
```

### `lower-account-admission`

```text
the account plan did not pass app admission
```

### `lower-action-as-value`

```text
`…` is an action, not a value
```

### `lower-action-prop`

```text
action prop `…` on `…` must name an action or `action(args)`
```

### `lower-alert-part`

```contract
component App:
  state busy = false
  state name = ""
  action edit(v: string):
    name = v
  action pick(v: string):
    name = v
  view:
    column:
      dialog id="c" role="alertdialog" aria-label="Couldn’t Save" testId="c":
        text "Words" alertPart="message"
        button commandfor="c" command="close" testId="ok":
          text "OK"
```

```text
11:22 [lower-alert-part] `alertPart` is the compiler's: it groups an alert's title, message and buttons itself. Write the alert's texts and buttons as the dialog's rows
```

### `lower-alertdialog`

```text
A closing button without `press` is already Cancel. Leave off `-exact-button-role` or add a `press` action.
An action sheet cannot take `-exact-return-presses="default"`. Remove it or use an alert with text, one cancel and at most three buttons
An alert has only one Cancel button. Remove the second cancel role.
An alert has room for one `image`, outside `for`. Remove this one, or use a plain `dialog`.
An alert takes one direct checkbox before its buttons, outside `if`, `match` and `for`. Include a Cancel button and at most two actions. For other layouts use a plain `dialog`.
An alert's Cancel must always be available. Remove `disabled`, `inert` and `destructive` from this button.
Give the alert a literal `id` and its Cancel button the same `commandfor` and `command="close"`.
Only one visible alert button can take `-exact-return-presses="default"`. Remove it from the other button
The Cancel button also runs `…` on Escape or Back, which supply no press event. Give the button an action that takes no parameter.
The Cancel button supplies the alert's `cancel=` action. Remove `cancel=` from the dialog or leave the button without a role and `press`.
Use a labelled, bound checkbox without `switch`, as in `input type="checkbox" bind=suppress aria-label="Do not ask again"`.
`…` cannot show a checkbox in a native alert. …
alertdialog `dialog` `…` cannot take `closedby="…"`: …
alertdialog `…` cannot be presented as a native confirmation: a `…` row is not text, an action or the cancel; a modal you lay out yourself is a sheet, a route with `navigationPresentation="modal"` (`contract vocab navigation-stack`). Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: a cancel inside `for` can repeat, and there is at most one. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: a second cancel; there is at most one. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: a text field belongs to the alert's shape, a prompt: with it one cancel and at most three buttons in all, none under `for`. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: this `button` has no `press` and does not hide it, so it is neither an action nor the cancel. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: this action's `press` does not also hide it (…). Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` cannot be presented as a native confirmation: …. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and …) and at most one cancel (a `button` with … and no `press`, or a dialog button with `press` and `-exact-button-role="cancel"`)
alertdialog `…` has no action: give it a `button` with `press` and …, or make it an alert that tells, with explanatory `text` and its one closing `button`
alertdialog has a second text field; a prompt asks one thing (one `input`, or one on each arm of an `if` or `match`)
alertdialog has a text field inside `for`, which can repeat, and a prompt has one
```

### `lower-align-self-on-block`

```contract
component App:
  view:
    scroll flex=1:
      column max-width=860 align-self="center":
        text "Tools"
```

```text
4:28 warning [lower-align-self-on-block] `align-self` does nothing here: the `scroll` around this box is `display: block`, as in CSS, and `align-self` places a child of a `row`, a `column` or a grid only. To center this box, write `margin-left="auto" margin-right="auto"` in place of `align-self`
```

### `lower-anatomy-control`

```contract
component App:
  parts:
    face: paint
  view:
    button "Go" part="face"
```

```text
5:17 [lower-anatomy-control] part `face` of `App` is a button the platform draws as its own here: a native button's part takes the `control` group alone (`face: control`); write `appearance="none"` for the authored pressable, which takes the other groups
```

### `lower-anatomy-group`

```contract
component App:
  parts:
    surface: paint colour
  view:
    column part="surface":
      text "a"
```

```text
3:20 [lower-anatomy-group] part `surface` of `App`: `colour` is no row group (paint, text, shape, space, control)
```

### `lower-anatomy-part`

```contract
component App:
  parts:
    surface: paint
  view:
    column part="surface":
      text "a" part="title"
```

```text
6:16 [lower-anatomy-part] `part="title"`: `App` declares no part `title` (its `parts`: `surface`)
```

### `lower-anatomy-row`

```contract
style Dim:
  :disabled:
    color="#888888"

component App:
  parts:
    surface: paint
  view:
    button part="surface" class=Dim appearance="none":
      text "a"
```

```text
3:5 [lower-anatomy-row] `:disabled color` in `style Dim`, which `class` brings to part `surface` of `App`: the part takes `paint`, and a class brings a part only its groups' rows
```

### `lower-anatomy-slot`

```text
a `…` on the slot's chain in `…`: …, and the slot's fill would not show
```

### `lower-anatomy-slot-placement`

```text
`children` in `…` is …. Place it once outside any branch, loop or component call. For conditional or forwarded content, declare `@content: view` in place of `slot`, place `@content` in the body and fill `@content:` at the call.
`…` declares `slot` and places no `children`: a library component places its slot once
`…` places `children` again (the first at line …): a library component places its slot once
```

### `lower-animation-longhand`

```contract
keyframes breathe:
  from opacity=0
component App:
  state on = true
  view:
    text "a" animation="breathe" animation-duration="1"
```

```text
6:34 [lower-animation-longhand] `animation-duration`: `1` is not a time: a time is a number with `s` or `ms` (`0.3s`, `300ms`)
```

### `lower-animation-name`

```contract
component A:
  view:
    text "a" animation="pulse 1s infinite"
```

```text
3:24 [lower-animation-name] `animation` names `pulse`, and no `keyframes pulse` is declared
```

### `lower-animation-target`

```text
`keyframes …` animates `r`, which only a `circle` has
```

### `lower-appearance`

```text
A wheel has no headings for `optgroup`. Remove `appearance="-exact-wheel"` to keep the usual control
A wheel needs a fixed appearance. Write the literal `appearance="-exact-wheel"` on the `select` or omit `appearance` for the menu.
A wheel needs a single-choice `select`. Remove `appearance="-exact-wheel"` to keep the usual control
An inline wheel cannot use `…`. Remove `appearance="-exact-wheel"` to keep the usual control
Choose between "-exact-thumbless" and "auto" for a slider's `appearance`.
Each option on a wheel has one line. Remove `appearance="-exact-wheel"` to keep the usual control
Write `appearance="-exact-wheel"` for an iOS wheel or omit `appearance` for the menu
`appearance="-exact-stepper"` is for an `input type="range"`, whose value is always a number from `min` to `max`
`appearance="-exact-thumbless"` is for an `input type="range"`. Remove it here.
`appearance="textfield"` is for a text field (an `input`, a `textarea`): it drops a number input's stepper and changes nothing else. Write `"auto"` or `"none"` here
`…`: a native field draws its own background, border and corners; to draw your own, write `appearance="none"`
a `button`'s `appearance` is a literal: `"auto"` (the platform's own button) or `"none"` (the bare box). To switch between them, write `if` with two buttons
a text field's `appearance` is a literal: `"auto"` (the platform's own field), `"textfield"` (the same, without a number field's stepper) or `"none"` (the bare box). To switch between them, write `if` with two fields
…. Remove `appearance="-exact-wheel"` to keep the usual control
```

### `lower-arrow-parameters`

```text
a callback takes the item and its index
```

### `lower-arrow-position`

```text
a callback is an arrow function
an arrow function is only the argument of `xs.map(…)` or `xs.filter(…)`
```

### `lower-asset-path`

```text
… `…` is a role. On a map, write its SF Symbol, `symbol:sf/…`.
… `…` is no SF Symbol. Write `symbol:sf/<name>`.
… `…` is not a file of the app. Add a GeoJSON file under assets/ and write "assets/<name>", or write an https:// address.
… `…` is not a file of the app. Add a PNG or JPEG file under assets/ and write "assets/<name>".
… `…` is outside assets/, the folder every host ships the app's pictures and media from; move the file under assets/ and write "assets/…"
… `…` spells the …/ folder in another case, which a case-sensitive file system (Linux, a web server) does not find; write it "…/…" in lowercase
```

### `lower-atom-duplicate`

```text
`atom …` is declared twice
`…` and `…` in one `atoms` list both match `…="…"`: every span has at most one kind
```

### `lower-atom-field`

```contract
component App:
  state open = ""
  action pressed(e: AtomEvent):
    open = e.href
  view:
    text "By [Sam](who:1)" markup="markdown" atompress=pressed
```

```text
6:46 [lower-atom-field] `atompress` needs `atoms` on the same text. Name the declared kinds in `atoms`.
```

### `lower-atom-style`

```text
Use `button` (the default), `link` or `none` for `atom …`. For inline text use `role="none"`. ARIA has no `text` role.
`atom …` has a border width and no style: a border draws only with `border-style="solid"` (CSS's initial `none` draws none), or write `border="…px solid <colour>"`
`atom …` needs its form: `link="scheme:"`, `link="relative"` or `prefix="@"`
`atom …` takes one form; it has `…` and `…`
`atom …` takes the `:hover` and `:checked` states (the pointer over it, the selection exactly it); `:…` is not one
`atom …`'s `…` takes …
`atom …`'s `…` …
```

### `lower-atom-unknown`

```text
no `atom …` is visible here…
```

### `lower-attr-tag`

```contract
component A:
  view:
    image src="picture.png"
```

```text
3:11 [lower-attr-tag] write the source as the image's first argument, `image url`: an `image` takes no `src`
```

### `lower-attr-type`

```contract
component A:
  view:
    text true
```

```text
3:10 [lower-attr-type] `text` takes a string; this expression is `bool`: interpolate it in a template, `${…}`, or write `x.toString()`
```

### `lower-attr-value`

```contract
component A:
  view:
    column width=true:
      text "a"
```

```text
3:12 [lower-attr-value] `width=true` — a style value is a number or a string, not a bool
```

### `lower-back-twice`

```contract
component App:
  state closed = 0
  action back:
    closed = closed + 1
  action close(v: number):
    closed = v
  view:
    main navigationKey="root" navigationBack="close":
      column navigationKey="home":
        button id="close" press=back:
          text "Close home"
      column navigationKey="detail":
        text "Detail"
```

```text
10:9 warning [lower-back-twice] this is the route's Back control (`id="close"`, which the root's `navigationBack` names), drawn in the page: on iOS a pushed route's navigation bar has the system Back button, which presses this one, so the screen shows two. Delete it, and the platform's Back still goes back (the bar's button, the edge swipe, the browser's Back), through the root's `navigate` or the router's own back; or move it into the route's `header` beside one `text role="heading"`, where it is the bar's Back button; or, for a full-bleed screen that draws its own chrome, say `navigationBar="none"` on the route (`contract vocab navigation-stack`)
```

### `lower-border-no-style`

```contract
component App:
  state name = ""
  view:
    column:
      input bind=name aria-label="Name" border-width=1 border-color="-exact-separator"
```

```text
5:41 warning [lower-border-no-style] this `input` has a `border-width` and no `border-style`, so no border is drawn: as in CSS, `border-style` starts as `none`. Add `border-style="solid"`
```

### `lower-button-content`

```contract
component App:
  view:
    button appearance="auto" buttonStyle="bordered":
      image "symbol:icon.two" -exact-symbol-rendering="multicolor"
      text "Colours"
```

```text
4:7 [lower-button-content] a native button's `symbol:` image needs a symbol role, an icon token or a nonempty SF Symbol name
```

### `lower-button-context`

```contract
component App:
  view:
    column:
      column popover="auto" id="menu":
        view:
          Item()
          Item()
component Item:
  view:
    button appearance="auto":
      text "x"
```

```text
10:5 [lower-button-context] a native button cannot be inside a menu row (put the button directly in the popover or its section) in this version: write a custom `button` (without `appearance="auto"`) there
```

### `lower-button-stacks`

```contract
component App:
  action send:
    focus("x")
  view:
    button appearance="none" width="10rem" press=send:
      svg width=20 height=20 viewBox="0 0 20 20":
        circle cx=10 cy=10 r=8
      text "Send times"
```

```text
5:5 warning [lower-button-stacks] this `button` stacks its children, so the icon is on a line of its own and not beside the text; the native hosts put it at the left edge. Write `display="flex" align-items="center" justify-content="center" gap=8` on the `button` to put them side by side, and `flex-direction="column"` as well to centre the icon over the text
```

### `lower-button-style`

```contract
type Item = {
  id: string,
  name: string,
}

component App:
  state on = true
  action go:
    on = !on
  view:
    column testId="root":
      button press=go buttonStyle="bordered":
        text "Front" role="heading" aria-level=2
```

```text
12:23 [lower-button-style] put the `role` on a node beside the button: a button's content is presentational (WAI-ARIA 1.2, a button's children are presentational), so it is not announced inside it; name the button with `aria-label` if its words differ. A native button's face is `text`s and a symbol `image`, the symbol sized by `font-size` on the `image` (`font-size="-exact-title3"`); for a custom face, remove `buttonStyle` (or write `appearance="none"` without it)
```

### `lower-button-style-attr`

```contract
component App:
  action go
  view:
    button appearance="auto" press=go glassInteractive=true:
      text "Go"
```

```text
4:39 [lower-button-style-attr] a native button draws its own glass: no `glassInteractive` on it (put a `glassGroup` on its parent); write a custom `button` (without `appearance="auto"`) there
```

### `lower-byte-bound`

```contract
type Post = {
  title: string, // 1 to 120 bytes.
}
type Posted = { ok: bool }
source post(args: Post) -> Posted:
  url "https://desk.example/post"
  method "POST"
  body json
component App:
  state title = ""
  mutation posted as shape Posted
  action write(v: string):
    title = v
  action publish:
    send posted = post(Post(title=title))
  view:
    column:
      input value=title input=write maxlength=120 aria-label="Title"
      button "Post" press=publish
      if failed(posted):
        text "Not posted. Try again."
```

```text
15:29 warning [lower-byte-bound] the server takes at most 120 bytes for `Post.title`, and nothing here counts the bytes of what a person types. `maxlength` counts letters, and one letter can take 3 bytes. The server refuses a longer text every time, and the app sees only `failed(posted)`, so trying again never helps. Set `maxlength=40`, which always fits, or refuse more than 120 bytes before the `send`: `fn byteLength(text: string) -> number = 2 * encodeURIComponent(text).replaceAll("%", "").length - encodeURIComponent(text).length`
```

### `lower-change-task`

```text
`change(action)` requires `task NAME [when COND] key=EXPR` and takes no scheduling options
```

### `lower-chrome-no-scroll`

```contract
routes nav:
  p "/" P
component App:
  view:
    outlet(nav)
component P:
  chrome:
    scroll-edge = primary
  view:
    column:
      scroll(overflow-x="auto", overflow-y="hidden"):
        text("chips")
```

```text
7:3 [lower-chrome-no-scroll] `chrome` sets `scroll-edge = primary`, but this route contains no vertical `scroll` or `list` element
```

### `lower-chrome-non-route`

```text
`chrome` is only valid on a route component; `…` is not bound to any route in `routes`
`chrome` on `…` requires a `routes` declaration binding `…` to a route
```

### `lower-chrome-root`

```text
`chrome` requires the route component's expanded root to be an element
```

### `lower-chrome-tab-bar-conflict`

```contract
routes nav:
  p "/" P
component App:
  state shown = true
  view:
    column:
      outlet(nav)
      row(role="tablist", display=(shown ? "flex" : "none")):
        text("Tabs")
component P:
  chrome:
    tab-bar = false
  view:
    text("P")
```

```text
8:36 [lower-chrome-tab-bar-conflict] `chrome` sets `tab-bar = false`, which conflicts with a dynamic `display=` expression on the root `role="tablist"`
```

### `lower-chrome-tab-bar-literal`

```contract
routes nav:
  p "/" P
component App:
  view:
    outlet(nav)
component P:
  state hide = false
  chrome:
    tab-bar = hide
  view:
    column:
      text("P")
```

```text
9:15 [lower-chrome-tab-bar-literal] `chrome` `tab-bar` requires a compile-time boolean literal (`true` or `false`)
```

### `lower-chrome-tab-bar-unwired`

```contract
routes nav:
  p "/" P
component App:
  view:
    outlet(nav)
component P:
  chrome:
    tab-bar = false
  view:
    column:
      text("P")
```

```text
8:15 [lower-chrome-tab-bar-unwired] `chrome` sets `tab-bar = false`, but the root component's view contains no `role="tablist"` element to hide
```

### `lower-class-limit`

Read the full message for this ID in the compiler output for your program.

### `lower-class-name`

Read the full message for this ID in the compiler output for your program.

### `lower-collection-argument`

```text
`…` serves the whole collection: call it with no arguments, `…()`
declare `source …()` with no parameters: it serves the whole collection
give the collection write a row constructor
supply the … field
```

### `lower-collection-cross`

```text
a virtualized row list needs a `height` in points, a literal or a computed number: an auto height would be its tallest mounted item, which changes as items mount
```

### `lower-collection-depth`

```text
virtualized lists nest one level deep: this list is inside a virtualized list that is itself in a virtualized list's row
```

### `lower-collection-edge`

```text
`…` belongs to a virtualized list. Write `list virtualized=true` with one direct keyed `for`. Only a non-empty collection reports edges. A plain list lays out all its children and has no collection window. For a plain feed or masonry on the web, macOS or Linux, place an `intersect=` marker after the columns as in `contract vocab responsive-columns`. view intersect=loadMore intersect-margin="0px 0px 800px 0px" height=1
```

### `lower-collection-envelope`

Read the full message for this ID in the compiler output for your program.

### `lower-collection-estimate`

```text
`…` estimates the other axis; this list scrolls …, so its estimate is `…`
```

### `lower-collection-field-path`

```text
`…` is not a field of shape `…`
give `…` a non-overlapping RFC 6901 pointer with at most … tokens
only a served collection reads fields from a JSON Pointer
start a field pointer with `/`
write `… from "/path"` to read a field from a JSON Pointer
```

### `lower-collection-flow`

```contract
component App:
  state spaced = true
  view:
    list virtualized=true height=100 width=200:
      for x, i in range(40) key=x:
        column height=20 margin=x:
          text `${x}`
```

```text
6:33 [lower-collection-flow] a windowed row root's `margin` must be one fixed nonnegative length, the same for every row. `x` reads the row or its index.
```

### `lower-collection-key`

```text
give shape `…` the key field `…: string` or `…: number`, not optional
```

### `lower-collection-max-pages`

```text
declare `next` before setting `max-pages`
write `max-pages` with an unquoted integer from 1 to 1000
```

### `lower-collection-next`

```text
declare `next` on the `source` that serves this collection
write `next from "/cursor" query "cursor"` or `next link`
```

### `lower-collection-next-method`

```text
use `GET` without `body json` or `graphql` for `next`
```

### `lower-collection-next-offset`

```text
use `next from "/cursor" query "cursor"` or `next link`
```

### `lower-collection-next-overlap`

```text
give the items and cursor disjoint JSON Pointers
```

### `lower-collection-next-parallel`

```text
remove `…`: request the next page after the current page is accepted
```

### `lower-collection-next-pointer`

```text
give `next from` a nonempty RFC 6901 JSON Pointer with at most 127 tokens
```

### `lower-collection-next-query`

```text
remove the `…` parameter from `url` or choose a different name for `next`
use a query parameter name of 1 to 256 bytes without whitespace, control characters, or `?&=#`
```

### `lower-collection-opt-in`

```text
`virtualized` requires a literal boolean on `list`
```

### `lower-collection-plan`

Read the full message for this ID in the compiler output for your program.

### `lower-collection-pointer`

```text
serve `…` from a named GraphQL root member, as in `pointer "/data/items"`
```

### `lower-collection-port`

```text
this target cannot open the origin collection `…`
```

### `lower-collection-refresh`

```text
`…` is asked again when it opens; refreshing a served collection is later work
```

### `lower-collection-reorder`

```text
A horizontal strip moves items within one list. Remove `reorderGroup` or use vertical lists.
reordering is not built for a virtualized list in another's row
… cannot reorder a horizontal strip. Target iOS or macOS, or remove `reorderdrop` and `reorderFor`. To keep every clip mounted, also remove `virtualized` and options such as `estimated-item-width`. Where virtualized strips are supported, use `direction="ltr"` to keep virtualization.
```

### `lower-collection-served-write`

```text
the rows of `…` come from `…`; write to an origin collection
```

### `lower-collection-shape`

```text
field `…` of shape `…` is `…`, which served collection `…` (at …) cannot hold: a served row holds a string, number or bool, or an option of one, in each field; an enum, an id, a nested record or a list is later work
```

### `lower-collection-source`

```text
declare `source …() as shape …[]` with its `url`
declare `source …() as shape …[]`: its reply is the collection's rows
the first collection is `…` at …; keep it and remove `…`
```

### `lower-collection-template`

```text
a `for` in a virtualized list needs exactly one element flow root (wrap conditional or multiple roots in column)
a virtualized list holds exactly one direct `for` and nothing beside it; a header, footer, loading or streaming row is a row of that `for`'s collection, appended by a derive (`contract vocab long-lists`)
```

### `lower-collection-unbounded`

```contract
component App:
  state bound = "auto"
  state grow = 0
  resource rows = rows() as shape number[]
  view:
    row:
      list virtualized=true flex=0 testId="collection":
        for x in rows key=x:
          text `${x}` height=20
```

```text
7:7 [lower-collection-unbounded] a virtualized list needs height, max-height, or flex constraining its vertical scrollport
```

### `lower-collection-window`

```text
place one direct collection repeat under a virtualized list with literal estimated-item-height
```

### `lower-collection-write-limit`

```text
an action can write at most eight points in one turn; split the turn
```

### `lower-color-profile`

```contract
color-profile - -p src = "a.icc" gamut = "wide"
component App:
  view:
    column
```

```text
1:34 [lower-color-profile] `color-profile --p`: `gamut` is not a descriptor here; a profile takes `src` (an ICC file in the app's assets) and `rendering-intent` (relative-colorimetric, absolute-colorimetric, perceptual or saturation)
```

### `lower-colour-one-scheme`

```contract
component App:
  view:
    button "OK" accent-color="red"
```

```text
3:17 warning [lower-colour-one-scheme] `red` on `accent-color` stays the same in dark mode while the platform's text and controls change: name a role (`-exact-system-teal`) or write one `light-dark(light, dark)` pair. Leave the accent unsaid (the platform's; a brand is an `app.forma`), or write it as a role or one `light-dark(light, dark)` pair on `accent-color`. For one colour on purpose, name an `app.forma` token such as `paper = #ffffff  scheme=fixed`. A forced `color-scheme` is no repair: the app then has no dark mode (docs/site/pages/styles.md)
```

### `lower-command`

```text
`close("…")` ends the search of a route's `header` on iOS. Use `blur("…")` to leave this field.
```

### `lower-command-id`

```contract
component App:
  action show:
    scrollIntoView("save")
  view:
    column:
      button "Show" press=show
      button "Save" testId="save"
```

```text
3:20 warning [lower-command-id] `scrollIntoView("save")` names no element: nothing in the view has `id="save"`, so the command does nothing, except that Linux and Windows accept a `testId` too; `testId="save"` names an element for tests and the agent: give that element `id="save"` as well
```

### `lower-component-key`

```contract
component App:
  view:
    column:
      Card() key=1
component Card:
  state shown = false
  action show:
    shown = true
  task hint mount:
    after(3000, show, wait=idle)
  view:
    text (shown ? "Hint" : "Hidden")
```

```text
4:7 [lower-component-key] This call cannot keep a component frame for `key=`. Put the display in `for id in [selected] key=id:` and keep any task in the parent with `key=selected`.
```

### `lower-component-style`

```contract
component App:
  view:
    column:
      Card() key=1:
        text "Price"
component Card:
  slot
  state tone = "red"
  view:
    column:
      with style(color=tone):
        children
```

```text
11:18 [lower-component-style] `color` reads `tone`, which stays in the component that writes it. A call with `key=` keeps a component frame, so this inherited style cannot reach the `text` on its other side. Write `color` in the component that draws the `text`, from its own state or a prop.
```

### `lower-confirm-leave`

```text
Move `-exact-confirm-leave` to the content root of a component named by a route.
```

### `lower-count`

```text
Put `Count` directly in a `link` that is a row of a `list` with a grouped `listStyle`, after the title. Only `image "symbol:forward-chevron"` can follow it. Elsewhere write a `text`.
```

### `lower-count-plural`

```contract
component App:
  state taps = 0
  action count:
    taps = taps + 1
  view:
    button press=count:
      text `${taps} taps`
```

```text
7:15 warning [lower-count-plural] this count reads "1 taps" when it is 1: choose the noun by the number, `${n} ${n == 1 ? "tap" : "taps"}` with the count as `n`, or a `fn` that words every count (`contract vocab plural`)
```

### `lower-css-interaction`

```text
`…` takes a CSS keyword literal or a choice of literals so native support can be checked; computed strings cannot be checked
```

### `lower-css-position-area`

```text
`position-area="…"`: exact3 places an invoker's popover in a subset of CSS `position-area`: …
`…` belongs on a `popover` only. Add `popover="auto"` or remove `…`.
```

### `lower-css-shorthand`

```contract
component A:
  view:
    text:
      image "app:/a.png" vertical-align="top"
```

```text
4:41 [lower-css-shorthand] `vertical-align: top` is not implemented; an image in text takes `baseline`, `middle`, `text-top`, `text-bottom` or a length
```

### `lower-css-user-select`

```contract
component App:
  state calls = 0
  action seen:
    calls = calls + 1
  view:
    T(p="contain", seen=seen)
component T:
  props:
    p: string
    seen: action
  view:
    view user-select=p
```

```text
12:10 [lower-css-user-select] `user-select="contain"` is not implemented: it keeps a selection from leaving its element, and the native presenters' text selection ownership has no such bound. Write one of auto, none, text, all
```

### `lower-current`

```text
`current(x)` names one resource
`…` is not a resource
```

## Lowering D to L

### `lower-data-list-size`

```text
static data list exceeds u32::MAX elements
```

### `lower-data-shape`

```text
static data record field count mismatch for `…`
static data tagged enum field count mismatch for `…`
```

### `lower-data-value`

```text
`…` is a string, number or bool, or an option of one
cannot emit static data value of type `…`
failed to decode validated static data `…`: …
```

### `lower-data-word`

```contract
component A:
  view:
    column data-Title="x"
```

```text
3:12 [lower-data-word] `data-Title` is not a data attribute name: `data-` then lowercase words of letters and digits joined by `-`
```

### `lower-decoration-duplicate`

```text
`decoration …` is declared twice
```

### `lower-decoration-field`

```text
An `input` has one font, so it cannot draw the `…` of `decoration …`. Use a `textarea`, or remove `…`
Remove either `atoms` or `decorations`
The `…` of `decoration …` can change line breaks on `text`. Remove `…` or keep that decoration in a separate file
`decorations` paints a `text` with its own string outside an inline run or SVG, a plain `textarea` or an `input` whose `type` is `text`, `search`, `email`, `url` or `tel`. A `markup="markdown"` field's paint is its Markdown editor's
```

### `lower-decoration-style`

```text
`decoration …`'s `…` takes a literal value
`decoration …`'s line takes no colour of its own. Write `…` without the colour, and the line is drawn in the decoration's `color`
`…` cannot draw the `…` of `decoration …` in a field. Remove `decorations` to keep the plain field, or target web, iOS, macOS, Android or Linux.
`…` cannot style a decoration. Use `color`, `background-color`, `text-decoration`, `text-decoration-line`, `font-style` or `font-weight`
```

### `lower-default-surface`

```contract
component App:
  view:
    column popover="auto" defaultSurface=true:
      text "x"
```

```text
3:27 [lower-default-surface] `defaultSurface` is the compiler's: a `popover` whose author writes no background, border or shadow gets the platform's surface. Write a surface of your own to replace it
```

### `lower-delete-row`

```contract
type Note = {
  id: string,
  title: string,
}
component App:
  state notes = [Note(id="1", title="Groceries")]
  action remove(id: string):
    notes = notes.filter(n => n.id != id)
  view:
    row:
      for n in notes key=n.id:
        column delete=remove(n.id):
          text n.title
```

```text
12:16 warning [lower-delete-row] `delete=` is swipe to delete, for a row of a `list` or a card in a box whose children go down the page, and this element is neither, so it does nothing here: put it on a row of a grouped list's `section` or of a `list`, or on a child of a `column` or `scroll`. The web, Linux and Windows refuse it there (`contract vocab list-rows`)
```

### `lower-details`

```contract
component App:
  state expanded = false
  view:
    details open=expanded:
      summary "Note"
      text "Bread"
```

```text
4:13 [lower-details] `open` and `toggle` of a `details` come together, so that state follows the disclosure: write `details open=expanded toggle=changed:` with `summary "…"` as its first child, and set the state with `expanded = e.newState == "open"` in `action changed(e: ToggleEvent)`.
```

### `lower-dialog-role`

```contract
component App:
  view:
    box role="dialog" aria-label="dialog"
```

```text
3:5 warning [lower-dialog-role] `role="dialog"` on a `box` names a dialog without making one: the box is drawn as written, with no Escape, no focus kept inside it (Tab reaches the page behind) and no iOS sheet. A modal you lay out (a form, an editor) is a sheet, a route with `navigationPresentation="modal"`: UIKit's sheet on iOS, closed by Escape on the web, the page under it inert. A confirmation of text and buttons is `dialog role="alertdialog"`, opened with `showModal(id)` (`contract vocab navigation-stack`)
```

### `lower-dialog-unnamed`

```contract
component App:
  view:
    dialog:
      h2 "Settings"
```

```text
3:5 warning [lower-dialog-unnamed] This dialog has no accessible name. A heading alone does not name the dialog. Give the heading id="dialog-title" and the dialog aria-labelledby="dialog-title", or set aria-label on the dialog
```

### `lower-dl-content`

```contract
component App:
  view:
    column:
      dd:
        text "a"
```

```text
4:7 [lower-dl-content] `dd` belongs in a `dl`
```

### `lower-empty-path-parameter`

```contract
routes nav:
  home "/"
  read "/read/:chapter" ?from: string = ""
component App:
  state next = ""
  action answer:
    next = "2"
  view:
    column:
      link "Next" href=path("read", next)
      button "Answer" press=answer
```

```text
10:37 warning [lower-empty-path-parameter] `next` starts empty. The view cannot open while `path` uses that empty segment for `read`. Put the link inside `if next != "":`.
```

### `lower-empty-state-in-list`

```text
`EmptyState` inside a `list` is drawn as one of its rows; it centres in the screen in place of the list: `if items.length == 0 and not pending(items)`, the `EmptyState`, `else` the `list` (pattern list-detail)
```

### `lower-exit-endless`

```contract
keyframes leave:
  to opacity=0
component A:
  view:
    text "a" -exact-exit-animation="leave 1s infinite"
```

```text
5:36 [lower-exit-endless] an `-exact-exit-animation` must end: its node is removed when it does, so it cannot be `infinite` or `paused`
```

### `lower-failed`

```text
`…(x)` names one resource
`…` is not a resource or mutation
```

### `lower-first-page-only`

```contract
type Terms = {
  rows: string[200],
  next: string?,
}
source termsAfter(cursor: string) -> Terms:
  url "https://desk.example/terms?after={cursor}"
component App:
  resource terms = termsAfter("")
  view:
    column:
      for t in terms.rows key=t:
        text t
```

```text
8:3 warning [lower-first-page-only] only the first page is loaded of `terms`, and nothing reads `next` there. When there are more rows, they are not shown and nothing says so. In a list sorted from old to new, the newest rows are the missing ones. Load them with `pages`, or show that there are more when `terms.next != none`. If an answer can hold only a few rows, give its list a maximum below 50, as in `Row[10]`
```

### `lower-fixed-text`

```contract
component App:
  view:
    column gap=8:
      text "Opening times" font-size=22
      text "Mon" font-size=16
      text "Tue" font-size=16
      text "Wed" font-size=16
      text "Thu" font-size=16
      text "Fri" font-size=16
      text "Sat" font-size=16
      text "Sun" font-size=16
      text "Closed on public holidays" font-size=13
      text "Call ahead" font-size=13
```

```text
4:38 warning [lower-fixed-text] 10 of this app's 10 text sizes are plain numbers, first `font-size=22` here, and such text keeps its size when a reader sets larger text in the system or the browser. Write `font-size="max(22px, 1.375rem)"` instead: it grows with that setting and is never smaller than 22. Where text must keep its size, `font-size="22px"` says so
```

### `lower-flex-basis`

```text
CSS flex-basis `…` requires intrinsic basis sizing; exact3 dimension rows represent auto, lengths and percentages, and do not implement that intrinsic sizing mode. Use auto for a basis taken from the main-size property
```

### `lower-flex-on-block`

```contract
component App:
  view:
    column width=100:
      view align-items="center" width=100 height=40:
        view id="c" width=20 height=10
```

```text
4:7 warning [lower-flex-on-block] `align-items` does nothing on this `view`: it is `display: block`, as in CSS, and they lay out the children of a flex or grid container only; write `column` (children stacked) or `row` in place of `view`, or `display="flex"` (a row unless `flex-direction` says otherwise)
```

### `lower-fn-depth`

```text
… calls go more than … deep. The most steps so far: …. Give a value that several places read its own `derive`, and move a long calculation to `app.ts` behind a `resource`
```

### `lower-fn-size`

```text
… expands past …. The most steps so far: …. Give a value that several places read its own `derive`, and move a long calculation to `app.ts` behind a `resource`
```

### `lower-font-duplicate`

```text
font family `…` is already declared or is a generic family
```

### `lower-font-face`

```text
`…` is `…`: … has no real …… face; v1 never synthesizes one
this family declares no real … face; v1 never synthesizes one
this family has no real … face for font-weight=…; v1 never synthesizes one
```

### `lower-font-face-duplicate`

```text
font `…` declares …… twice
```

### `lower-font-family-generic`

```contract
component App:
  view:
    text "x" font-family="math, sans-serif"
```

```text
3:26 [lower-font-family-generic] CSS generic family `math` has no native mapping in exact3; supported generics are system-ui, ui-sans-serif, sans-serif, ui-serif, serif, ui-monospace, monospace and ui-rounded
```

### `lower-font-family-list`

```contract
component App:
  view:
    text "x" font-family="'Say \"hi\"', serif"
```

```text
3:26 [lower-font-family-list] double quote characters at the start or end of a font-family name are not implemented
```

### `lower-font-family-wide`

```text
CSS-wide font-family value `…` is not represented by plan stack ids; `inherit` alone takes the surrounding text's family, or name an explicit family list
```

### `lower-font-format`

```text
`…` is WOFF2. Declare the TTF or OTF file and the web build will encode it as WOFF2
`…` is not a TTF or OTF source
```

### `lower-font-path`

```text
a font source is relative to its app directory; compile this source with `compile_path`
font source `…` must be a portable local relative path
font source `…` must be under the app's `assets/` directory
font source `…` must stay under the app directory
```

### `lower-font-runtime-bundled`

```text
a runtime `font-family` string may name installed or generic families only; use a literal choice for a bundled font
```

### `lower-font-unreadable`

```text
font asset root `…` is unreadable: …
font source `…` is unreadable under the app directory
font source `…` is unreadable: …
```

### `lower-format-id`

```text
`formatId` takes one `Id<T>`
```

### `lower-frame-capture-path`

```contract
component A:
  action snap:
    captureScreenshot("tab", "/tmp/shot.png")
  view:
    column:
      iframe "https://example.com" id="tab"
      button "snap" press=snap
```

```text
3:30 [lower-frame-capture-path] `captureScreenshot` writes the app's own files: an `app:/data/…`, `app:/cache/…` or `app:/tmp/…` path without `%`, `\` or an empty, `.` or `..` part, not "/tmp/shot.png"
```

### `lower-frame-command`

```contract
component A:
  action back:
    traverseHistory("tab", -1)
  view:
    iframe "https://example.com" id="page" partition="work"
    button "back" press=back
```

```text
3:21 [lower-frame-command] `traverseHistory("tab", …)` names no iframe: nothing in the view is an `iframe` with `id="tab"`
```

### `lower-game-message`

```text
name a surface, topic and payload
sendGameMessage request ID must be a string
```

### `lower-geometry-id`

```contract
component App:
  state h = 0
  action probe:
    h = frame("bya").height
  view:
    column:
      column id="bay"
      button press=probe:
        text "Probe"
```

```text
4:15 warning [lower-geometry-id] `frame("bya")` names no element: nothing in the view has `id="bya"`, so the read answers `unavailable` on every host (`none` from `scrollMetrics`), as it does before the first layout; did you mean `frame("bay")`? Otherwise give the element `id="bya"`
```

### `lower-gesture-handler`

```contract
component App:
  action onLeft:
    let x = 1
  view:
    column gesture="swipe(right, knee=64)" swipeleft=onLeft:
      text "Bad"
```

```text
5:44 [lower-gesture-handler] `swipeleft` does not match this element's `gesture` declaration (requires `swipe(left|both, ...)`)
```

### `lower-gesture-spec`

```contract
component App:
  view:
    column gesture="detents(translate, 300, 100)":
      text "Broken"
```

```text
3:12 [lower-gesture-spec] `gesture` declaration refused: gesture.invalid-spec: RubberBand requires finite min <= max; fix the recognizer or program bounds before registering
```

### `lower-glass-group`

```contract
component App:
  state on = true
  view:
    image glassGroup=4
```

```text
4:11 [lower-glass-group] Move `glassGroup` from `image` to an enclosing `box`, `row` or `column`.
```

### `lower-grid-columns`

```contract
component App:
  state xs: string[] = ["a"]
  view:
    list:
      @grid(columns=0):
        for x in xs key=x:
          text x
```

```text
5:13 [lower-grid-columns] `@grid(columns=...)` requires an integer literal from 1 to 64
```

### `lower-grid-reachend`

```contract
type Row = { id: string }
component App:
  state rows: Row[] = [Row(id="1")]
  action more:
    rows = rows
  view:
    list(flex=1, reachend=more):
      @grid(columns=2):
        for row in rows key=row.id:
          text(row.id)
```

```text
7:18 [lower-grid-reachend] `reachend` is not supported on a non-virtualized `@grid` list; use a virtualized `@rows` list or an explicit load-more button
```

### `lower-grid-virtualized`

```contract
type Row = { id: string }
component App:
  state rows: Row[] = [Row(id="1")]
  view:
    list(virtualized=true, flex=1):
      @grid(columns=2):
        for row in rows key=row.id:
          text(row.id)
```

```text
6:7 [lower-grid-virtualized] `@grid` cannot be combined with `virtualized=true`: remove `virtualized=true` for a CSS grid scroller
```

### `lower-grouped-list`

```contract
component App:
  view:
    list appearance=`none`
```

```text
3:10 [lower-grouped-list] `appearance` on a `list`: a list's rows are chosen by `listStyle`, not `appearance`; write `listStyle="none"` for rows of your own drawing, or `listStyle="inset-grouped"` (`"grouped"`, `"plain"`) for a grouped list
```

### `lower-grouped-shadow-animation`

```text
a grouped section's shadow belongs to the card; keyframe shadow animation on a grouped section is not supported yet. Use `transition` for shadow changes. Name other animations with literals or choices of literals so their keyframes can be checked
```

### `lower-handler`

```text
a handler is an action name or `action(args)`
```

### `lower-handler-arity`

```text
`…=` binds more arguments than `…` takes
`…` needs … more arguments, but `…` sends … on `…` (…)
```

### `lower-handler-tag`

```contract
component Composer:
  state draft = ""
  action send():
    draft = ""
  view:
    column:
      textarea bind=draft submit=send aria-label="Message"
```

```text
7:27 [lower-handler-tag] a `textarea` has no `submit` because Return inserts a newline. For multiline text, use `textarea bind=draft` followed by `button "Send" press=send`. To send on Return, use a single-line `input bind=draft submit=send`. Keep the field's label.
```

### `lower-handler-type`

```text
A `ListActionEvent` in a menu needs string keys. Use a string key and bind the list to its string selection.
A `ListActionEvent` in the menu of a list takes its keys when the menu opens. Remove `contextmenu`, and write `contextPopover` on the list alone.
A `ListActionEvent` needs string keys. Use a string key or pass the row key to a button action explicitly.
Omit `scrollLeft` on a swipe row with a `ListActionEvent`. Its action closes the row when it finishes.
Two lists name this menu in `contextPopover`. Give each list with `bind` its own menu for a `ListActionEvent`.
Use a `ListActionEvent` on a button in a keyed list row, or in the `role="menu"` that a `list` with `bind` names in `contextPopover`. Elsewhere, pass the key explicitly to an action taking a string.
`reorderdrop` supplies string and option<string>, then optionally a `ReorderEvent`. To move all the rows that the list's `bind` selects, take their keys as `string[]` in place of the string
`…` cannot complete a `ListActionEvent`. Pass the row key to an explicit button, for example `press=archive(card.id)` with `action archive(id: string)`, and send `archiveCards([id])`.
`…` moves one row at a time, so `reorderdrop=…` cannot take `string[]`. Take the key of the row, `action …(key: string, before: string?)`, or target iOS or macOS.
`…` supplies only numeric payload parameters
`…` takes `…` where `…`'s `…` carries `…`
`…` takes a `ListActionEvent`. Write one terminal `send` directly at the end of this action. Give it its own mutation. Omit `queue`, `parallel`, local effects and other writes to that mutation, or use a synchronous confirmation action.
```

### `lower-hatch-module`

This example assumes `app.json` lists `ghostty-terminal` in `modules`. Without that declaration, the build reports `bake-unknown-module` first.

```contract
component A:
  state name = "a"
  view:
    ghostty-terminal hatch="term"
```

```text
4:22 [lower-hatch-module] `ghostty-terminal` is a module view, already the module's own: it takes no `hatch`
```

### `lower-hatch-value`

```contract
component A:
  state name = "a"
  view:
    column hatch=name
```

```text
4:12 [lower-hatch-value] `hatch` takes a literal word, never a binding: the build decides which nodes leave the fast path
```

### `lower-hatch-word`

```contract
component A:
  state name = "a"
  view:
    column hatch="Avatar"
```

```text
4:12 [lower-hatch-word] `hatch="Avatar"` is not a word: lowercase words of letters and digits joined by `-`
```

### `lower-header-nested`

```text
this `header` is not its route's first child (it is inside the `…` that is), so on iOS it is not the navigation bar: … Make it the route's first child: move the route's `navigationKey`, with its `navigationPresentation`, `navigationScroll` and the rest, onto the box that holds the header (a screen component's root), or move the header up… (`contract vocab navigation-stack`)
```

### `lower-header-no-bar`

```contract
routes nav:
  home "/"
component App:
  state n = 0
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          header:
            text "Inbox" role="heading"
            text "Inbox" role="heading"
          scroll flex=1:
            text "body"
```

```text
9:11 warning [lower-header-no-bar] this route's `header` holds 2 headings, so on iOS it is not the navigation bar: the header is drawn in the page as written, and the bar has no title: a pushed route's holds the system Back button alone, above the header, and a stack's first route has no bar. Keep one `text role="heading"` and make the others plain `text` (the first plain text after the heading is the bar's subtitle), or move them below the `header`; or, for a site's header, say `appearance="none"` on it; or, if this screen draws its own chrome, say `navigationBar="none"` on the route's element (the one with `navigationKey`, not its line under `routes`) (`contract vocab navigation-stack`)
```

### `lower-header-routeless`

```contract
component App:
  state shown = true
  view:
    header display="flex":
      text "Household" role="heading" aria-level=1
      text "3 items"
      button disabled=true:
        text "Persona"
```

```text
4:5 warning [lower-header-routeless] on iOS this `header` stays in the page. Declare `routes nav` with a home route. Make the first element a navigation root holding a separately keyed screen (both have `navigationKey`), with the header as the screen's first child. To keep the header in the page, set `appearance="none"` on it (`contract vocab navigation-stack`)
```

### `lower-header-unplaced`

```contract
routes nav:
  home "/":
    viewer "/viewer"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` testId=`route-${e.name}` position="absolute" inset=0:
          header:
            text "Log" role="heading" aria-level=2
            button aria-label="Clock":
              text "● Clock"
          column:
            text e.name
```

```text
11:13 warning [lower-header-unplaced] a `button` that presses nothing in this route's `header` is not shown on iOS: the navigation bar there takes one heading as its title (with the symbol images beside it in its own row), the first plain text after it as the subtitle, one `input type="search"`, one `role="tablist"`, the buttons that press or are disabled and the readouts (`role="status"`), and hides the rest of the header. Move it below the `header`, into the route's content (the scroller's first row), make it a button that presses, or, if it is a status that nothing presses (a "● Live" beside the title), give it `role="status"`; or, for a header the bar cannot hold (a chat's avatar beside the name), say `navigationBar="none"` on the route's element and draw the row yourself (`contract vocab chat-header`; docs/site/pages/navigation.md)
```

### `lower-hit-slop`

```contract
component App:
  state on = false
  view:
    box -exact-hit-slop=12:
      input type="checkbox" switch bind=on -exact-hit-slop=12 aria-label="Wi-Fi"
```

```text
5:44 [lower-hit-slop] `-exact-hit-slop` on `input`: a control has no slop, and a box around it does not pass on the taps in its own. Put the `input` and its title in a `label`, which hands it a tap anywhere inside. iOS passes no tap to a `range`, and Android passes one to a checkbox or a switch only
```

### `lower-idle-button`

```contract
component App:
  view:
    button "Save"
```

```text
3:5 warning [lower-idle-button] a press on this `button` does nothing. Give it `press=` with an action, or `commandfor` or `popovertarget` with the `id` of what it opens. To go to a route, write `link` with `href`. For words that nobody presses, write `text`. While it cannot act, write `disabled=true`
```

### `lower-iframe-partition-message`

```contract
component A:
  action got(data: string):
    let x = data
  view:
    iframe "https://example.com" partition="persist:work" message=got
```

```text
5:59 [lower-iframe-partition-message] an `iframe` with a `partition` hears only the origins that the app trusts: name them, as in `messageOrigins="https://pay.example.com"`, or remove `message`
```

### `lower-iframe-partition-sandbox`

```contract
component A:
  view:
    iframe "https://example.com" partition="persist:work" sandbox="allow-scripts"
```

```text
3:59 [lower-iframe-partition-sandbox] an `iframe` with a `partition` takes no `sandbox`: its guest is a top-level page, which WebKit cannot sandbox; drop one of the two
```

### `lower-iframe-partition-src`

```contract
component A:
  view:
    iframe "/deck/index.html" partition="persist:work"
```

```text
3:12 [lower-iframe-partition-src] an `iframe` with a `partition` shows web pages: "/deck/index.html" is not an http, https or about:blank URL (a bundled or `app:/` page is the app's own; frame it without `partition`)
```

### `lower-image-source`

```text
the image source "…" is neither a symbol nor a file, so nothing is drawn where it goes; … (`contract vocab symbols`)
```

### `lower-image-svg`

```text
image source `…` on native hosts: the SVG parser refuses this file: …. To fix it, correct the SVG or use a raster image
image source `…` on native hosts: …. To fix it, rewrite the named construct as static SVG shapes or use a raster image; use inline SVG for animation
image source `…` on native hosts: …. To fix it, …
```

### `lower-image-unnamed`

```contract
component App:
  view:
    image "/harbour.png"
```

```text
3:5 warning [lower-image-unnamed] This image has no text alternative. Describe the image with `alt="…"` or mark it as decorative with `alt=""`
```

### `lower-input-type`

```contract
component Card:
  state on = false
  state v = ""
  view:
    column:
      input type=(on ? "checkbox" : "text") checked=on aria-label="x"
```

```text
6:13 [lower-input-type] `input`'s `type` is a literal (`type="text"`, `"password"`, `"checkbox"`, …), or a choice between text fields' (`type=shown ? "text" : "password"`): it picks the kind of node when the view compiles
```

### `lower-intersect-margin`

```contract
component App:
  state calls = 0
  action seen:
    calls = calls + 1
  view:
    T(p="two px", seen=seen)
component T:
  props:
    p: string
    seen: action
  view:
    view intersect=seen intersect-margin=p
```

```text
12:25 [lower-intersect-margin] `intersect-margin` takes a literal rootMargin: one to four px or % lengths (for example "200px 0px")
```

### `lower-invalid-plan`

Read the full message for this ID in the compiler output for your program.

### `lower-invoker-tag`

```text
`…` opens nothing on a `…`: HTML honours it on a button only. Make the invoker a `button` (`button appearance="none"` keeps a composite's own look: its children and layout, with the button's press, focus and role)
```

### `lower-keep-gated-by-pending`

```text
`…` says `keep`, so commit 0 holds its last kept answer while the relaunch refresh is still pending; gating rendering on `!pending(…)` or `… is Ok` hides the kept first frame until the network replies. Render from `…`'s value directly (or check `current(…)` only for a refreshing indicator)
```

### `lower-key-position`

```contract
component App:
  state items = ["a", "b"]
  action hear(k: string)
  view:
    column:
      for item, i in items key=i:
        row keyup=hear:
          text item
```

```text
6:32 warning [lower-key-position] this key reads `i`, the row's position: after a row is inserted or removed before others, their keys name other records, so what a row holds (its state, a field's focus or text, its motion) follows the position; key by something the record keeps, such as its id
```

### `lower-keyboardgeometrychange-root`

```text
`keyboardgeometrychange` belongs to the root `main`
```

### `lower-keyframe-property`

```contract
keyframes grow:
  from width=10
component A:
  view:
    text "a"
```

```text
2:8 [lower-keyframe-property] `width` cannot animate: keyframes take opacity, visibility, translate, scale, rotate, transform, stroke-dashoffset, r, cx, cy, x, y, rx, ry, color, background-color, border-color and its sides, -exact-tint-color, box-shadow, fill, stroke, font-weight, font-stretch, font-variation-settings and animation-timing-function
```

### `lower-keyframes`

```contract
keyframes k:
  to opacity="lots"
component App:
  state on = true
  view:
    text "a"
```

```text
1:1 [lower-keyframes] `keyframes k`: `lots` is not a value `opacity` takes
```

### `lower-keyframes-duplicate`

```text
`keyframes …` is declared twice
```

### `lower-layout-pan-cancel`

```contract
component App:
  state x = 0
  action moved(dx: number, dy: number):
    x = x + dx
  action back:
    x = 0
  view:
    box pan=moved:
      box pancancel=back
```

```text
9:11 [lower-layout-pan-cancel] `pancancel` needs a layout `pan` handler on the same element. Keep a gesture program on a separate element.
```

### `lower-layout-pan-start`

```contract
component App:
  state x = 0
  action moved(dx: number, dy: number):
    x = x + dx
  view:
    box pan=moved:
      box -exact-pan-start="inline-start 20px"
```

```text
7:11 [lower-layout-pan-start] `-exact-pan-start` needs a layout `pan` handler on the same element. Keep a gesture program on a separate element.
```

### `lower-leaf-children`

```contract
component A:
  state q = ""
  action set(v):
    q = v
  view:
    input value=q change=set:
      text "inside an input"
```

```text
7:7 [lower-leaf-children] `input` cannot hold children
```

### `lower-level-without-heading`

```contract
component App:
  view:
    text "Title" aria-level=2
```

```text
3:18 warning [lower-level-without-heading] `aria-level` on a `text` with no `role="heading"` does not make a heading: a screen reader is not told it is one on any platform, it gets no heading style, and the iOS navigation bar does not take it for the screen's title. Write the role beside it: `text "Results" role="heading" aria-level=2`
```

### `lower-library-control`

```text
a `…` drawn as `role="…"`, which lowering draws as a bare box here: a control's role is the native control's (`input`, `textarea`, `select`, `progress`, a native `button`), which the platform draws in library component `…`
a `…` drawn as `role="…"`: a control's role is the native control's (`input`, `textarea`, `select`, `progress`, a native `button`), which the platform draws in library component `…`
a `…` drawn as `role="…"`…: a control's role is the native control's (`input`, `textarea`, `select`, `progress`, a native `button`), which the platform draws in library component `…`
a `…` without `aria-label` or `aria-labelledby` in library component `…`
a `…` without `aria-label`, `aria-labelledby` or `placeholder` in library component `…`
a `…` without `checked` in library component `…`
a `…` without `max` (it shows progress, `value` of `max`) in library component `…`
a `…` without `value` in library component `…`
a `…` without `…` in library component `…`
a `…` without its `option`s in library component `…`
a `…` without … in library component `…`
… in library component `…`
… whose look says a state it doesn't say aloud: its look reads `…`, so say it through `aria-selected`, `aria-pressed`, `aria-current`, `aria-checked` or `aria-expanded` from `…`, or a label that reads it in library component `…`
… without a name: write `aria-label` (or `aria-labelledby`), or give it a text, which assistive technology reads as the control it stands in for in library component `…`
```

### `lower-library-literal`

```text
`…="…"`… in library component `…` is a literal: a library's spacing, corners and colours are its knobs, a param, a token, a role or a base name (`0` and `0px` excepted)
param `…`'s default `…` in library component `…` is a literal: a library's spacing, corners and colours are its knobs, a param, a token, a role or a base name (`0` and `0px` excepted)
… in library component `…` is a literal: a library's spacing, corners and colours are its knobs, a param, a token, a role or a base name (`0` and `0px` excepted)
```

### `lower-library-platform`

```text
`displayMode` of `exactViewport` in `…` reads the host a library runs on: a library never forks per OS; read dimensions, media preferences, page facts or capabilities instead
the resource `…` of `…` in `…` reads the host a library runs on: a library never forks per OS; read dimensions, media preferences, page facts or capabilities instead
… in `…` reads the host a library runs on: a library never forks per OS; read dimensions, media preferences, page facts or capabilities instead
```

### `lower-line-height-multiplier`

```text
`line-height=…` is … times the font size: a unitless line-height is a multiplier, as in CSS; for … points write `line-height="…px"`
```

### `lower-list-beside-fixed`

```contract
routes nav:
  home "/"
component App:
  state q = ""
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          header:
            text "Inbox" role="heading" aria-level=2
          list flex=1 min-height=0:
            text "row"
          row:
            text "320 messages"
```

```text
13:11 warning [lower-list-beside-fixed] this box stays put below the list that scrolls this route, and holds more than controls (a text, an image or a fill), so on iOS the rows stop at it in a hard line where a hand-built screen's list scrolls under what is pinned over it, blurred by the scroll edge effect. Put what it says in the list (a section's `header` or `footer`, or the first row), or keep only buttons, fields and a tablist in it, unfilled: those the list runs under, faded and blurred where it passes as iOS does under a hand-built composer, so a field's text over it stays legible (`contract vocab list-rows`)
```

### `lower-list-height`

```text
`initial-item-count` is one literal whole number of rows, 1 to 64
`item-height` was the deleted windowed list's; write `virtualized=true estimated-item-height=N`, which measures every row
row height hints belong on `list`
virtualized lists accept one positive `…`, a literal or a computed number
```

### `lower-list-section`

```contract
type Note = {
  id: string,
  title: string,
}
component App:
  state notes = [Note(id="1", title="Groceries")]
  view:
    list flex=1:
      section:
        for n in notes key=n.id:
          row:
            text n.title
```

```text
8:5 warning [lower-list-section] this `list` holds a `section` but has no `listStyle`, so it is neither a grouped list nor a list of cells: its rows are drawn as written, with none of the platform's separators or pressed-row highlight. Sections are a grouped list's: write `listStyle="inset-grouped"` (`"grouped"`, or `"plain"` for a plain list's look) on the list and put each of its children in a `section`, or drop the `section` so each child of the list is a cell; rows of your own drawing say `listStyle="none"` (`contract vocab list-rows`)
```

### `lower-list-virtualized`

```text
List `bind` requires `virtualized=true` and one keyed loop.
`keep-mounted` names rows a virtualized list keeps mounted wherever its window is; it goes on `list virtualized=true`, whose rows are the only ones that unmount
`reach-margin` sets how far ahead of an edge a virtualized list's `reachstart` and `reachend` fire; it goes on `list virtualized=true`
`…` is a virtualized list's estimate; add `virtualized=true` (the windowed list without it is deleted)
`…` is a virtualized list's; it goes on `list virtualized=true` (a chat's transcript: `contract vocab chat-thread`)
```

### `lower-live-page`

```text
`…` is `live`, but in a route's page or a list's row the native apps ask for it once and do not see later changes. Declare it in the root component and pass its value here, or `refresh` it
```

### `lower-lowest-param`

```contract
routes nav:
  home "/":
    topic "/topic/:id"
    phrase "/phrase/:id"
component App:
  derive id = params(nav, "id").at(0) ?? ""
  view:
    column navigationKey=`${top(nav).id}`:
      text id
```

```text
6:33 warning [lower-lowest-param] this is the `id` of the lowest screen that has one, not of the current screen. The routes `topic` and `phrase` both have the parameter `id`, so with one open over the other this is the lower one's. For the current screen, read `top(nav).params.id`. If you want the lower one's, give the two parameters different names
```

## Lowering M to R

### `lower-match-subject`

```text
exhaustive `match` needs a declared `enum`, string `enum<...>`, `string`, or outcome, given `…`
outcome subject `…` is not a mutation in scope
outcome subject `…` is not a resource in scope
```

### `lower-material-placement`

```contract
component App:
  state on = true
  view:
    image glassInteractive=false
```

```text
4:11 [lower-material-placement] Move `glassInteractive` from `image` to an enclosing `box`, `row` or `column`.
```

### `lower-media-session`

```contract
component A:
  state seek = 0
  action skip:
    seek = seek + 30
  view:
    audio "assets/a.mp3" seekforward=skip
```

```text
6:26 [lower-media-session] `seekforward=` belongs to a media session: give this `audio` a `metadata=`
```

### `lower-media-source`

```contract
component A:
  view:
    video "assets/a.mp4":
      source "assets/a.webm" type="video/webm"
```

```text
4:7 [lower-media-source] A `video` with a `src` plays no `source`. Remove one of the two.
```

### `lower-media-state-literal`

```contract
component App:
  view:
    text("a"):
      @media (min-width: 600px):
        :hover:
          opacity=0.5
```

```text
6:11 [lower-media-state-literal] move `:hover` outside the media query in `text` so the host can apply its static values
```

### `lower-menu-keys`

```text
`-exact-menu-keys` belongs to a root and takes a literal whitespace-separated list of id=chord, each id once, the chord `none` or one `aria-keyshortcuts` chord with Meta or Mod (`Meta+Shift+W`) that is not one of the host's or the system's own (⌘Q, ⌘W, ⌘H, ⌘M, ⌘-comma and the like); the ids: …
```

### `lower-menu-placement`

```text
A command with `alternate` replaces the button directly before it while Option is held. Put both in the same menu, give that button one shortcut, and give this one the same shortcut with Alt, as in `aria-keyshortcuts="Mod+Shift+C"` and `"Mod+Alt+Shift+C"`. To list both commands, remove `alternate`
An alternate needs the same menu bar placement as the command above it, with no separator or Dock item. To list both commands, remove `alternate`
Write `toolbarPlacement="keyboard"` and `command="capture-text-from-camera"` as literals so the compiler can pair each button with its editor.
`-exact-menu="selection"` on a reader requires iOS or macOS. Put a button with press and aria-controls naming the preceding iframe with sandbox="" directly after it. Remove shortcuts and other placements or omit the button.
`-exact-menu` on a button takes one standard id or `menu(Title)`, optionally with `icon`, `separator` and `only`, or with `alternate` and `only`. Use `none` for no menu, `icon` (or `dock`) for the menu of the app's icon alone, `status`, `selection` or `selection only` alone, or `search`, optionally with `separator`, for the menu of the toolbar's search field. A link takes only `icon`
`only` gives the button's place to an item in the menu bar, so name the menu as in `-exact-menu="view only"`. To show the button in the window, remove `only`
`only` takes the button out of the window on macOS alone. Remove it here, or put the button inside `if page.platform == "macos":`, with `page` from `exactPage()`
`status` already takes the button out of the window. Use `status` alone and remove `only`
a button with `-exact-menu="selection only"` has no box, so this `display` has no effect. Remove it. To leave the action out of the menu at times, write a condition, as in `display=(ready ? "flex" : "none")`
```

### `lower-menu-remove`

```contract
component App:
  view:
    column:
      Bar()
      Bar()
component Bar:
  view:
    view -exact-menu-remove="close-all":
      text "x"
```

```text
8:10 [lower-menu-remove] `-exact-menu-remove` belongs to a root and takes a literal whitespace-separated list from: close-all, autofill, show-tab-bar, show-all-tabs, enter-full-screen, minimize, zoom, bring-all-to-front, show-previous-tab, show-next-tab, move-tab-to-new-window, merge-all-windows, back, forward, develop, paste-and-match-style, find, spelling-and-grammar, substitutions, transformations, app-help, actual-size, zoom-in, zoom-out, status-quit
```

### `lower-menu-row-popover`

```contract
component App:
  view:
    column:
      button "More" popovertarget="menu"
      column id="menu" popover="auto" role="menu":
        button "Pick" popovertarget="picker"
      column id="picker" popover="auto":
        text "Picker"
```

```text
6:9 warning [lower-menu-row-popover] note: this menu row's `picker` opens from the menu's own invoker (the button that opened the menu, or the node its context menu opened on), not nested in the menu, so it stays open as the menu closes on choose, unless it is written inside the menu
```

### `lower-menu-status`

```text
`-exact-menu="status"` stands alone because a status item takes the button's place
```

### `lower-missing-prop`

```text
missing action prop `…` on `…`
missing prop `…` on `…`
```

### `lower-more-warnings`

```text
… not listed (…): repair those above and check again to see the rest
```

### `lower-named-argument`

```text
named arguments go to a component use, a shape's call (`Row(title=…)`), `empty(…)`, `t(…)`, a canvas `surface=` binding and `share`, `scrollIntoView`, `setSelectionRange`; another call's arguments are positional
```

### `lower-native-attr`

This example assumes `app.json` lists `ghostty-terminal` in `modules`. Without that declaration, the build reports `bake-unknown-module` first.

```contract
component A:
  view:
    ghostty-terminal testId="term" width=320 height=200 appearance="dark"
```

```text
3:57 [lower-native-attr] `appearance` on `ghostty-terminal` is a form control's row, which a native module's box never uses; a known attribute binds to the box, not the module, so give the module prop another name
```

### `lower-native-prop`

This example assumes `app.json` lists `audio-panel` in `modules`. Without that declaration, the build reports `bake-unknown-module` first.

```contract
component App:
  state muted = true
  state raw = "soft"
  view:
    audio-panel tone=["bright"]
```

```text
5:17 [lower-native-prop] `tone` on `audio-panel` is a module prop: a string, number or bool, or an option of one, or a record or list its package declares
```

### `lower-navigate-root`

```contract
component A:
  state location = ""
  action follow(url: string):
    location = url
  view:
    main navigationKey="home" navigationBack="back":
      column navigate=follow navigationKey="home":
        text "Home"
```

```text
7:7 [lower-navigate-root] `navigate` belongs to the navigation root (the first root, with navigationKey)
```

### `lower-navigation-back-id`

```contract
component App:
  state closed = 0
  action back:
    closed = closed + 1
  action close(v: number):
    closed = v
  view:
    main navigationKey="root" navigationBack="close":
      text "Body"
```

```text
8:31 warning [lower-navigation-back-id] `navigationBack="close"` names a control's `id`, not an action, but no element in the view has that id. Back falls back to the root's `navigate` handler, or to the router's Back when there is no handler; give the intended control `id="close"` and a `press` handler, or omit `navigationBack` to use the fallback. The control must be in the active route or outside every route, and enabled, for Back to press it (`contract vocab navigation-stack`)
```

### `lower-navigation-key`

```contract
routes nav:
  rooms "/":
    room "/room/:id"
component App:
  view:
    main navigationKey="rooms" navigationBack="" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "rooms":
          column navigationKey="rooms" position="absolute" inset=0:
            text "Rooms"
        if e.name == "room":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            text "Room"
```

```text
6:10 warning [lower-navigation-key] the navigation root's `navigationKey` is the literal "rooms", but a route uses its visit ID (`${e.id}`). A push leaves the root pointing to the same screen. Set navigationKey=`${top(nav).id}` on the root and navigationKey=`${e.id}` on each route. See https://exact.expo.dev/docs/recipes/navigation-stack
```

### `lower-navigation-split`

```contract
routes nav:
  rooms "/":
    room "/room/:id"
component App:
  view:
    main navigationKey=`${top(nav).id}` navigationBack="" navigationSplit=360 width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "rooms":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            text "Rooms"
        if e.name == "room":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            text "Room"
```

```text
6:59 warning [lower-navigation-split] `navigationSplit` is on the navigation root (this `main`), where no host reads it, so the split keeps its default list width: it belongs to the stack's root route, the first element with a `navigationKey` under the navigation root, which says how wide a wide window's list column is, or "none" (`contract vocab navigation-stack`)
```

### `lower-nested-button`

```contract
component App:
  state rows = 0
  state listens = 0
  action row:
    rows = rows + 1
  action listen:
    listens = listens + 1
  view:
    column:
      button press=row testId="row":
        text "Note"
        if rows >= 0:
          button press=listen testId="listen":
            text "Listen"
```

```text
13:11 warning [lower-nested-button] this `button` is inside another `button`. A press on it is its own (the outer one does not hear it, on every host), but the outer button's accessible name reads this one's words with its own, and HTML allows no button in a button. Put the two side by side: a `row` holding the outer's content as one `button` (`flex=1`) and this one after it, as a table cell holds its accessory button
```

### `lower-no-collection`

```text
the app declares no origin collection; compile it with the ordinary entry
```

### `lower-not-a-record`

```text
`…` has no fields
```

### `lower-one-root`

```contract
component A:
  view:
    text "a"
    text "b"
```

```text
4:5 [lower-one-root] wrap the view's 2 top-level nodes (`text`, `text`) in one `column` to stack them, or one `row` to put them side by side, each node unchanged under it: the root view is exactly one node
```

### `lower-operand-limit`

Read the full message for this ID in the compiler output for your program.

### `lower-option-parent`

```text
`optgroup` belongs in a `select`
`option` belongs in a `select` or a `datalist`
a `datalist` holds `option`s, not `…`
a `select` holds `option`s and `optgroup`s, not `…`
an `optgroup` holds `option`s, not `…`
an `optgroup` holds no other `optgroup`: put both directly in the `select`
```

### `lower-option-text`

```contract
component A:
  view:
    select aria-label="Type":
      option value="listening":
        text "Listening"
        text "Audio on front"
        text "Transcript on back"
```

```text
4:7 [lower-option-text] an `option` holds a string, one `text`, or two: its title and the line under it. The menu draws them, so they take no attributes, and an `option` holds nothing else
```

### `lower-option-value`

```contract
component A:
  view:
    select aria-label="Type":
      option:
        text "Listening"
        text "Audio on front"
```

```text
4:7 [lower-option-value] an `option` with two `text`s needs a `value`: without one HTML takes both texts as its value
```

### `lower-pages-input`

```text
use pure page expressions with in-scope parameters. Read `sharedFiles` in a derive so its value participates in the query key
```

### `lower-pages-source`

```contract
type Page = {
  items: number[4],
  after: string?,
}
type Query = {
}
component App:
  state accept = true
  resource feed = exactViewport()
    pages cursor: string
    next(page, prev) => accept ? page.after : none
    limit 3
    as shape Page
  derive rows = feed.map(p => p.items).flat()
```

```text
10:5 [lower-pages-source] `exactViewport` reports a host fact. Use a source that accepts a cursor.
```

### `lower-pages-status`

```text
name a paginated resource
name one paginated resource
```

### `lower-pages-type`

```text
declare a bounded page resource
```

### `lower-paragraph-dirs-field`

```text
`paragraphDirs` belongs on a `textarea` with `markup="markdown"`: its words are the base directions of the Markdown editor's lines. A whole text or field takes one with `direction`
```

### `lower-paragraph-dirs-literal`

```text
a literal `paragraphDirs` says one word, which every line takes: it never sends new words, so a list written here drifts from its lines with the first edit; bind a list the app derives from the value, `paragraphDirs=dirs`, one word per source line; given "…"
```

### `lower-pending`

```text
`pending(x)` names one resource or mutation
`…` is not a resource or a mutation
```

### `lower-picker-accept`

```contract
component App:
  view:
    input type="file" accept=".zip, zip file" aria-label="Import dictionary"
```

```text
3:37 [lower-picker-accept] Invalid file filter `zip file`. Use a comma-separated list of extensions (.zip), MIME types (application/zip), image/*, audio/* or video/*. Omit `accept` for any file.
```

### `lower-picker-capture`

```text
`capture` is not admitted on the picker; take a photo with an app native module behind the `device.camera` grant, as `apps/recorder` is for the microphone
```

### `lower-platform-color-literal`

```contract
type Todo = {
  title: string,
}
component A:
  state draft = ""
  view:
    column:
      text "a" color=`-exact-platform-color(ios ${draft}Color, #000)`
```

```text
8:16 [lower-platform-color-literal] `color`: write `-exact-platform-color(…)` whole, as a string literal (a branch of `?:` or `match` may be one); it is never built from a template, a concatenation or data, so the platform colours a plan names are fixed when it compiles
```

### `lower-positional`

```contract
component Card:
  view:
    svg "oops"
```

```text
3:9 [lower-positional] `svg` takes no positional argument
```

### `lower-progress-interval`

```contract
component App:
  view:
    progress start=0
```

```text
3:5 [lower-progress-interval] write `progress start=… end=…` or `progress value=… max=…`
```

### `lower-prop-in-root`

```text
`…` is a prop; props are inlined away
```

### `lower-reach-margin`

```text
`reach-margin` takes a literal: one or two nonnegative px or % lengths, before and after, a % being of the list's port (for example "200%" or "0px 800px"); the default is one port, "100%"
```

### `lower-record-base`

```text
`with { … }` updates a record value, given `…`
```

### `lower-record-field`

```text
`…(…)` has no `…`
```

### `lower-region-sites`

```text
the plan has … regions but lowering recorded … region owners and … region spans; record `Sites::region` beside each region the lowering creates
```

### `lower-reorder-collection`

```contract
component A:
  state moved = ""
  resource rows = rows() as shape string[]
  action drop(item: string, before: string?):
    moved = item
  view:
    list id="cities" reorderdrop=drop height=300:
      for city in rows key=city:
        row:
          box reorderFor="cities" width=24 height=24
          text city
```

```text
7:22 [lower-reorder-collection] Use `reorderdrop` on a vertical `list virtualized=true` or, on iOS, Android and web, a `list` with a wrapping flex row or grid columns. Give the list an `id` and one direct `for` keyed by a string. Wrap each tile in one visible in-flow element with a fixed numeric width and height. Keep its sizing and padding fixed. Put borders with varying widths or styles on a child. Set each handle's `reorderFor` to the list's `id`.
```

### `lower-reorder-group`

```text
`reorderGroup` joins lists that take a drop: give this `list virtualized=true` a `reorderdrop` and an `id`
a grouped list's rows move between lists by their keys, so its `for` is keyed by a string, not a …: key it by the item's string id
```

### `lower-reorder-key`

```contract
component App:
  state rows = [1, 2, 3]
  action moved(item: string, before: string?):
    rows = rows
  view:
    list id="items" virtualized=true height=200 reorderdrop=moved:
      for n in rows key=n:
        column reorderFor="items" height=40:
          text `${n}`
```

```text
7:25 [lower-reorder-key] `reorderdrop` passes row keys as strings, so key this `for` by a string that identifies the item, not by a `number`
```

### `lower-repeated-id`

```contract
component App:
  view:
    column:
      text "First name" id="name"
      input aria-labelledby="name" aria-label="First name"
      text "Last name" id="name"
      input aria-labelledby="name" aria-label="Last name"
```

```text
4:7 warning [lower-repeated-id] Several elements on the page have this `id`, so a control that refers to it can get the wrong name or none. Give each its own, as in id=`title-${name}`, and refer to that
```

### `lower-replace-root`

```contract
routes nav:
  welcome "/"
  habits "/habits"
component App:
  action begin:
    nav = replace(nav, path("habits"))
  view:
    main navigationKey=`${top(nav).id}` navigationBack="" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if top(nav).name == "welcome":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            button press=begin:
              text "Continue"
```

```text
6:11 warning [lower-replace-root] if the app boots and draws its launch screen, this `replace`, pressed there before anything else changes the router, is refused and `habits` does not open: a launch at `/` opens `welcome` as the only screen of its stack, where the router keeps the stack's root route and returns `nav` unchanged (the log says "replace cannot change the tab's root route"). A screen the person leaves for good, such as a welcome, is not a route of its own: make the main screen the root route and, while a `persist` flag is unset, show what `welcome` shows inside it (`contract vocab first-launch`). To open `habits` over `welcome`, with a Back to it, write `push`
```

### `lower-resource-context`

```text
a resource supports at most 65535 request context values
```

### `lower-resource-for-source`

```contract
type T = {
  epochAtZero: number,
}
component A:
  state zones = ["a"]
  resource time = exactTime() for z in zones as shape T
  view:
    text "a"
```

```text
6:3 [lower-resource-for-source] `exactTime` is the runner's, one answer for the app: a resource over a list asks a data source for each element
```

### `lower-resource-keep`

```text
Remove `keep` from `…`. Exact does not write the pictures of `…` to disk.
`keep` is only for an exactSurface reader or a resource of a source declared in Contract, and cannot combine with `transient`
```

### `lower-resource-keep-identity`

```contract
type Note = {
  title: string,
}
source oneNote(id: string) -> Note:
  url "https://notes.example/notes/{id}"
component A:
  state draft = "1"
  resource note = oneNote(draft) as shape Note else empty() keep
  view:
    text "a"
```

```text
8:3 [lower-resource-keep-identity] `note` cannot say `keep`: its request reads the state `draft`, which is not the router and does not say `persist`. A kept answer is shown at the next launch only for the request that launch sends, which it computes before any answer lands
```

### `lower-resource-keep-method`

```contract
type Note = {
  title: string,
}
source find(text: string) -> Note:
  url "https://notes.example/find"
  method "POST"
  body json
component A:
  resource note = find("milk") as shape Note else empty() keep
  view:
    text "a"
```

```text
9:3 [lower-resource-keep-method] `note` cannot say `keep`: its source `find` sends a `POST`, which can write. `keep` is only for a request that reads: a `GET`, a GraphQL query, or a `POST` whose source says `readonly`. Write `readonly` in the source if the request is safe to repeat and asks for no change, or remove `keep`
```

### `lower-resource-keep-secret`

```contract
type Note = {
  title: string,
}
source mine() -> Note[]:
  url "https://notes.example/mine"
  header "Authorization" "Bearer {secret:token}"
component A:
  resource notes = mine() as shape Note[] else empty() keep
  view:
    text "a"
```

```text
8:3 [lower-resource-keep-secret] `notes` cannot say `keep`: its request names the secret `token`. This slice keeps only answers any launch of this app may see; an answer fetched with a secret needs account keying. Remove `keep`
```

### `lower-resource-launch-identity`

```contract
type Clock = {
  epochAtZero: number,
}
component App:
  resource clock = exactTime() as shape Clock
  view:
    Row(time=clock, item=4)
component Row:
  props:
    time: Clock
    item: number
  resource result = fetchPage(item, time.epochAtZero) as shape number
  view:
    text `${result}`
```

```text
12:42 warning [lower-resource-launch-identity] `result`'s kept answer is never shown at launch because `time.epochAtZero` changes every launch: a store-reading resource's first frame shows the answer kept at the last launch only when its identifying arguments match. Pass it after `with` (`resource result = fetchPage(item) with time.epochAtZero`), which still reaches the source but is not counted; the source receives it where it did
```

### `lower-role-keys`

```contract
component App:
  view:
    box role="listbox" aria-label="Fruits"
```

```text
3:5 warning [lower-role-keys] Exact supplies no keys for `role="listbox"`: the arrows do nothing. Give the group one Tab stop (a `tabindex=0` that follows the active member, or `aria-activedescendant` on the group) and write the keys in a `keydown` action.
```

### `lower-root-region`

```contract
component A:
  state on = true
  view:
    if on:
      text "a"
    else:
      text "b"
```

```text
4:5 [lower-root-region] the root of a view is a node; an `if`, `for`, or `match` cannot be the root (a keyed root could not reorder) — put it inside a `column` or a `main`
```

### `lower-round-button-label`

```text
`RoundButton` is the Clock's circle for a word (Start, Stop, Lap): "…" is … characters and the 80-point circle holds about …, so it is cut short. A screen's main action of more words is a `button` with `buttonStyle="filled"` (`contract vocab content-design`)
```

### `lower-route-bar`

```contract
component App:
  view:
    column navigationBar="none"
```

```text
3:12 [lower-route-bar] `navigationBar` is on an element with no `navigationKey`, where no host reads it: it belongs to a route (an element with a `navigationKey`, a child of the navigation root or of a linked `role="tabpanel"` in it) and says whether that one screen shows the platform's navigation bar. Move it onto each route that draws its own chrome (`contract vocab navigation-stack`)
```

### `lower-route-field`

```contract
routes nav:
  tab home "/" render=static
component A:
  view:
    text "a"
```

```text
2:16 [lower-route-field] `render` is a word: client, build, cached or request (route `home`)
```

### `lower-route-place`

```contract
routes nav:
  home "/"
component A:
  action back:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      column align-items="center":
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}`:
            text e.url
```

```text
1:1 [lower-route-place] this `column` has a `navigationKey` but sits at `main > column > column`; the hosts find a route only as a child of the navigation root (the app view's first element, carrying `navigationKey`) or of a linked `role="tabpanel"` in it, so this one is never shown. Put the route directly in the root or a linked panel; move any wrapper's layout onto the route or inside it (docs/site/pages/navigation.md)
```

### `lower-route-scroll`

```contract
routes nav:
  home "/"
component A:
  action back:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationScroll="list" position="absolute" inset=0:
          scroll id="feed" height=400:
            text e.url
```

```text
9:40 [lower-route-scroll] this route's `navigationScroll="list"` names no element: nothing in the route has `id="list"`, so no host finds its content scroller (on iOS the large title stays still and nothing scrolls under the bar). Give the route's scroller, a `scroll` or `list` right after its `header`, `id="list"`, or remove `navigationScroll` (docs/site/pages/navigation.md)
```

### `lower-row-above-tabs`

```contract
routes nav:
  tab home "/"
  tab more "/more"
component App:
  state offline = true
  action pick(name: string):
    nav = select(nav, name)
  view:
    main height="100%" navigationKey=`${top(nav).id}`:
      column flex=1 navigationKey=`${top(nav).id}`:
        text "Page"
      if offline:
        row padding=8:
          text "No connection"
      row role="tablist":
        button role="tab" press=pick("home"):
          image "symbol:home"
          text "Home"
        button role="tab" press=pick("more"):
          image "symbol:list"
          text "More"
```

```text
13:9 warning [lower-row-above-tabs] iOS does not show this between the pages and the tab bar: its space stays empty, because the system's tab bar covers it. Add `navigationTabAccessory=true` here, and iOS 26 and later show it in a capsule above the tabs; or put it inside each page, or write `appearance="none"` on the tablist to draw your own bar
```

### `lower-row-delete-button`

```contract
type Note = {
  id: string,
  title: string,
}
component App:
  state notes = [Note(id="1", title="Groceries")]
  action remove(id: string):
    notes = notes.filter(n => n.id != id)
  view:
    list flex=1:
      for n in notes key=n.id:
        row:
          text n.title
          button press=remove(n.id) destructive=true aria-label="Delete":
            image "symbol:delete"
```

```text
14:11 warning [lower-row-delete-button] if this button deletes the row, write `delete=<its press>` on the row and iOS, macOS and Android offer it as a swipe; the web, Linux and Windows refuse `delete` (`contract vocab list-rows`)
```

### `lower-row-lookup`

```contract
type User = {
  id: string,
  name: string,
}
type Post = {
  id: string,
  userId: string,
}
component App:
  state users = [User(id="u", name="One")]
  state posts = [Post(id="p", userId="u")]
  view:
    column:
      for p in posts key=p.id:
        for u in users key=u.id:
          if u.id == p.userId:
            text u.name
```

```text
15:9 warning [lower-row-lookup] each row of `posts` searches `users` (a nested `for`), so an update walks every row times every item (1,000 × 1,000 is about 100 ms on a Mac): join it in the data module, giving each row the field it reads
```

### `lower-row-motion`

```contract
component App:
  state order = ["b", "a"]
  view:
    list virtualized=true height=300 estimated-item-height=40:
      for name in order key=name:
        text name height=40 -exact-layout-transition="300ms ease"
```

```text
6:29 warning [lower-row-motion] in a `list virtualized=true`, iOS and macOS slide keyed rows of one loop that stay mounted and change order. On the web and Android the rows move immediately. For a short list that slides on all four platforms, put the `for` in a `column` inside a `scroll`
```

### `lower-row-own-list`

```contract
type Post = {
  id: string,
}
component App:
  state posts = [Post(id="p")]
  view:
    column:
      for p in posts key=p.id:
        text `${posts.map(q => q.id).indexOf(p.id)}`
```

```text
9:23 warning [lower-row-own-list] each row of `posts` walks `posts` (`.map`), so a row's work grows with the list: an update walks every row times every item, and past 65,536 list steps the row's binding is unset; count what a row needs once, in the data module, giving each row the field it reads (an offset, a position)
```

### `lower-row-slot`

```text
child state `…` names a region that was not lowered
mutation `…` has no enclosing arm
```

## Lowering S to Z

### `lower-saved-size`

```contract
type Entry = {
  id: string,
  text: string,
}
component App:
  state journal: Entry[] = [] persist
  view:
    text "Journal"
```

```text
6:31 warning [lower-saved-size] nothing limits how many records `journal` holds. A device saves at most 256 KiB of a `persist` state, counted as JSON, and a browser 65,536 characters. A longer value is not saved, the app is not told, and the next launch reads the last value that fitted. Give the list a maximum that fits, as in `Row[200]`, and add to it only while it has room. Keep more than that in a `collection`
```

### `lower-scheme-color`

```contract
type M = {
  prefersColorScheme: string,
}
component A:
  resource m = exactViewport() as shape M
  view:
    text "a" color=(m.prefersColorScheme == "dark" ? "#ffffff" : "#000000")
```

```text
7:23 [lower-scheme-color] `color` is chosen by `prefersColorScheme`, which costs a recommit on every appearance change and ignores the app's `setScheme`; write `color="light-dark(#000000, #ffffff)"`, which the host resolves
```

### `lower-screen-by-state`

```text
this `…` swaps the page between screens by state: on the web the browser's Back leaves the app, a reload loses the place and no screen can be linked, and on iOS no screen gets a Back button or the edge swipe. Make each screen a route: `routes` with a path for each, `push` to open one (a list's row pushes its detail) and `back` to return; a wide window then shows the list beside its detail (`contract vocab screen`, `contract vocab navigation-stack`). Top-level sections are tabs, each a route (`contract vocab tabs`)
```

### `lower-scroll-grows`

```contract
component App:
  view:
    column height="50%":
      text "Title"
      column flex=1:
        scroll flex=1:
          text "body"
```

```text
5:7 warning [lower-scroll-grows] this `column` is at least as tall as its content, so the `scroll` at line 6 inside it is too and never scrolls: a flex item's minimum height is its content's unless it scrolls itself (CSS `min-height: auto`). Write `min-height=0` on this `column`
```

### `lower-scroll-start`

```contract
component App:
  view:
    scroll scroll-start="end":
      view width=600 height=80
```

```text
3:12 [lower-scroll-start] `scroll-start` on a `scroll` needs one that scrolls sideways only: write `overflow-x="scroll" overflow-y="hidden"`. A vertical transcript is a `list virtualized=true` (`contract vocab chat-thread`)
```

### `lower-scroll-unbounded`

```contract
component A:
  view:
    column:
      scroll:
        text "a"
```

```text
4:7 [lower-scroll-unbounded] `scroll` grows with its content here. Give it a height limit such as `max-height=400` or use `flex=1` in a bounded column
```

### `lower-scroll-zoom-child`

```text
`…` moves and scales this element, so `…` cannot be on it. Put it on an element inside, or remove `…`
`…` zooms one child. Put the photo alone in the `scroll`, or put everything that zooms in one `column`
```

### `lower-search-tab-last`

```contract
routes nav:
  tab home "/"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      row role="tablist":
        button role="tab" aria-controls="panel-home" aria-selected=true rel="Search":
          text "Home"
        button role="tab" aria-controls="panel-more" aria-selected=false:
          text "More"
```

```text
7:9 warning [lower-search-tab-last] write the search tab last: iOS 26 draws it at the trailing end of the tab bar, and the hosts that keep the written order (the web, the Mac's sidebar, Android) then agree with it
```

### `lower-search-tab-second`

```contract
routes nav:
  tab home "/"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      row role="tablist":
        button role="tab" aria-controls="panel-home" aria-selected=true rel="search":
          text "Home"
        button role="tab" aria-controls="panel-more" aria-selected=false rel="search":
          text "More"
```

```text
9:9 warning [lower-search-tab-second] this tablist already has a search tab (the first tab with `rel="search"`); this one is an ordinary tab on every host. Drop its `rel`, or move the word to the tab that is the app's search
```

### `lower-select-after-push`

```contract
routes nav:
  tab today "/"
  tab patterns "/patterns":
    shared "/patterns/open"
component App:
  action follow(url: string):
    nav = select(push(nav, url), "patterns")
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text e.name
```

```text
7:11 warning [lower-select-after-push] this `select` does not land the visit on "patterns": `push` adds its visit to the selected tab's stack, whatever tab declares the route, so the visit stays on the tab being left. To open a location on its route's declared tab, write `open(nav, url)`, which puts the route's declared chain in place of that tab's stack (`contract vocab tabs`)
```

### `lower-selection`

Read the full message for this ID in the compiler output for your program.

### `lower-share-picture`

```contract
component A:
  action go:
    share(files=["#card"])
  view:
    button press=go:
      text "a"
```

```text
3:18 [lower-share-picture] `files=["#card"]` names no element: nothing in the view has `id="card"`, so there is no element to draw. Give the element to share `id="card"`
```

### `lower-shared-then`

```contract
type Reply = { ok: bool }
source reserve(id: string) -> Reply:
  url "https://tools.example/reserve"
  method "POST"
  body json
source cancel(id: string) -> Reply:
  url "https://tools.example/cancel"
  method "POST"
  body json
component App:
  state note = ""
  mutation reserved as shape Reply then answered
  mutation cancelled as shape Reply then answered
  action hold:
    send reserved = reserve("t1")
  action drop:
    send cancelled = cancel("t1")
  action answered:
    if match reserved { case some(r) => r.ok, case none => false }:
      note = "Reserved"
    elif match cancelled { case some(r) => r.ok, case none => false }:
      note = "Cancelled"
  view:
    column:
      button "Reserve" press=hold
      button "Cancel" press=drop
      if failed(reserved) || failed(cancelled):
        text "No connection. Try again."
      text note
```

```text
19:8 warning [lower-shared-then] `answered` runs after an answer to `reserved` and after one to `cancelled`, and each keeps its last answer. Once this is true for `reserved`, a later answer to `cancelled` takes this branch too. Write an action for each after `then`, and put what they share in a third action that both call
```

### `lower-shared-twice`

```contract
component App:
  view:
    row:
      text "Find" sharedElement="label"
      text "Search" sharedElement="label"
```

```text
4:33 warning [lower-shared-twice] `sharedElement="label"` is also on the element at line 5, and they show together. A name moves only while one element on the screen has it, so none of them moves. Give each its own name, or show one at a time
```

### `lower-signed-out-answer`

```contract
type Orders = { title: string }
source getOrders(token: string) -> Orders:
  url "https://notes.example/orders?of={token}"
routes nav:
  tab home "/"
  login "/login"
component App:
  state token = "" persist
  resource orders = getOrders(token) as shape Orders
  action signOut():
    token = ""
    nav = reset(nav, "/login")
  view:
    column navigationKey=`${top(nav).id}`:
      text orders.title
      button "Sign out" press=signOut
```

```text
9:3 warning [lower-signed-out-answer] after a sign-out the next person sees what `orders` loaded for the one who left, until a new answer arrives, or for good if that request fails. The request reads `token`, which `signOut` clears. Add `when token != ""`, which removes the answer as soon as it is false
```

### `lower-single-tab`

```text
this tab bar has … tab…: a tab bar is for moving between two or more sections, and one tab is a bar that does nothing. For a single screen, drop the `role="tablist"` and the `tabpanel` around the routes, so the routes are the navigation root's children (one stack); add the other tabs if the app has them (docs/site/pages/navigation.md)
```

### `lower-sort-direction`

```text
the direction of `sortBy` is `"asc"` or `"desc"`
```

### `lower-sound-format`

```text
sound `…` …; a sound is a WAV of 16-bit integer or 32-bit float PCM, one or two channels, at 8–96 kHz: …
```

### `lower-sound-long`

```text
sound `…` is … s; a sound is a short clip, at most 10 s: play longer audio with `audio`
```

### `lower-sound-path`

```text
a sound source is relative to its app directory; compile this source with `compile_path`
sound source `…` must be a portable relative path under the app directory
sound source `…` must be under the app's `assets/` directory
```

### `lower-sound-undeclared`

```text
"…" is not a declared sound, so each step or `playSound` that plays it is dropped at run time and nothing sounds (the journal says `"…" is not a declared sound`); declare it at the top level: `sound "…"`
`…` builds a sound's path, and …: each step or `playSound` that plays one is dropped at run time and nothing sounds (the journal says `… is not a declared sound`); declare every file it can name at the top level, a `sound "…"` line each
```

### `lower-sound-unreadable`

```text
sound asset root `…` is unreadable: …
sound source `…` is unreadable: it resolves outside the app directory
sound source `…` is unreadable: …
```

### `lower-source-paged-resource`

```text
use `…` through its served collection or remove `next` for a single reply
```

### `lower-source-sites`

```text
mapped lowering needs source provenance from `check_all(file, true)`
```

### `lower-stale-answer`

```contract
source oneNote(id: string) -> string:
  url "https://notes.example/notes/{id}"
source rename(id: string, title: string) -> string:
  url "https://notes.example/notes/{id}"
  method "PATCH"
  body json
component App:
  state openId = "1"
  resource title = oneNote(openId)
  mutation saved as shape string
  action open(id: string):
    openId = id
  action save:
    send saved = rename(openId, title.trim())
  view:
    column:
      button "Open note 2" press=open("2")
      button "Save" press=save
```

```text
14:33 warning [lower-stale-answer] when `openId` changes, `title` still reads the answer for the earlier `openId` until the new one arrives, and for good if that request fails. `save` then sends the earlier answer: put this under `if current(title):`
```

### `lower-state-dead`

```contract
component App:
  view:
    button "OK":
      :active:
        scale=0.97
```

```text
5:9 warning [lower-state-dead] `:active` never holds here: the node writes no `press`, so its rows never show
```

### `lower-state-literal`

```text
`…` in `:…` is computed: the host applies its state on its own, with no round trip to the runner, so its rows are literals (a token's name is one)
```

### `lower-state-press-paint`

```text
`…` in `:…` and `…` both say the press's look: keep one spelling
```

### `lower-state-row`

```contract
component App:
  view:
    button:
      :active:
        scale=0.9
        -exact-press-scale=0.8
      text "x"
```

```text
6:9 [lower-state-row] `-exact-press-scale` in `:active`: a state part takes paint rows only, so a state never lays out and is the host's press; `:active` takes `background-color`, `color`, `cursor`, `opacity`, `scale`
```

### `lower-state-target`

```contract
style Base:
  width=0
style Arm:
  width=30
  :disabled:
    opacity=0.1
component App:
  state on = false
  state more = true
  view:
    button("a", style=[on ? Arm : none])
```

```text
6:5 [lower-state-target] a state part on a native button, whose non-press states are the platform's: its states are the platform's; style it with `accent-color`, or a box of your own
```

### `lower-strings`

```text
`t` needs its key and the app's tables
a placeholder is filled by name
give `t` the value it chooses by
shorten `…` in strings/en.json to at most … bytes
```

### `lower-style-attr`

```contract
style Card:
  padding=16 testId="card"
component A:
  view:
    column class=Card:
      text "a"
```

```text
2:14 [lower-style-attr] `testId` cannot be in `style Card`: a style holds style rows and styleable props (`backgroundMaterial`, `glassGroup`, `buttonStyle`, a list's `listStyle`) only — no `testId`, no handlers, no other props
```

### `lower-style-conditional-look`

```contract
style Base:
  padding=8px
style HoverMod:
  :hover:
    opacity=0.5
component App:
  state active = true
  view:
    button(style=[Base, active ? HoverMod : none]):
      text("hi")
```

```text
9:25 [lower-style-conditional-look] conditional `style=[...]` branches differ on host-literal look `:hover opacity`: `:hover` and `:focus-visible` rows must match across both branches
```

### `lower-style-duplicate`

```contract
style Card:
  padding=16
style Card:
  padding=8
component A:
  view:
    column class=Card:
      text "a"
```

```text
3:1 [lower-style-duplicate] `style Card` is declared twice
```

### `lower-style-prop`

```contract
style Material:
  glassGroup=8
style Empty:
  opacity=1
component App:
  state on = true
  view:
    box class=(on ? Empty : Material)
```

```text
2:3 [lower-style-prop] Only some arms of `class=` set `glassGroup`. Set it on the node, in every style, or in none of them
```

### `lower-summary-card-in-list`

```text
`SummaryCard` in a grouped list's section is a grey card inside its white cell: put it above the `list`, or in a first `section background-color="transparent"`, which has no card (pattern one-screen)
```

### `lower-surface`

```text
a surface is a name or `name(args)`
```

### `lower-surface-signature`

```text
Drawer …: place the call on a canvas with a checked argument signature
```

### `lower-surface-tag`

```text
`surface` belongs to `canvas`, not `…`
```

### `lower-surface-unknown`

```contract
type Hud = { score: number }
component App:
  resource hud = exactSurface("wrold") as shape Hud
  view:
    canvas surface=world() width="100%" height="100%":
      text `${hud.score}`
```

```text
3:31 warning [lower-surface-unknown] surface `wrold` is not used by a canvas, so this record keeps its default values. The app's canvases are `world`
```

### `lower-svg-attr`

```contract
component App:
  view:
    svg width=10 height=10 viewBox="0 0 10 10":
      g color-scheme="dark":
        rect width=5 height=5
```

```text
4:9 [lower-svg-attr] `color-scheme` on `g`: it does not apply to an SVG element
```

### `lower-svg-content`

```text
`…` cannot draw SVG `…`. Remove the inline filter and its references or target web.
`…` does not hold `…`
`…` is an SVG element: it goes inside an `svg` or a `g`
an `svg` or `g` holds SVG elements (svg, g, path, polyline, polygon, circle, ellipse, line, rect), not `…`
```

### `lower-svg-length`

```text
`…()` on SVG `…` is refused: use user units (unitless), px, in, cm, mm, Q, pt, pc or %, with no space before the unit
`…` on SVG `…` is refused: use user units (unitless), px, in, cm, mm, Q, pt, pc or %, with no space before the unit
```

### `lower-svg-use-foreign-object`

```text
the `foreignObject` in `#…` draws nothing through SVG `use`. Place it directly in the SVG for the web; for content on every host, position an ordinary box over the SVG
```

### `lower-swipe-wiring`

```contract
component App:
  state items = ["Milk", "Eggs"]
  action remove(item: string):
    items = items.slice(0, 2).filter(i => i != item)
  view:
    column:
      for i in items key=i:
        scroll swipeContent=`row-${i}` overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory":
          row id=`row-${i}` width="100%" flex-shrink=0 scroll-snap-align="start":
            text i
```

```text
8:16 warning [lower-swipe-wiring] `swipeContent` is written without `swipeLeading` or `swipeTrailing`, so the row has no action to reveal and iOS refuses it (`it names no swipeLeading or swipeTrailing control`): name the action button's `id` in `swipeTrailing`, a button inside this `scroll` after the content (`contract vocab list-rows`)
```

### `lower-symbol-alias`

```contract
component A:
  view:
    image "symbol:x" width="2em" alt="Close"
```

```text
3:11 warning [lower-symbol-alias] symbol `x` is the role `close`: write `symbol:close`
```

### `lower-symbol-platform`

```text
symbol `sf/…` draws only on Apple, and the app ships …, where it is blank. … an icon in app.forma's `icons` block, for example `icon.… = icon(sf "…", role "pencil")`. Choose a role from `contract vocab symbol` or replace `role "pencil"` with `svg "icons/….svg"` and draw `assets/icons/….svg` as …. Use `symbol:icon.…`…
symbol `sf/…` is blank on … too: declare `icon.…` as the first `lower-symbol-platform` warning shows, and write `symbol:icon.…`
symbol `sf/…` is blank on … too: write `symbol:…`, the role, which draws on every host
```

### `lower-symbol-tint`

```contract
component App:
  view:
    image "symbol:add" -exact-tint-color="light-dark(#123456,#abcdef)" alt="Add"
```

```text
3:24 warning [lower-symbol-tint] `-exact-tint-color` on a `symbol:` image does nothing: a symbol is drawn in its `color` on every host, and `-exact-tint-color` colours a raster image or a native control's face; write `color="light-dark(#123456,#abcdef)"` instead
```

### `lower-symbol-unknown`

```contract
type Action = { label: string, icon: string }
component App:
  derive actions = [Action(label="Import", icon="symbol:import")]
  view:
    column:
      for a in actions key=a.label:
        image a.icon alt=a.label
```

```text
3:49 warning [lower-symbol-unknown] symbol `import` is not a role, so an image that takes it is blank; `contract vocab symbol` lists the roles; or name any SF Symbol as `symbol:sf/<name>` (`symbol:sf/import`), drawn on Apple and blank elsewhere, so a tab or button that must show everywhere takes a role or an icon token (`icons` in app.forma)
```

### `lower-symbol-variant`

```contract
component App:
  view:
    image "symbol:star-fill" -exact-symbol-variant="fill"
```

```text
3:30 warning [lower-symbol-variant] `symbol:star-fill` is a filled symbol already, so `-exact-symbol-variant="fill"` changes nothing here: drop it, or name the symbol without its fill
```

### `lower-table-content`

```contract
component App:
  view:
    table:
      td:
        text "a"
```

```text
4:7 [lower-table-content] `td` belongs in a `tr`
```

### `lower-text-px-width`

```contract
component App:
  view:
    column width=120 padding=8:
      text "Hello"
```

```text
3:5 warning [lower-text-px-width] this box's absolute `width` keeps its width bounded while its text can grow at accessibility sizes and may overrun it: express the width and its bounds in `rem` (for example, `width="3rem"`) so they follow the root font, or let the content determine the width. Native Apple controls use the Apple control font, which can scale with Dynamic Type; web controls inherit, and Linux control defaults are fixed
```

### `lower-text-range`

```text
A password field gives no `TextRange`, because the range would lead back to the secret. Let the person edit the field.
`TextRange` requires the web, iOS or macOS, where the editor checks and undoes the edit. On this host take the `InputEvent` and write the field's whole value.
```

### `lower-theme-name`

```text
`…` is a CSS keyword; name the token otherwise
```

### `lower-theme-tint`

```text
`…="…"` names a role drawn in the tint itself: the tint is a colour, a platform colour or another role
`…` is drawn in the app's tint: a theme sets the tint with `AccentColor`
```

### `lower-theme-value`

```text
`…`: a profile's colour (`color(--…)`) is named whole by another token, not inside an expression or under `when`
`…`: a profile's colour (`color(--…)`) is named whole, not inside an expression
`…`: this `when` holds at the default modes, where the token is a profile's colour (`color(--…)`): the plan carries the default modes' value, which a profile's colour must be
```

### `lower-time-format`

```contract
component App:
  view:
    time datetime=0 format="unknown"
```

```text
3:21 [lower-time-format] `format` is a named presentation: relative, timer, countdown, date-short, date-medium, date-long, date-full, time-short, time-medium
```

### `lower-time-instant`

```contract
component App:
  view:
    time format="relative"
```

```text
3:5 [lower-time-instant] `time` needs `datetime`, an instant in epoch milliseconds
```

### `lower-timeline-endless`

```contract
keyframes fade:
  to opacity=0
component A:
  view:
    box animation="fade 1s infinite" animation-timeline="--pull" animation-range="0px 100px"
```

```text
5:19 [lower-timeline-endless] `fade` repeats forever, and this `animation` follows an `animation-timeline`: a timeline spans an animation's whole length, so it must end
```

### `lower-timeline-row`

```contract
keyframes ring:
  to r=40
component A:
  view:
    box animation="ring 1s linear both" animation-timeline="--pull" animation-range="0px 100px"
```

```text
5:19 [lower-timeline-row] `keyframes ring` animates `r`, and this `animation` follows an `animation-timeline`: a timeline drives paint rows only (opacity, translate, scale, rotate, the colours, box-shadow), never layout or geometry
```

### `lower-timer-interval`

```contract
component A:
  state n = 1
  action tick:
    n = n + 1
  task t mount:
    every(0, tick)
  view:
    text "a"
```

```text
6:5 [lower-timer-interval] `every` needs a whole number of milliseconds, at least 1; given 0: a tick each display frame is `every(frame, …)`
```

### `lower-timer-wait`

```contract
component App:
  state count = 0
  action tick:
    count = count + 1
  task t mount:
    after(1, tick, wait=bogus)
  view:
    text "timer"
```

```text
6:20 [lower-timer-wait] Use one `wait=frame|update|scrollend|idle` with optional `max=1..4294967295` for scrollend or idle, or `tolerance=0..4294967295`. Values must be literal whole milliseconds; specify each option once
```

### `lower-tip-id`

```text
a tip needs its element's `id`: the platform remembers by it whether the person has seen or done the tip, across launches and whatever the title's language
```

### `lower-tip-image`

```text
`tipImage` takes a symbol, `symbol:<role>` or `symbol:sf/<name>`; given `…`
```

### `lower-tip-parts`

```text
`…` belongs beside a `tip`, the tip's title
```

### `lower-title-twice`

```text
this heading says …, as the route's `header` heading does, so the title shows twice: on iOS … and once in the page, and on the web just under the header that says it. Drop this heading, or make it say something else (a section's own name, "Results") — the bar's title already names the screen (`contract vocab navigation-stack`)
```

### `lower-toolbar-order`

```contract
routes nav:
  home "/"
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` flex=1:
          row role="toolbar" toolbarPlacement="bottom" aria-label="Actions":
            button "Delete" commandfor="confirm" command="show-modal"
          dialog id="confirm" aria-label="Delete draft?":
            button "Cancel" commandfor="confirm" command="close"
```

```text
8:11 warning [lower-toolbar-order] iOS leaves these actions inline because the bottom toolbar must be the last child of the route. Move the `dialog` above this row.
```

### `lower-transform-drag-handlers`

```text
`…` without `…`: a transform drag needs both (the page's geometry and the release), or it never starts; add `…=`
```

### `lower-transform-drag-ineligible`

```text
`transformDragFor="…"` cannot bind: … …
```

### `lower-transform-drag-owners`

```text
`transformDragFor`: …; only the first valid target owns the transform drag, and ownership is never stolen while it has a valid binding. Other targets' handles stay inactive. Mount handles only for the active target
```

### `lower-typed-hole`

```text
typed hole `?` cannot be lowered into a plan
typed hole `?` cannot be lowered into a plan: replace `?` with a concrete expression before release build
```

### `lower-unexpanded-node`

```text
pre-expansion vNext node survived into lowering
```

### `lower-unexpanded-outcome`

```text
`is` outcome test survived into lowering
```

### `lower-unheard-failure`

```contract
type Sent = { ok: bool }
source upload(take: string) -> Sent:
  url "https://choir.example/takes"
  method "POST"
  body json
component App:
  state uploading = false
  mutation sent as shape Sent then finish
  action keep:
    uploading = true
    send sent = upload("Take 1")
  action finish:
    uploading = false
  view:
    button "Keep" press=keep disabled=uploading
```

```text
8:3 warning [lower-unheard-failure] nothing reads the failure of `sent`. `then` runs only after a good answer, so after a lost connection the person who pressed hears nothing, and any state set for the request stays set. Add `on failed(e):` that says what happened and sets the state back, or show `failed(sent)`
```

### `lower-uninlined-use`

```text
`children` is inlined away before lowering
component `…` was not inlined
missing hoisted device fact `…`
```

### `lower-unknown-action`

```text
`…` is not a typed action prop
`…` is not an action in scope
`…` is not an action of the component
```

### `lower-unknown-attr`

```contract
component A:
  view:
    text "a" resizeMode="cover"
```

```text
3:14 [lower-unknown-attr] `text` has no attribute `resizeMode`; `resizeMode` is spelled `object-fit` here, the web's name
```

### `lower-unknown-class`

```contract
component A:
  view:
    column class=Card:
      text "a"
```

```text
3:18 [lower-unknown-class] `class=Card`: no `style Card` in this file
```

### `lower-unknown-enum`

```text
unknown enum `…`
```

### `lower-unknown-field`

```text
`…` has no field `length`
`…` has no field `…`
```

### `lower-unknown-function`

```text
`…` is not in the stdlib roster
```

### `lower-unknown-name`

```text
read a write result's `id` after a named origin `add` in the same action block
unknown name `…`
```

### `lower-unknown-role`

```contract
component App:
  view:
    box role="buton"
```

```text
3:14 [lower-unknown-role] `role="buton"` has no concrete ARIA role; did you mean `button`?
```

### `lower-unknown-tag`

```contract
component A:
  view:
    widget "a"
```

```text
3:5 [lower-unknown-tag] unknown tag `widget`
```

### `lower-unlowerable-type`

```text
`…` has no plan type
```

### `lower-unshown-app`

```contract
component Masthead:
  view:
    text "The Village Post"
component App:
  view:
    column:
      Masthead()
      text "Today's stories"
```

```text
4:1 warning [lower-unshown-app] nothing shows `App`: the app opens the first component in the file, which is `Masthead`. Move `App` above `Masthead`
```

### `lower-view-no-height`

```contract
component App:
  view:
    column flex=1:
      text "Results"
      result-rows width="100%" flex=1
```

```text
5:7 warning [lower-view-no-height] this module's view grows in a parent that is as tall as its content, so there is no space to fill and nothing shows unless the module reports a size. Write a `height` in place of `flex`, or give each box around it a height, such as `height="100%"`
```

### `lower-virtualized-list-slot`

```contract
type Row = { id: string }
component App:
  state rows: Row[] = [Row(id="1")]
  view:
    list(virtualized=true, flex=1):
      @header:
        text("H")
      @rows:
        for row in rows key=row.id:
          text(row.id)
```

```text
6:7 [lower-virtualized-list-slot] `virtualized=true` `list` only accepts `@rows` and `@empty`; place headers, sticky bars, or footers outside the virtualized `list` or omit `virtualized=true`
```

### `lower-visible-ellipsis`

```contract
component App:
  view:
    text "A long title" white-space="nowrap" text-overflow="ellipsis"
```

```text
3:46 warning [lower-visible-ellipsis] With visible overflow, the web lets the line run past the box even when a native label shows an ellipsis. For `text-overflow="ellipsis"`, add overflow="hidden" to this element.
```

### `lower-visible-keys`

```contract
type Port = { visibleKeys: number[] }
type Seen = { scroll: Port? }
component App:
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
  view:
    list id="words" virtualized=true height=120 estimated-item-height=40:
      for word in ["A", "B"] key=word:
        text word
```

```text
4:3 [lower-visible-keys] `visibleKeys` is declared `number[]`, and the `for` of the list "words" is keyed by a string. Declare `visibleKeys: string[]`
```

### `lower-void`

```text
`hr` is a void element, HTML's separator: it takes no children
`progress` takes no children: it is the platform's own control (name it with `aria-label`)
```

### `lower-width-padding`

```contract
component App:
  view:
    column padding=16 width="100%":
      text "a"
```

```text
3:5 warning [lower-width-padding] `width="100%"` with padding is wider than its parent by the padding (the width is of the content, as in CSS's `content-box`), so it runs past its parent and, on a phone, past the screen's right side: drop the width (a block or a stretched flex item fills its parent; give a `flex=1` field `min-width=0`) or say `box-sizing="border-box"`
```

### `lower-window-restore`

```text
`restore` requires the web, macOS, iOS, iPadOS, Android or Linux. Use ordinary `state` for local values on this host.
```

### `lower-zero-size`

```contract
component A:
  state n = 0
  action go:
    n = 1
  view:
    column:
      button press=go testId="go"
```

```text
7:7 [lower-zero-size] `button` has no children and no size, so it has zero area and nothing to press: give it children or a size
```

## Imports and blocks

### `contract-animation-ambiguous`

```text
`…` beside a computed value is the animation's name or a keyword depending on the value when it runs, and `…` here is keyframes another file's `…` renamed; quote the name (`'…'`) or name the keyframes otherwise
```

### `contract-app-code`

Read the full message for this ID in the compiler output for your program.

### `contract-build-entry`

```text
app.json declares no entry `…`. Choose a declared entry from … or add it to app.json.
```

### `contract-build-stdin`

Read the full message for this ID in the compiler output for your program.

### `contract-build-usage`

```text
usage: contract build <file.contract> [--stdin | --stdin-as <used.contract>] [-o <file.plan>] [--json] [--errors-only] [--map | --map-detail (requires -o)] [--entry <kind> (requires -o; no map or --stdin)] [--surface terminal (no --entry)] [--dev [--skip-typecheck]] [--dep-root <dir>] [--target <ios|macos|tvos|android|web|linux|windows>]
```

### `contract-event-handler`

```text
`…=` names an action of the root, `…=opened`
`…=…`: the root component has no action `…`
`…` of `…` is `…` here: `…` carries `…`
`…` takes … parameters, and `…` carries …
```

### `contract-event-root`

```text
`…` is heard on the root component's outermost node, where every app has one
`…` is heard once, on the root component's outermost node
```

### `contract-keyframe-literal`

```text
`…` in `keyframes …` must be a literal or a function of literals: keyframes are constant
```

### `contract-manifest`

Read the full message for this ID in the compiler output for your program.

### `contract-match-arms`

```contract
component A:
  state note: string? = none
  derive label = match note { case some(text) => text }
  view:
    text label
```

```text
3:18 [contract-match-arms] `match` on an option needs `case none`, or `case _` for the rest
```

### `contract-members-duplicate`

```text
`…` is declared in … and in …: a component's members are one set of names across its files; rename one
```

### `contract-members-owner`

```text
… has no `members …` block: a members file declares the component's members under one
… holds members of `…`, but `…` lists it: its block is `members …`
```

### `contract-members-twice`

```text
… is already listed by the `members` line on line … of …: a members file belongs to one component, listed once
```

### `contract-members-unlisted`

```text
no `members "…"` line in `…` lists this file, so its members belong to no component: list it in the component's body
no `members "…"` line in `…` lists this text, so its members belong to no component: compile the component's file by its path
```

### `contract-module-answers`

```text
`…` answers nothing: call it as a statement, `…(…)`
`…` reads `…`, which answers `…`: write `as shape …`
```

### `contract-module-argument`

```text
Declare `…` in `background_tasks` of app.json, as in `{"id": "…", "kind": "refresh", "handler": "refreshFeeds"}`. The handler is an app source that app.ts exports.
For `fetch=`, import a local async operation with a final string argument and a { type: string, body: bytes } result. Leave out the path, as in fetch=illustration(book).
Pass `at` for one time or `daily` for every day, not both.
Pass `group` with `groupSummary`: a summary stands for the reminders of its group.
Write `daily` as hours and minutes from "00:00" to "23:59", as in "08:30", not "…".
Write `kind` as text: the `kind` of an entry of `widgets` in app.json.
`…` declares no word `…` for `…`; its words are …
`…` has no option `…`; its options are …
`…` is one of …, given `…`
`…` is one option or one platform's word, `platform.word`
a platform's words are written one by one, `….word=value`
no implementation of `…` declares words for `…` on `…`; the platforms with words are …
```

### `contract-module-bound`

```text
`…`'s `…` is …, given …
`…`'s `…` requires …; change the literal to meet it
```

### `contract-module-bytes`

```text
Use `…` only in `fetch=`. Contract cannot store its bytes.
… carries bytes, which Contract has none of, and `app.ts` cannot …: change the provider to give Contract a type it can read, such as the path of a file with the bytes
… carries bytes, which Contract has none of: call it in `app.ts` and send Contract what it needs
… carries bytes, which Contract has none of: on Linux and Windows read it in `app.ts` with `for await`, and elsewhere change the provider to give Contract a type it can read, such as the path of a file with the bytes
```

### `contract-module-color`

```text
`…`'s `…` is a CSS colour, given …
```

### `contract-module-declared`

```text
Add an entry with the kind `…` and the family `systemSmall`, `systemMedium` or `systemLarge` to `widgets` in app.json, or pass the `kind` of one that is there.
Declare the channel `…` in `host.android.notificationChannels` of app.json, or pass the id of a declared channel.
List the icon `…` in `alternate_icons` of app.json, or pass the name of a listed icon.
The `configuration` of the widget `…` in app.json has no parameter `…`. Add it there, or pass the `name` of one that it has.
The parameter `…` of the widget `…` in app.json has no value `…`. Add it there, or pass one that it has.
The widget `…` has no choices. Remove `configuration` from the call, or add a `configuration` to the widget in app.json.
`…`'s `…` declares `…` twice, differently: an … means one thing in the app, so write it the same way each time: first …, here …
a notification declares at most four actions
notification action names must be nonempty, contain neither `,` nor `=`, and be unique within their list
```

### `contract-module-entry-unsupported`

```text
`exact build` reads only `app.ts`, so it cannot load `exact:secrets` from this entry. Rename the entry to `app.ts`.
```

### `contract-module-kind`

```text
Use `…` from `…` as a Contract resource. TypeScript can call only `async` operations….
`…` is a send of `…`: a mutation sends it, `send m = …(…)`
`…` is a source of `…`: a resource reads it, `resource r = …(…) as shape …`
`…` is a stream. Use a `read` for `pages` or `for`, or subscribe once without either clause.
`…` is a surface of `…`: a canvas draws it, `canvas surface=…(…)`
`…` is an event of `…`: the root hears it, `…=action` on the root component's outermost node
```

### `contract-module-literal`

```text
Write the service type as text, as in `type="_example._tcp"`. The protocol is `_tcp` or `_udp`.
`…`'s `…` is written out, a list of literals: the permissions it asks are derived from it at bake
`…`'s `…` is written out, a list of records of literals: the app's declarations are read from it at build
`…`'s `…` names a function of the data module's `tools` by a string literal, `…="placeOrder"`
```

### `contract-module-placeholder`

```text
`…` is answered on the device, never at build: write `else empty()`
```

### `contract-module-positional`

```text
`…` takes keyword arguments only, `name=value`; its options are …
```

### `contract-module-published-value-unsupported`

```text
`…` declares `…` under `…`, which is not admitted from Contract in this slice. Remove this import.
```

### `contract-module-requirement-unsupported`

Read the full message for this ID in the compiler output for your program.

### `contract-module-shape-name`

Read the full message for this ID in the compiler output for your program.

### `contract-module-state`

```text
`…` and `…` both declare the agent's state `…`
`…` declares the agent's state `…`, which is the agent's own: name it another way
```

### `contract-module-stream-unsupported`

```text
`…` declares `…` under `…`, which is not admitted from Contract in this slice. Remove this import.
```

### `contract-module-surface`

```text
`…`'s `…` names a canvas's surface; no canvas here places `…`, and the file's are …
```

### `contract-module-target-unsupported`

```text
Cannot collect frame_health on … with this manifest. Set frame_health.mode to "off" or build for iOS with host.ios.minimumOS of 18.0 or later.
On …, `writeText` from `@exact/clipboard` runs only as a Contract statement. Remove it from the TypeScript import and call it in an action.
On …, `…` from `@exact/notifications` runs only from Contract. Remove it from the TypeScript import and call it in an action.
Place a Viewfinder from @exact/media to call … on the active camera.
Remove `…` from `…` on `…`. …
Remove `…` from `…` on `…`. ……
Remove `…` from scheduleLocal on …, or make the call under `if page.platform == "ios":`, where `page` is the resource `exactPage()`. On … a reminder shows when the call runs.
Remove `…` on … or use it in a macOS entry.
Remove alternate_icons for … or build for iOS or Android.
Remove controls for …. Recording controls require a standalone iOS development build.
Remove notificationclick on …. Use tapUrl on Android and Linux. iOS, macOS and the web deliver reminder clicks.
Remove tapUrl from scheduleLocal on …. Use iOS, macOS, Android, Linux or the web to open reminder paths.
Remove … for `…` or choose a supported target. ….
Remove … from … for `…` or choose a supported target. Contract cannot call it on ….
The web cannot load `exact:secrets`, because every script of a page can read what the page stores. Remove the import. Let your server keep the login in an HttpOnly cookie.
Use … from … on … in a standalone app without ….
Use … with scheduleLocal in the same app.
`Browser` from `@exact/webview` is unavailable on `…`. Remove the view and its commands or build a standalone macOS app.
`audioLevel` is unavailable on `…`. Remove `…` and its imports for this target or use iOS, macOS, Android or the web.
`shader` of `@exact/shader` is not supported on `…`: a shader canvas draws on the web, Android, iOS and macOS. Use an image or a gradient here.
`…` cannot place children in the `slot` of `…`. Use a column around the view and its children on this target or build for Android, iOS or macOS.
`…` does not support the `…` slice on `…`. ……
`…` slice `…` is not supported on `…`: …
iOS cannot run the `…` launch module or read `moduleConfig.…`. Move `…` from `launch` to `host.macos.launch` in app.json, which iOS does not read.
… cannot load `exact:secrets`. Remove the import from this target's entry.
… is not supported on `…`: …
```

### `contract-module-view-unsupported`

```text
`…` declares `…` under `…`, which is not admitted from Contract in this slice. Remove this import.
```

### `contract-module-with`

```text
`…` takes no `with` context
```

### `contract-more-errors`

```text
… not listed (…): repair those above and check again to see the rest
```

### `contract-no-imports`

```contract
use theme from "./theme.ts"
component A:
  view:
    text "a"
```

```text
1:1 [contract-no-imports] `use … from "./theme.ts"` is not admitted: only a `.contract` file may be used — data comes from the app's Rust data source and formatting from the stdlib roster
```

### `contract-output-write`

Read the full message for this ID in the compiler output for your program.

### `contract-package-unnamed`

```text
the package `…` is outside the app and its `package.json` has no `name`: a package outside the app needs a name in its package.json
```

### `contract-sequence-body`

```contract
component A:
  state on = false
  action go:
    on = true
  sequence s when on:
    every(100, go)
  view:
    text "a"
```

```text
6:5 [contract-sequence-body] `every(…)` is not `play`: a sequence body is one `play(tracks, bpm=…)`: the tracks, then `bpm=` (or `clock=`), `from=`, `countIn=`, `clockOut=` and `ended=` by name
```

### `contract-source-root`

```text
`source …` is declared outside the app's root file. Move it to `app.contract`. Every file can call it by name, without `use`
```

### `contract-style-literal`

```contract
style Card:
  padding=16 gap=n
component A:
  view:
    text "a"
```

```text
2:14 [contract-style-literal] `gap` in `style Card` must be a literal: a style is constant, and a node's own attribute may compute
```

### `contract-task-body`

```contract
component A:
  state n = 1
  action tick:
    n = n + 1
  task t mount:
    later(60, tick)
  view:
    text "a"
```

```text
6:10 [contract-task-body] a task body is `every(ms, action)`, `every(frame, action)`, `after(ms, action)` or `change(action)` with `key=`
```

### `contract-timeline-quoted`

```contract
timeline P
component App:
  view:
    text "a" animation-timeline="P"
```

```text
4:33 [contract-timeline-quoted] `animation-timeline="P"` is a string, not the declared `timeline P`: write it unquoted, `animation-timeline=P`
```

### `contract-timeline-unknown`

```contract
style Waiting:
  animation-timeline=Pending
component A:
  view:
    text "a" class=Waiting
```

```text
2:3 [contract-timeline-unknown] `animation-timeline=Pending` in `style Waiting`: no `timeline Pending` is declared or used
```

### `contract-ts-driver`

```text
A confined dataActor needs bytecode alone for iOS or macOS. Rebuild without --map.
expected a stateless native bytecode profile
invalid TypeScript driver refusal
invalid TypeScript driver result: expected bundle and manifest
invalid TypeScript driver result: unexpected extra payload
invalid TypeScript driver result: …
missing TypeScript bytecode
missing TypeScript source map; rebuild ts-tools or set EXACT_TS_TOOLS_DIR to a directory with a matching bin/exact-ts-build
```

### `contract-ts-imports-disabled`

```text
…: cannot inspect TypeScript data module imports without `contract`'s `ts-imports` feature; rebuild `contract` with default features
```

### `contract-ts-press`

```text
…`…` from `…` must run directly from a press, so TypeScript cannot call it. Remove the import and use `…` in an action in Contract.
```

### `contract-ts-public-env`

Read the full message for this ID in the compiler output for your program.

### `contract-ts-tools-missing`

```text
This build compiles app.ts with exact-ts-build, which is not installed. Run this from the clone: cargo install --locked --path js/ts-build --root "…"
```

### `contract-types`

Read the full message for this ID in the compiler output for your program.

### `contract-typescript-unsupported`

```text
The watch entry cannot run `app.ts` to answer `…`. Move this call to the phone or use Contract state or bundled data on the watch.
The … entry does not support TypeScript data modules. Build the main app without `--entry` to use `app.ts`.
```

### `contract-unreadable`

Read the full message for this ID in the compiler output for your program.

### `contract-use-builtin`

```text
no built-in module `…`; the built-ins are …
```

### `contract-use-collection`

```text
`…` is a collection; declare the collection in the file that uses it
```

### `contract-use-cycle`

```text
… returns to a file already being loaded. Leave out sources and APIs: every file calls those of the app's root file by name, without `use`. Move any other shared declaration to a third file
```

### `contract-use-declaration`

```text
Name a declared slice for operation … instead of ….
The installed clipboard declaration has no `writeText` operation. Restore the SDK declaration.
`copyText` and `copyImage` require the SDK clipboard writer. Import the installed package's write operation to use it.
`…` selects both a pinned module and a view interface; use a single workspace declaration for the operations and view.
cannot verify `…`'s compiled declaration for `…`; rebuild from source
cannot verify `…`'s compiled declaration; rebuild from source
cannot verify `…`'s compiled declaration; restore it or rebuild from source
cannot verify `…`'s compiled event `…`; restore its declaration or rebuild from source
cannot verify `…`'s compiled web provider `…`…; restore it or rebuild from source
cannot verify compiled package admission: the sidecar belongs to different plan bytes; rebuild from source
cannot verify compiled package admission: the sidecar has entry role `…`, expected `…`; rebuild from source
cannot verify compiled package admission: the sidecar is missing; rebuild from source
cannot verify compiled package admission: the source root or an importer directory is not portable; rebuild from source
cannot verify compiled package admission: this plan uses an obsolete package record in its runtime bytes; rebuild from source
cannot verify compiled package admission: …; rebuild from source
cannot verify the compiled provider of `…` event `…`; rebuild from source
saved entry `…` is no longer declared; rebuild the bake
```

### `contract-use-duplicate`

```text
`use * as …` takes the name `…`, which another `use` brings too; choose another alias
`use …` brings the … `…` declared in …, and another `use` already brought the one declared in …: a declaration is its file's, however alike the two read; declare it once and `use` it from that file, or rename one with `as`
```

### `contract-use-interface`

```text
`by platform` needs `…` to declare every name of the line, and it declares no `…`: declare it there, or `use` it from the file that does
`…` declares `…`, and `…` declares `…`: both need the same parameters, result, fields or values
`…` declares no component `…`, which `…` does: declare it with the same props and slot
`…` declares no … `…`, which `…` does: declare it in both files
`…` in `…` …: match the props, callbacks and slot that `…` declares
…: the file does not parse…
```

### `contract-use-local`

```text
Import `…` from an app or package source.
…: import app-owned modules by their `local/<slug>` name
```

### `contract-use-missing`

```text
`…` is a shape declared in `…`, and this file's `…` is a `fn`; rename one, then name the shape in a `use`
`…` is a … declared in `…`, which this file does not name
```

### `contract-use-namespace`

```text
`…` is a …, and `use * as` reaches only what an expression or an action can call: import it by name, as in `use … from "…"`
`…`, from `use * as …`, can only be called through, as in `….…(…)` in an expression or an action: import a component, a style or a type by name, as in `use … from …`
```

### `contract-use-package`

```text
`…`'s `exports` maps `…` to `…`, which is not a `./` path inside the package
no package `…` in an enclosing `node_modules`: add it to the app's `package.json` and install (`bun add …`, or `"…": "file:../path"` for a local library)
package `…` is declared in an enclosing `package.json` but not installed: run `bun install --frozen-lockfile` in that directory
the package `…` does not export `…` (its `package.json` `exports`)
…/package.json: not JSON: …
```

### `contract-use-package-outside`

```text
`…` resolves outside the app and pinned declarations; install it inside the app or use the pinned declaration.
```

### `contract-use-path`

```text
`by platform` chooses between files beside each other: name a `./` or `../` `.contract` file, not `…`
`…` has an empty or `.` segment
`…` is a file, not a package: write `./…`
`…` is not a package name
`…` is not a portable specifier: write `./file.contract`, `exact:name`, or a package name
`…` leaves the package `…`
`…` resolves to a file that is not `.contract`
a built-in module uses only built-ins, not `…`
keep the app and its Contract source on the same filesystem path root
… leaves the app directory; move the entry inside the app
…: a members file is a `.contract` file named by a relative path, `./` or `../`
```

### `contract-use-shadows`

```text
`use * as …` takes the name `…`, which already has a meaning in this file; choose another alias
`use …` brings a … `…` that this file declares too; rename one with `as`
```

### `contract-use-standard-unavailable`

```text
cannot verify `…`'s compiled declaration; restore it or rebuild from source
standard module `…` is not available in this tree; remove its import and uses or restore its pinned checkout declaration and use the package's root name
```

### `contract-use-unknown`

```text
`…` declares no component, shape, style, function, keyframes, or timeline `…`; …
…, exports no type named `…`
…, exports no value named `…`
```

### `contract-use-unreadable`

```text
cannot read `…`: there is no exact3 checkout at …, the path recorded when this program was built; restore it or build the program again
```

### `contract-use-unresolved`

This example passes source text to `contract::compile` without a file path. When you build a file, the compiler resolves the import relative to that file.

```contract
use Row from "./row.contract"
component A:
  view:
    text "a"
```

```text
1:1 [contract-use-unresolved] `use Row from "./row.contract"` needs this file's own path to resolve: compile it with `contract build <file>` (`compile_path`)
```

### `contract-use-view-tag`

```text
Give `…` a lowercase, hyphenated view tag with `as`.
`…` already names another view. Rename the import with `as`.
`…` is a generated tag. Import the view by its declared name.
```

### `contract-view-command`

```text
Give the view command a literal target id
Missing view command declaration
Missing view command target
No `…` has id `…`
`…` must identify exactly one `…`. Declare the action in the component that has the view, and place the view there once, outside any `for`
```

### `contract-view-prop`

```text
Give map either `…` or the corresponding children.
Invalid default for `…` prop `…`
Use map-marker, map-polyline, map-polygon, map-points or map-user under map. An if, a for or a match on an optional value can hold them, and nothing can be inside them.
`mapType` picks a MapKit look and needs iOS or macOS. On Android and the web, the style file of `styleUrl` sets the look.
`…` on `…` is `…`, as its package declares it, not `…`
`…` requires the prop `…`
… `…` is not one that every map draws. Write `AccentColor`, a color such as `#d42e12`, or a `light-dark()` of two.
```

## First frame

`exact check` catches the unknown page field during compilation. The viewport, transport and MIDI examples pass that check and fail when `contract::bake` prepares the first frame.

### `bake-activities-field`

```contract
type Activities = {
  pushToStartToken: string,
}
component A:
  resource activities = exactActivities() as shape Activities
  view:
    text activities.pushToStartToken
```

```text
[bake-activities-field] `activities`: exactActivities.pushToStartToken needs activities: Activity[], pushToStartActivities: PushStart[], pushToStartToken: option<string> or a bool fact; Activity fields are id, kind, state, activityState (string), token (option<string>); PushStart fields are kind, generation, shape (string)
```

### `bake-binding-trap`

Read the full message for this ID in the compiler output for your program.

### `bake-delivery-field`

Read the full message for this ID in the compiler output for your program.

### `bake-implementation-ambiguous`

```text
bake-implementation-ambiguous: … and … each implement … for web; name one in app.json implementations
bake-implementation-ambiguous: … and … each implement … for …; name one in app.json: "implementations": { "…": { "…": "…" } }
bake-implementation-ambiguous: …/… and …/… each implement … for web; name one in app.json implementations
```

### `bake-implementation-class`

```text
bake-implementation-class: … declares Rust sources and no "class"
```

### `bake-implementation-mismatch`

```text
bake-implementation-mismatch: … implements `…`, which names no version range of …; write `…@<range>`
bake-implementation-mismatch: … implements …, and the installed … is …
bake-implementation-mismatch: … implements …, which is not a version range of … (…)
```

### `bake-implementation-missing`

```text
bake-implementation-missing: app.json names … for … on web, and … does not declare `…`; add it to dependencies
bake-implementation-missing: app.json names … for … on web; install a provider that implements it for web
bake-implementation-missing: app.json names … for … on …, and …
bake-implementation-missing: … carries implementations for …, none for web; install a provider that implements … for web and name it in app.json implementations
bake-implementation-missing: … declares … as its web JavaScript, and … is not a file; restore it or reinstall …
```

### `bake-implementation-source`

```text
bake-implementation-source: … names …: …
```

### `bake-implementation-unbound`

```text
bake-implementation-unbound: import `…` from `…` covers …, but `…` binds `…`; bind `…` in app.json or remove the import
```

### `bake-layout`

```text
the first frame does not lay out: …
```

### `bake-midi-field`

```contract
type Port = {
  id: string,
  channel: number,
}
type M = {
  state: string,
  outputs: Port[],
}
component A:
  resource m = exactMIDI() as shape M
  view:
    text m.state
```

```text
[bake-midi-field] `Port` declares `channel`, which a MIDI port does not answer; it answers id, name, manufacturer, state
```

### `bake-native-class`

```text
bake-native-class: … declares "native" with no "class" naming a Rust type in …
```

### `bake-native-declaration`

```text
bake-native-declaration: …'s exact.json (…) cannot be read: …
bake-native-declaration: …'s exact.json (…) is not JSON: …
bake-native-declaration: …'s package.json exports …, which does not exist
```

### `bake-native-missing`

```text
bake-native-missing: the app depends on …, which is not installed: run bun install
```

### `bake-native-source`

```text
bake-native-source: … declares "native" with no "rust", the shim's root file
bake-native-source: … names …: …
```

### `bake-native-twice`

```text
bake-native-twice: … and … each declare a native module (exact.json "native"), and an app has one: depend on one of them
```

### `bake-package-twice`

```text
`…` and `…` share the short name `…`: a host finds a package by this name, so the app uses one of them
```

### `bake-page-field`

```contract
type Page = {
  focused: bool,
}
component A:
  resource page = exactPage() as shape Page
  view:
    text (page.focused ? "yes" : "no")
```

```text
5:3 [bake-page-field] exactPage() has no field `focused`. Choose from platform, visibilityState, frozen, onLine, canShare, canShareFiles, canSharePictures, canOpenFiles, pictureInPictureEnabled, screenCaptured, hasFocus, navigationType, persisted, restores, iframePartition, name.
```

### `bake-picker-id`

```contract
enum Mode = A | B
component App:
  state mode: Mode = Mode.A
  action pick:
    match mode:
      A:
        showPicker("missing-file-input")
      B:
        let _x = 0
  view:
    button press=pick:
      text "pick"
```

```text
7:9 [bake-picker-id] showPicker("missing-file-input") names no picker. Give a file, date, time, datetime-local or color input or a select the id "missing-file-input". Tests use testId separately.
```

### `bake-runner`

Read the full message for this ID in the compiler output for your program.

### `bake-scheme-twice`

```text
the image scheme `…:` is declared by … and by …: a scheme is one package's, so the app uses one of them
```

### `bake-scroll-unbounded`

```text
… is exactly as tall as its children (… pt) at …×… and nothing bounds it, so it grows with its content and never scrolls — give it a `height`, `max-height`, or `flex`
```

### `bake-share-target`

Read the full message for this ID in the compiler output for your program.

### `bake-surface-record`

```text
resource `…`: surface `…` is not used by a canvas
resource `…`: … must be `as shape` a record
resource `…`: … takes exactly one string-literal surface name
```

### `bake-transport-field`

```contract
type T = {
  state: string,
  beat: number,
}
component A:
  resource t = exactTransport() as shape T
  view:
    text t.state
```

```text
[bake-transport-field] `t` declares `beat`, which exactTransport does not answer; it answers state, reason, bpm, anchorAt, anchorBeat, clock
```

### `bake-undeclared-data`

Read the full message for this ID in the compiler output for your program.

### `bake-undeclared-hatch`

Read the full message for this ID in the compiler output for your program.

### `bake-unknown-module`

```text
`…` is not a native module of this app: ………
```

### `bake-view-prop-layout`

```text
… declares prop `…` for view `…`, but `…` is a layout attribute of the box; give the view prop another name
```

### `bake-view-twice`

```text
`…` is declared by app.json `modules` and by …: a tag is one per document, so take it out of `modules` or depend on another package
`…` is declared by … and by …: a tag is one per document, so the app depends on one of them
`…` is declared by … and …
```

### `bake-viewport-field`

```contract
type Viewport = {
  depth: number,
}
component A:
  resource viewport = exactViewport() as shape Viewport
  view:
    text `${viewport.depth}`
```

```text
[bake-viewport-field] `viewport` declares `depth`, which exactViewport does not answer; it answers width, height, devicePixelRatio, safeAreaTop, safeAreaRight, safeAreaBottom, safeAreaLeft, segments, keyboardHeight, screenReader, prefersReducedMotion, prefersReducedResourceUsage, prefersReducedTransparency, prefersContrast, differentiateWithoutColor, showBorders, prefersColorScheme, colorGamut, dynamicRange, displayMode, fullscreen, arrangementAvailable, liquidGlassAvailable, devicePosture, horizontalViewportSegments, verticalViewportSegments, pointer, hover, anyPointer, anyHover, visualViewport, orientationType, orientationAngle, gpuTier, accessibilityTextSize, update
```

### `bake-zero-size`

```text
… has zero area (…×…) at …×…, so nothing can press it — give it children or a size
```

## App manifests

### `app-auth-required`

```text
Add an `auth` block to app.json with `kind: oauth2-pkce` for `…`
```

### `app-auth-source-secret`

```text
Source secret `…` needs a valid `secret.keep …` grant or the name in app.json auth.secret
```

### `app-identity`

```text
the plan names app …, but app.json names …
```

### `app-json`

Read the full message for this ID in the compiler output for your program.

### `app-manifest`

```text
/dataActor: Declare `…` as an app source in Contract and export it from app.ts.
/dataActor: Remove dataActor from app.json, or move its sources to app.ts; a data actor cannot use app.rs.
/dataActor: Remove dataActor or use runtime rendering. A session actor cannot run during render=build.
/dataActor: `…` needs a foreground session. Use a separate background handler.
Call subscribePush() from @exact/notifications or remove quiet_push_when_shown from app.json.
Only the Mac, iOS, Android, Linux and Windows hosts draw with the uniform renderer yet. Remove `renderer` from app.json.
The uniform renderer cannot show an image’s `placeholder` or `fadeDuration`. Remove `renderer` from app.json to use the platform’s image view.
Use an ordinary iOS window host or remove handoff=true from the route.
```

### `grant-missing`

```text
`…` from @exact/child-process starts only a program a `process.spawn` line names, and no file of the app's data module has one: add a line for each program, such as `…` or `process.spawn /usr/bin/tar`, to the app's grants
… answers only under one of …, and no file of the app's data module names one: add …
```

### `grant-stateless-fetch`

```text
`…` has no effect on a stateless TypeScript source. It cannot enable `fetch`. For network reads, declare a `source` with a `url` in Contract.
```

### `intents-confirm`

```text
tool `…`'s `confirm` has blank text, and the person reads its `message` and `cancel`: write what the tool deletes in `message`, and leave `cancel` out for "Cancel"
tool `…`'s face has `confirm`, which a web page asks before a tool that destroys: remove it, or declare the tool `destroys` and name web in the face's `doors`
```

### `intents-destroys-door`

```text
tool `…` destroys, and the … door has no confirmation the person answers, so its face may not name it
tool `…` destroys, so a web page asks the person first: write the question in its face, as `"confirm": { "message": "Remove every item?" }`, or leave web out of the face's `doors`
```

### `intents-door`

```text
tool `…`'s face names door `…`; the doors are apple, android and web
```

### `intents-face-type`

```text
tool `…` returns …; a face's tool returns a string, number or bool
tool `…`'s face names parameter `…`, which its action does not take
tool `…`'s parameter `…` (…): …
```

### `intents-tool`

```text
intents.tools names `…`, and the app has no `tool …` line
```

### `intents-web-description`

```text
tool `…`'s face reaches the web door, and its description is blank: write what the tool does between its `tool` line's quotes, which an agent reads to choose it (WebMCP §4.2 requires a description), or leave web out of the face's `doors`
```

### `intents-web-name`

```text
tool `…`'s face reaches the web door, and its name is … characters: a WebMCP tool name is at most 128 (WebMCP §3, tool definition), so shorten the `tool` line's name, or leave web out of the face's `doors`
```

### `manifest-android-permission-missing`

```text
Declare the Android permission `…` in permissions.
```

### `manifest-app-id-mismatch`

```text
saved plan names app `…` but the selected manifest names `…`; select its app or rebuild from source
```

### `manifest-config-missing`

```text
Set `…` for `…` to a nonempty string.
Set packages["…"]["…"]["…"] to ….
```

### `manifest-duplicate`

```text
Remove duplicate ….
```

### `manifest-grant-missing`

```text
Add `… app:/tmp` to grants in app.json.
Add `… …` to `grants` in app.json.
Add `…` and the programs that the app runs to grants in app.json, as in `… git node`.
Add `…` to `… …` in grants of app.json.
Add `…` to grants in app.json.
Add one of … to grants in app.json.
```

### `manifest-grant-scope-owed`

```text
Remove `…` from `…`: it requires a `…` grant scoped by … for `…`. Manifest syntax for this scope is owed.
```

### `manifest-link-changed`

```text
The saved plan links a different set of app-owned packages. Rebuild from source.
```

### `manifest-package-unlisted`

```text
Add `…` to packages.
```

### `manifest-package-unused`

```text
Remove `…` or add a Contract use of it.
```

### `manifest-required`

```text
Add the required member `…`.
```

### `manifest-target-unknown`

```text
Choose a target from … instead of `…`.
```

### `manifest-type`

```text
Use a value allowed by the manifest schema.
Write a value of type ….
```

### `manifest-unknown-key`

```text
Remove unknown key `…`.
Replace unknown key `…` with `…` or remove it.
```

### `manifest-unreadable`

```text
Repair the manifest JSON: …
```

### `manifest-usage-description-missing`

```text
Write a nonempty usage description for `…`.
```

### `manifest-value`

```text
Add the required array entries.
Choose one of … instead of …. …
Declare `…` in `worlds` or remove it from `multiTouchWorlds`.
Remove U+FEFF. This byte order mark is invisible, and iOS refuses the signature of an app whose name starts with it.
Remove U+…. An associated domain cannot contain this character.
Remove U+…. The property list of an iOS or macOS app cannot contain this character.
Remove `…`. `…` opens the system's picker, which gives the app only the contacts that a person chooses and needs no permission.
Remove the excess object members.
Set `…` to a ….
Use a number within the manifest schema's range.
Use a value allowed by the manifest schema.
Use at most … array entries.
Use ….
Write a longer string.
Write a string matching …. …
Write a value of type ….
```

### `module-member-twice`

```text
…: `…` on `…` is declared by both … and …; an app binds one
```

### `module-name-data-only`

```text
`…` of `…` is called from data code alone: its answer would become a mutation's value in `state`; call it in `app.ts`, and send what the server answers
```

### `module-name-global`

```text
…nothing in scope declares `…`, so this reads the global `…` of the window or worker…. Declare or import the `…` you mean, or write `globalThis.…` for the global
```

### `module-name-undeclared`

```text
nothing in scope declares `…`, and a browser has no global `…`, so this throws a ReferenceError when it runs…. Declare or import it, or write `globalThis.…` if another script defines it
```

### `quick-actions-root`

```text
a quick action opens its url at the navigation root, and the root component's outermost node has no `navigate=` (`contract vocab navigation-stack`)
```

### `search-index-root`

```text
a search result opens its entry's url at the navigation root, and the root component's outermost node has no `navigate=` (`contract vocab navigation-stack`)
```

### `strings-base`

```text
`strings.base` is a BCP 47 locale, as in "en" or "pt-BR"
```

### `strings-base-missing`

```text
…: add `strings/….json`
…: add `strings/….json`, or make `…` the base with `"strings": { "base": "…" }` in app.json
…: add `strings/….json`, or make one of … the base, as in `"strings": { "base": "…" }` in app.json
```

### `strings-locale`

```text
`…` is not a BCP 47 locale; name a table as in `en.json` or `pt-BR.json`
a second table for `…`
```

### `strings-message`

Read the full message for this ID in the compiler output for your program.

### `strings-placeholder`

```text
"…" chooses its text by `$…`, and ….json by `$…`
"…" has `{…}`, which its ….json text does not
```

### `strings-table`

```text
rename …: it cannot begin with a message that has arms, and then U+001F
```

### `strings-unknown-key`

```text
"…" is not in ….json
```

### `strings-unreadable`

Read the full message for this ID in the compiler output for your program.

## Hosts and targets

### `android-svg-image`

```text
Android cannot load `…` as an image. Use an inline `svg` or a PNG asset.
```

### `character-range-target`

```text
`…` does not report the character under the pointer. Omit `characterRange` or target web, macOS or iOS.
```

### `event-field-target`

```text
On `ios` only `hover` sends `…`. … Or target ….
On `linux` a `contextmenu` action gets no `PointerEvent`. Omit `…` there and bind what the action needs, as in `contextmenu=open("title")`.
On `…` a native … does not say what pressed it. Omit `…` here or use an ordinary button in the page.
`…` does not send `…`. … Or target ….
```

### `event-stream-target`

```text
This target does not read event_streams. Remove the declaration and read a separate source that answers once.
```

### `focus-visible`

Read the full message for this ID in the compiler output for your program.

### `focus-within-target`

```text
`…` does not say whether the other element of a focus move is inside the listener. Comparing whole events also reads `FocusEvent.within`. Omit `within` or target web, iOS, macOS, Android or Linux.
```

### `ios-driving`

Read the full message for this ID in the compiler output for your program.

### `ios-image-data-url`

```text
iOS cannot load this image data URL. For SVG, bind `d` and `fill` on a `path` inside an inline `svg`. For raster images, use a PNG asset.
```

### `mouse-detail-target`

```text
On `…` a native … supplies no pointer count for `press`. Omit `MouseEvent.detail` here or use an ordinary button in the page.
`…` cannot distinguish clicks from keyboard or assistive presses. Omit `MouseEvent.detail` or use a web or native window target.
```

### `mouse-offset-target`

```text
On `…` a native … supplies no press point. Omit `…` here or use an ordinary button in the page.
`…` cannot locate a press within its element. Omit `…` or use a web or native window target.
```

### `ndjson-post-target`

```text
Build ndjson_posts with the Windows local-stream host. This target accepts only single replies to POST.
```

### `orientationlock-in-top-layer`

```contract
component App:
  view:
    column:
      dialog id="d":
        column orientationlock="landscape"
```

```text
5:16 [orientationlock-in-top-layer] `orientationlock` inside a `dialog` or popover holds nothing on any host: whether the box is open is the host's state, not the tree's. A dialog over a locked screen leaves its lock as it is; put the lock on the screen's content
```

### `orientationlock-outside-manifest`

```text
`orientationlock="…"` shares no orientation with the manifest's `"orientation": "…"`, and a lock narrows the manifest, never widens it (iOS refuses a screen outside the app's Info.plist). Widen the manifest's `orientation` (to `"any"`) and lock the screens that need … with `orientationlock="…"`
```

### `page-platform-target`

```text
This plan is for another platform. Rebuild it for ….
```

### `permission-target`

```text
`…` does not answer `requestPermission("accelerometer", …)`, which a browser needs before a game can take a shake. Call it only where the `platform` field of `exactPage()` is `"web"`.
```

### `screenshot-target`

```text
`…` cannot compare screenshot regions. Mark this test `on web` and run `exact test web`, or `on windows` and run `exact test windows`.
```

### `share-file-target`

```text
`…` cannot share files yet. Share them only where the `canShareFiles` field of `exactPage()` is true. It is false here, even with `fs.read`. Share text with `text=` or a picture with `files=["#id"]`.
`…` needs an app file under `app:/data`, `app:/cache` or `app:/tmp` with a matching `fs.read` grant in app.json. Add a line such as `fs.read app:/data` to `grants`, or share the contents with `text=`.
```

### `share-outcome-target`

```text
`…` cannot answer `send … = share(…)` yet. iOS, macOS and the web report the outcome. ….
```

### `share-preview-target`

```text
`…` cannot show another picture in the share sheet. Remove `preview=`, or call this `share` only where the `platform` field of `exactPage()` is `"ios"` or `"macos"`.
```

### `style-undrawn`

```text
`…` is not drawn on …: …. The node draws there as if it were unset (…). `contract vocab …` says what each host does
```

### `surface-color-target`

```text
`…=color("…")` names a token that follows a mode or a dial, which a surface does not get yet. Name a token with one value, or with one for each scheme
`…=color(…)` passes a colour to a surface, which … does not do yet. The web, Android, iOS, macOS and Linux do. For …, keep the colours in the surface and pass a number or a boolean that says which to draw
```

### `surface-declaration-stale`

```text
.shells/surfaces.json is older than this file: it names the arguments of the game's last GPU build; a web or native build rewrites it
```

### `target-account-unsupported`

```text
app.json auth.kind `password` is not yet supported on `…`. It signs in on iOS, macOS and Linux. Here, sign in through the browser with `oauth2-pkce` where the target supports it
```

### `target-secret-header`

```text
Android cannot fill `…` here. Remove the header or use exactAccount() and one Authorization header with `Bearer {secret:…}` on an HTTP source without streaming. Set auth.secret to that name and auth.resource to an HTTPS URL on the source's origin. Use an ASCII DNS name (Punycode for international names) or a canonical IP address on both.
The `…` host cannot fill the kept secret `…` for this app. Remove the header or use an account-capable host with `partition account keep-sealed` and `auth` in app.json.
The web host cannot fill this app's source secret header with the kept secret `…`. Remove the header and use an `auth.web` cookie session with a same-origin backend that adds it.
```

### `unbounded-render-rows`

```text
The compiler cannot bound the instances of … from this input (…).
The upper bound for instances of … exceeds the compiler's counting range.
```

### `warn-open-window-activation`

```text
`openWindow(...)` is called from … (`…`)…, outside direct user activation; browsers block popups opened asynchronously
```

### `web-plan-account-answers`

```text
saved entry `…` carries baked answers from an account-scoped source; rebuild the bake without account answers
```

## Design files

### `forma-axes`

```text
a design has at most … axes; this one has …
…: … axes in `themes`: at most …
```

### `forma-axis-host`

```text
`…` is the host's trait, not an app axis: a token varies by it through `light-dark()` or a role
```

### `forma-base-expression`

```text
`…` is `…`, the shadow `…` on …, which no host draws: …
`…` is `…`, whose lengths don't fold on …: …
`…` is a base length, each platform's own: a length or a shadow's length names it (`card.pad = …`, `calc(… * 2)`, `0 … 4px black`), but no other value can, unless the design sets it
```

### `forma-base-kind`

```text
`…` is a base length (the scale's `…`): an app sets it to a length (`… = 12px`), not a …
`…` is a base length (the scale's): an app sets it as a length token, not an icon
```

### `forma-block`

```text
`…` stands alone on its line
`…`: a block is `axes`, `dials`, `theme`, `icons`, `exports`, `params` or `component`
a second `…` block: a design has one of each
```

### `forma-component`

Read the full message for this ID in the compiler output for your program.

### `forma-contract-edit`

Read the full message for this ID in the compiler output for your program.

### `forma-contrast`

```text
`AccentColor` is …:1 as a link's text on the page in …: below …:1, WCAG's ratio for text; the web and iOS draw a link in the accent, so … its … side or give the link a `color` (the first at line …)
`AccentColor` is …:1 under a prominent button's white label in …: below …:1, a control label's ratio; UIKit keeps the label white on any tint, so leave the accent unsaid (the platform's blue) or deepen its … side (the first at line …)
`…` on `…` is …:1 in… ……: below …:1, WCAG's ratio for text……
```

### `forma-cycle`

```text
a cycle: …
```

### `forma-dial`

```text
`…` is the host's; a dial is a colour the design sets
`…`: a dial's value is a literal
`…`: a … dial's value is …
```

### `forma-dial-inert`

```text
`…` moves no token; every dial moves at least one
```

### `forma-dial-range`

```text
`in …..…`: a range is two …s, low first
`…` is outside `…`'s range; a value out of range is refused, not clamped
a colour dial has no range
a … dial has a closed range: `in low..high`
```

### `forma-dial-runtime`

```text
`in …..…` does not end on a step of `…`, which changes while the app runs: from …, each step adds …
`step=…`: the step of `…`, which changes while the app runs, is a number above 0
`…` changes while the app runs, and this value is fixed at build. Read it in a component and pass it on
`…` changes while the app runs, so its line needs a range and a step: `…: number = … in … step=… runtime`
`…` has `persist` without `runtime`: only a dial that changes while the app runs has a value to keep
`…` has … values: a dial that changes while the app runs has at most …, so that the check looks at each; use a larger step
`…` is a …: only a `number` dial can change while the app runs
`…` is fixed at build. Add `runtime` to its line to change it while the app runs
`…` is not a run-time dial of the design. It has …
`…` mixes `…` in with `color-mix()`, in a form that the hosts do not compute. Mix two colours that are each fixed or `oklch(L C …)`, with a share above 0%
`…` reads `…` and `…`. A token, and a token with its `pair`, can follow one run-time dial
`…` reads `…`, which changes while the app runs. Only a colour can follow it
`…` replaces a colour role and cannot follow `…` yet. Give the colour a name of its own, such as `accent.fill`
`…` uses `…` in a form that the hosts do not compute. Write `oklch(L C …)`, with `calc(c0 + c1 * pow(max(0, cos((… - peak) * 1deg)), n))` for a chroma that depends on it
`…`'s default `…` is not on a step: from …, each step adds …
```

### `forma-dial-target`

```text
`…` changes while the app runs, which … does not show yet. Remove `runtime` and `setDial`
```

### `forma-duplicate`

```text
`…` is a dial's name
`…` is declared twice
`…` is declared twice (line …)
`…` lists `…` twice
a second axis `…`
a second dial `…`
```

### `forma-edit`

```text
`…` is no file of this design
… `…` still uses `when …`
```

### `forma-export`

```text
`…` has no colour in `…`
`…` has no value DTCG writes in `…`
`…` has … of the design's … tokens
`…` in `…` would not read back as `…`
```

### `forma-export-import`

```text
pull first: the baseline's axes or contexts are not the design's
the baseline is no Forma export
the baseline: …
the design's export: …
```

### `forma-fmt`

```text
forma fmt would break this design here (…): leave it as it is and report it
```

### `forma-header`

```text
`forma …`: the design's name is an identifier
a design starts `forma <name>`
```

### `forma-icon-axis`

```text
`…`: an icon has one source per platform, so no `when` (vary the row's symbol instead)
```

### `forma-icon-duplicate`

```text
`…` and `…` have identical icon sources: alias one to the other (`… = …`)
```

### `forma-icon-missing`

```text
… has no source for …
… has no source for …. … or supply `svg "icons/….svg"` with `assets/icons/….svg` drawn as ……
… has no source for …: a watch draws an icon only as an SF Symbol (an `sf` source)
```

### `forma-icon-name`

```text
`…`: an icon's name is dotted (`icon.…`), so no dial, role or CSS word is spelled as one
```

### `forma-icon-svg`

```text
`…`: … is no one-colour shape (…), and the app ships …, which draws an icon only as …… (the web, Linux, iOS, macOS and tvOS also draw non-template SVG files). To fix it, …; or start from an SVG already in that form (Material Symbols' are)…
```

### `forma-import-axis`

```text
a mode `…` is the host's trait, not an app axis: name it otherwise in the source
the design's axis `…` defaults to `…`, the source's to `…`
the design's axis `…` is `under scheme=dark`, which the source's modes are not
the import's axes would leave the design unfolded: …
… is written …: name them apart in the source
```

### `forma-import-count`

```text
the source has … values but … were mapped and … reported: an importer drops nothing
```

### `forma-import-source`

```text
a prefix is at most 128 characters
a prefix is at most … characters
the resolved theme has no `dark` object
the resolved theme has no `light` object
the resolved theme has no `…` object
```

### `forma-import-tuples`

```text
the proposed axes would take the design past … tuples
the theme axis would be … (… values), taking the design to … tuples; a design has at most …
```

### `forma-indent`

```text
a block's lines are indented under its name
a deeper line is a `when` under the token above it
indent with spaces, as Contract does
this block's lines share one indent
this block's tokens share one indent
```

### `forma-inherited-axis`

```text
`…="…"`: `…` varies by an app axis, and `…` is inherited: only a colour is chosen again at a mode boundary, so an inherited row names a token with one value
`…="…"`: `…` varies by an app axis, and its rows are inherited by this node's children, which a mode boundary would not choose again: write it on the text, not its container (a pin would not reach inherited type)
```

### `forma-kind`

```contract
component App:
  view:
    column opacity="space.md":
      text "a"
```

```text
3:20 [forma-kind] `opacity="space.md"`: `space.md` is a length token, and `opacity` takes a number
```

### `forma-length-size`

```text
this length over base names expands to more than … terms: the tokens it names name others more than once
```

### `forma-mode`

```contract
component App:
  state v: string = "end"
  action go:
    setMode("density", v)
  view:
    button("Go", press=go)
```

```text
4:5 [forma-mode] `setMode`: this app's design declares no axes, so `density` is none
```

### `forma-motion-axis`

```text
a duration or an easing is written into its `transition` or `animation` at build, so it has one value: no `when` (vary the row instead)
```

### `forma-motion-name`

```contract
theme:
  fast="150ms"

component App:
  view:
    text "a" transition="opacity fast"
```

```text
2:3 [forma-motion-name] `fast`: a duration's or an easing's name is dotted (`duration.fast`), so a `transition` or `animation` reads it as the token wherever it stands, never as a property, a keyframes name or a keyword
```

### `forma-name-reserved`

```text
`…` is a CSS word; name the dial otherwise
`…` is a CSS word; name the token otherwise
```

### `forma-package-block`

```text
`…` in the package `…`'s design is …
the package `…`'s design: an app reads at most … package designs of at most … lines each
```

### `forma-package-name`

```text
`…`: a package's … is named under its package (`….…`)…
the package `…`'s design is `forma …`; a package's design is named for its package: `forma …`
the packages `…` and `…` both ship a design under `….`: a package's tokens are named by the last part of its name, and no app line can tell these apart
```

### `forma-package-unknown`

```text
`…` in the design's `params` block names no param of the library: its names are its API, so a renamed or removed one fails the build
```

### `forma-pair`

```text
`pair=…` names a …: `pair=` names the colour `…` is drawn on
`pair=…` names no colour token or role of this design: `pair=` names what `…` is drawn on
`…` has an empty `pair=` name: `pair=` names what it is drawn on, `pair=surface.page` or several, comma-separated
`…` is a …: `pair=` says what a colour is drawn on
`…` says it is drawn on itself: `pair=` names what it is drawn on, another token or a role
```

### `forma-param-ambiguous`

```text
`…`: more than one component is called `…` (…): name the param in full
```

### `forma-param-collision`

```text
`…` and `…` would give their params one token name below the IR: rename either file
```

### `forma-param-control`

```contract
component App:
  params:
    fill: color = "#ffffff" control = "slider"
  view:
    text "x" color="param.fill"
```

```text
3:5 [forma-param-control] param `app.contract#App.fill`: a color takes `control=` color, token, select, none, not `slider`
```

### `forma-param-kind`

```contract
component App:
  params:
    a: colour = "#fff"
  view:
    column background-color="param.a":
      text "x"
```

```text
3:5 [forma-param-kind] param `app.contract#App.a`: `colour` is no kind (color, length, number, type, family, box-shadow, text-shadow, duration, easing, icon)
```

### `forma-param-name`

```text
`…`: a token named `param.…` is a component's param, which its component's `params` section declares; name this token otherwise
```

### `forma-param-options`

```contract
component App:
  params:
    a: length = "4px" control = "select" options = "radius.md|accent.fill"
  view:
    column padding="param.a":
      text "x"
```

```text
3:17 [forma-param-options] param `app.contract#App.a`: option `radius.md` is no token of the design
```

### `forma-param-priority`

```contract
component App:
  params:
    a: length = "4px" priority = 4
  view:
    column padding="param.a":
      text "x"
```

```text
3:5 [forma-param-priority] param `app.contract#App.a`: `priority` is 1 (surfaced first), 2 or 3 (behind "more")
```

### `forma-param-range`

```contract
component App:
  params:
    a: number = "5" range = "0..1"
  view:
    column opacity="param.a":
      text "x"
```

```text
3:17 [forma-param-range] param `app.contract#App.a` is 5 in a tuple, outside its range 0..1
```

### `forma-param-scope`

```contract
component App:
  params:
    fill: color = "#ffffff"
  state c = "param.fill"
  view:
    column background-color="param.fill":
      text c
```

```text
4:13 [forma-param-scope] `param.fill` in the value of `c`: a param is named in its own component's rows; a state's or derive's value is data, read at run time: name the param in the row that draws it
```

### `forma-param-short-library`

```text
`…` names a library component's param by its short name: write it in full, `…`
`…` names no param, and `…` is a library component: a library's params are named in full (`<package>/<file>#….<param>`), so a renamed or removed one fails the build
```

### `forma-param-step`

```contract
component App:
  params:
    a: length = "4px" step = 0
  view:
    column padding="param.a":
      text "x"
```

```text
3:5 [forma-param-step] param `app.contract#App.a`: `step` is a positive number
```

### `forma-param-twice`

```text
`…`: the design's `params` block already gives `…` a value; one line a param (its `when` lines under it)
```

### `forma-param-unknown`

```contract
component App:
  params:
    a: length = "4px"
  view:
    column padding="param.b":
      text "x"
```

```text
5:20 [forma-param-unknown] `param.b`: `App` declares no param `b` (its params: a)
```

### `forma-param-unused`

```contract
component App:
  params:
    lonely: length = "4px"
  view:
    column:
      text "x"
```

```text
3:5 [forma-param-unused] param `app.contract#App.lonely` is read by no row of `App`, directly or through another of its params: read it in a row or a state part's row (`param.lonely`), or remove it
```

### `forma-range-unit`

```contract
component App:
  params:
    a: length = "1rem" range = "0..40"
  view:
    column padding="param.a":
      text "x"
```

```text
3:17 [forma-range-unit] param `app.contract#App.a` is `1rem`: a ranged length is px, so its range is checked at build; a `rem`, `em` or text style is not
```

### `forma-reference-depth`

```text
a chain of tokens naming one another, with the functions their values nest, is at most … deep
```

### `forma-residual`

```text
`light-dark()` with the host value `…` as a side is not supported yet
`…` over the host value `…` does not fold at build, and no device evaluates it yet
```

### `forma-resolve-batch`

```text
forma-resolve-batch: one resolve answers at most … MiB; ask for fewer tokens at once
forma-resolve-batch: one resolve names at most … tokens, not …
```

### `forma-role-axis`

```text
`…` overrides a role and varies by an app axis: a role has one value, which the hosts' own surfaces read; vary a token the rows name instead
```

### `forma-scheme-fixed`

```text
`scheme=…`: the one mark is `scheme=fixed`, a token one colour in every scheme
`…` is a …: `scheme=fixed` marks a colour
`…` is marked `scheme=fixed` but its value differs between light and dark: drop the mark, or give it one colour
`…` says `scheme=` more than once: write `scheme=fixed` once
```

### `forma-syntax`

```text
`color-mix([in <space>,] <colour> [<percentage>], …)`
`contrast-color()` takes one colour
`light-dark()` takes two colours
`…` is empty
`…` is not a `color()` space
`…` is not a calculation
`…` is not a kind
`…` takes a colour here
`…` twice in one `when`
`…`: `calc()` takes one expression
`…`: `clamp()` takes three values
`…`: `color(from X <space> …)`
`…`: `from` takes a colour
`…`: a relative colour has no commas
`…`: an export is a token's name
`…`: an operand is missing
`…`: percentages are 0–100%
`…`: two operands need an operator between them
`…`: … takes at least one colour
`…`: …, each platform once; an iOS or macOS name is a documented UIColor/NSColor class colour (`systemTealColor`) or `named:<asset>`
a missing component (`none`) is not folded yet; write its value
```

### `forma-tuples`

```text
the axes … make … tuples; a design has at most …
```

### `forma-two-sources`

```text
this app has a design (`app.forma`) and an inline `theme`: an app has one or the other; move the entries into `app.forma`'s `theme` block
```

### `forma-type-fixed`

```text
`…`'s size is px, so it does not follow the person's text size (Dynamic Type, the browser's setting): a text style or `rem` does
```

### `forma-type-longhands`

```text
`…` writes other longhands than another value `…` may be (`…`): a type token's tuples, and the tokens one row chooses between, write the same longhands, since which rows a token writes is lowered
```

### `forma-under-kind`

```text
only a colour may vary by an axis `under scheme=dark`: the kernel picks a length's slice without knowing the scheme
```

### `forma-under-light`

```text
the light side `…` is not the default's `…`: an axis `under scheme=dark` varies the dark side only
```

### `forma-under-role`

```text
`…` has no light side to keep under an axis `under scheme=dark`, and a `light-dark()` with a role as a side is not supported yet: write the light and dark colours
```

### `forma-unknown-axis`

```text
`…` is no declared axis
`…` is not a value of `…`
```

### `forma-unknown-role`

```text
`…` names no role
```

### `forma-unknown-token`

```contract
component App:
  view:
    text "a" color="var(--ink, #111)"
```

```text
3:20 [forma-unknown-token] `color="var(--ink, #111)"`: `--ink` is no token of this app's design; this app has no design. Declare the token in `app.forma` or run `contract forma import css <stylesheet>`; the fallback is not used for a name the design lacks, so a misspelt name never ships it
```

### `forma-unreachable`

Read the full message for this ID in the compiler output for your program.

### `forma-unreadable`

```text
the app's design `…`: …
the package `…`'s design `…` is outside the package
the package `…`'s design `…`: …
```

### `forma-value-depth`

```text
a value nests at most … functions deep
…; this one nests …
```

### `forma-value-size`

```text
a value is at most … bytes
a value is at most … bytes; this one is …
… is at most … bytes; this one is …
```

### `forma-var`

```text
a token is named bare (`space.row`), not through `var()`
a token is named bare (`surface.card`), not through `var()`
```

### `forma-var-fallback`

```text
`…`: `…` is a token of the design, so the fallback is never used and is ignored (Exact never leaves a token undefined): write `var(--…)`…
```

### `forma-when-ambiguous`

```text
this `when` and the one on line … both hold and name as many axes
```

### `forma-whens`

```text
a token or param has at most … `when` lines; this one has …
```

## Data and sources

### `call-argument-twice`

```text
`…` is given twice
```

### `data-const-expr`

```contract
fn make() -> number = 42
data BAD: number = make()

component App:
  view:
    text `${BAD}`
```

```text
2:20 [data-const-expr] `data BAD` at `/`: expected a constant `number` literal
```

### `data-duplicate-key`

```text
`…` at `…`: duplicate JSON object key `…`
`…` at `…`: duplicate field `…` on `shape …`
```

### `data-enum-value`

```text
`…` at `…`: invalid enum value "…"; expected one of …
```

### `data-enum-variant`

```text
`…` at `…`: `…` has no variant `…`; declared variants: …
`…` at `…`: expected tagged enum `…` object or unit variant string, got …
`…` at `…`: tagged enum `…` object must contain string field `"$"` naming the variant
`…` at `…`: variant `….…` carries … field(s) and must be a JSON object `{ "$": "…", ... }`
```

### `data-file-too-large`

```text
`data … from "…"` exceeds the 16 MiB (… bytes) static data file limit
`data … from "…"` exceeds the active workspace read limit (… bytes)
`data …` from `…` exceeds the maximum string length (… bytes)
```

### `data-invalid-json`

```text
`…` at `…`: invalid JSON number `…`
`…`: invalid Unicode escape in JSON string
`…`: invalid Unicode scalar in JSON string
`…`: invalid `\uXXXX` hex escape `…`
expected `,` or `]` in JSON array
expected `,` or `}` in JSON object
expected `:` after JSON object key
expected digit after decimal point in JSON number
expected digit in JSON number exponent
expected quoted object key in JSON
incomplete `\uXXXX` escape in JSON string
invalid JSON literal
invalid JSON number
invalid UTF-16 low surrogate in JSON string
invalid escape sequence in JSON string
leading zero in JSON number
unescaped control character in JSON string
unexpected character `…` in JSON
unexpected end of JSON input
unexpected trailing characters after JSON value
unpaired UTF-16 high surrogate in JSON string
unpaired UTF-16 low surrogate in JSON string
unterminated JSON string
unterminated escape in JSON string
```

### `data-invalid-utf8`

```text
`data … from "…"` is not valid UTF-8: …
```

### `data-invalid-value`

```text
`…`: failed to decode `data …`: …
```

### `data-list-maximum`

```text
`…` at `…`: array has … items, exceeding maximum `…`
`…` at `…`: list has … items, exceeding maximum `…`
```

### `data-missing-field`

```text
`…` at `…`: missing required field `…` (`…`) on `shape …`
`…` at `…`: missing required field `…` (`…`) on `….…`
```

### `data-nested-option`

```text
`data …` declares nested option `…`, which is not permitted in static data
`…` at `…`: nested option `…` is not permitted
```

### `data-path-invalid`

```text
`data … from "…"` requires a relative path beginning with `./` or `../` using `/` separators
```

### `data-path-outside-root`

```text
`data … from "…"` is not permitted in a built-in module
`data … from "…"` leaves the active workspace policy root
`data … from "…"` leaves …
```

### `data-refinement-violated`

```text
`…` at `…`: empty list violates `where !isEmpty`
`…` at `…`: empty string violates `where !isEmpty`
`…` at `…`: value … violates `where …..…`
```

### `data-text-type`

```text
`data …` from `…` is a text/Markdown file and must have type `string`, not `…`
```

### `data-too-deep`

```text
`…` at `…`: JSON nesting exceeds maximum depth (…)
```

### `data-too-large`

```text
`…` at `…`: static data exceeds the maximum node count (…)
`…` at `…`: string exceeds maximum length (… bytes)
```

### `data-type-mismatch`

```text
`…` at `…`: `data …` has type `…`, expected `…`
`…` at `…`: expected `…`, found `…`
`…` at `…`: expected …, got …
`…` at `…`: number `…` overflows IEEE-754 finite range
`…` at `…`: number must be finite
```

### `data-unknown-field`

```text
`…` at `…`: unknown field `…` on `shape …`
`…` at `…`: unknown field `…` on `….…`
```

### `data-unreadable`

```text
`data … from "…"`: …
```

### `data-unresolved-path`

```text
`data … from "…"` has no loaded file contents: compile by file path (`compile_path`)
`data … from "…"` needs this file's own path to resolve: compile it with `contract build <file>` (`compile_path`)
```

### `data-unsupported-format`

```text
`data … from "…"` has an unsupported file extension; only `.json`, `.md`, and `.txt` are supported
`data … from "…"` resolves to a file with a different format category
`data … from "…"` resolves to an unsupported file extension; only `.json`, `.md`, and `.txt` are supported
```

### `data-unsupported-type`

```text
`…` at `…`: type `…` cannot be loaded from static data
`…` at `…`: type `…` is not supported in inline `data` constants
`…` at `…`: unknown enum `…`
`…` at `…`: unknown shape `…`
```

### `source-declared-taken`

```text
`…` is … source; a declared source takes a name of its own
```

### `source-image-target`

```text
`…` cannot show the picture that `…` answers. The web, iOS, macOS, Android, Linux and Windows take `-> Image`.
```

### `source-line`

```contract
type S = {
  n: number,
}
source s(x: number) -> S:
  method "GET"
component App:
  resource r = s(1) as shape S
  view:
    text `${r.n}`
```

```text
4:1 [source-line] `source s` needs a `url` line
```

### `source-live-use`

Read the full message for this ID in the compiler output for your program.

### `source-remote-https`

```text
`source … as remote X3RS` requires an `https://` origin (or literal loopback in dev/test), got `…`
```

## Widgets, watch and terminal

### `snapshot-activity-size`

```text
activity … preview: …
```

### `snapshot-app`

Read the full message for this ID in the compiler output for your program.

### `snapshot-border`

```text
`…`: use one border for all four sides, with one width, one colour and a solid, dashed, dotted or none style
```

### `snapshot-class`

Read the full message for this ID in the compiler output for your program.

### `snapshot-clock`

```text
a snapshot cannot read the clock; pass an instant from refresh to `time datetime=departure.at` or `progress` over an interval
```

### `snapshot-color`

```text
`…` on `…`: `…` follows a dial that changes while the app runs. Use an sRGB colour or a system colour role in a snapshot.
`…`: use an sRGB colour, a system colour role or a named colour asset
```

### `snapshot-configuration`

```text
`…` is declared with another shape in `…`; every component reads the configuration through one shape
`…` needs its shape: `inject` with `…: <shape>`, one field per configuration parameter
`…` takes a shape declared with one field per configuration parameter: …
`…`: `…` has no field `…`; its fields must be the configuration's parameters: …
`…`: `…` must have exactly the configuration's parameters as fields: …
`…`: declare `….…` as `string?`: the `id` of the row that the person chose, or `none`
`…`: declare `….…` as `string` or `enum<…>`, the parameter's values
entry …: `…` reads a configuration the widget does not declare; add `configuration` to its app.json entry or remove the inject
entry …: a Live Activity has no configuration; remove the `…` inject
entry …: its `configuration` is read by no component; inject `…: <shape>` in `…` (or one it uses) or remove the configuration
```

### `snapshot-effect`

```text
a snapshot render is read-only; move mutations, sequences and persisted writes into the refresh function
```

### `snapshot-entry`

```text
activity …: declare component `…` in app.contract
entry … preview: …
entry …: `…` props must match every field and type of `…`; edit the component props or manifest shape
entry …: declare props shape `…` in app.contract
entry …: …; name its component in app.contract
invalid configuration: …
invalid refresh signature: …
invalid snapshot plan: …
```

### `snapshot-family`

```text
widget …: `accessoryCorner` is a family of the watch; move it to `watchFamilies`
```

### `snapshot-gradient`

```text
`…`: use a nonrepeating linear-gradient or radial-gradient in srgb or srgb-linear, with strictly increasing stops; use one stop unit when their order depends on the box
```

### `snapshot-handler`

```text
`…` on `…`: a snapshot handler cannot navigate or take input; make it a `link href=…` (button and toggle intents are stage 2)
an activity runs no action of the app's page: use `link href=…` to open a page, or give the button a `name` and set `press` of the activity in app.json to an app source
give the button a literal `name`, an identifier that its app source receives
iOS runs no button in `…`: put it in `lockScreen` or in a region of `expanded`
set `press` of activity … in app.json to the app source that a press runs
```

### `snapshot-image-size`

```text
author both width and height on the raster image, so the snapshot can decode a bounded thumbnail
```

### `snapshot-inline`

```text
widget … accessoryInline at … × …: preview evaluation failed: …; emit exactly one `text` or `time` leaf plus at most one optional image, using `snapshot_viewport` to keep other families' layout
widget … accessoryInline at … × …: preview has … text/time leaves, … images and … other leaves; emit exactly one `text` or `time` leaf plus at most one optional image, using `snapshot_viewport` to keep other families' layout
widget … accessoryInline at … × …: …; emit exactly one `text` or `time` leaf plus at most one optional image, using `snapshot_viewport` to keep other families' layout
```

### `snapshot-inline-background`

```text
give the highlight its own box
```

### `snapshot-inline-link`

```text
make the link its own element
```

### `snapshot-inline-live-time`

```text
make the live time its own text, so the widget can reserve its width
```

### `snapshot-interactive`

```text
`…` on `…`: a snapshot has no live interaction or native hatch; remove this attribute and use a link to open the app
```

### `snapshot-links`

```text
keep at most one link when declaring a small or accessory family, or declare only medium, large and extra large families
```

### `snapshot-literal`

```text
`…`: write a literal, or `cond ? A : B` of literals, so the bake can check each value
```

### `snapshot-manifest`

```text
live activity …: …
widget …: on Android a `kind` has at most 100 letters
```

### `snapshot-native`

```text
`…` has no snapshot drawing; replace it with boxes, text, an image or a link
```

### `snapshot-object-fit`

```text
`…`: use object-fit: fill, contain, cover or scale-down; a widget draws a bounded thumbnail, never the image at its own scale
```

### `snapshot-overflow`

```text
write the same overflow on both axes: visible, hidden or clip
```

### `snapshot-placement`

```text
`slot` must be a string literal naming a placement
`slot` repeats; keep one placement attribute
`…` is not a placement view; use `view slot=…`
`…` on a placement: its position is the system's; remove it
declare each placement with `view slot="lockScreen"` (and `view slot="expanded"` with its four regions)
each activity slot needs one view root
expanded only groups regions; put layout attributes on each region's view
missing `slot`; name this view's placement
missing placement `…`; add its `view slot=…` to the activity component
placement `…` repeats; keep one view per slot
unknown placement `…`; use lockScreen, compactLeading, compactTrailing, minimal or expanded's leading, trailing, center and bottom
```

### `snapshot-prop`

```text
`…` on `…`: this prop requires a running host; remove it from the entry
```

### `snapshot-props-name`

```text
rename `…`; the snapshot reader reserves that binding for entry data
rename the `…` router; the snapshot reader reserves that binding for entry data
```

### `snapshot-radius`

```text
`…`: a corner takes one radius, not `h / v`; a percentage (border-radius="50%") makes an elliptical corner on a box that is not square
`…`: write a radius in px or %, without calc() or env()
```

### `snapshot-refresh`

```text
widget …: `refresh` names `…` of the root component; give it the type `{ date: number, props: … }[]`, with the date in Unix milliseconds
```

### `snapshot-request`

```text
`…` on `…`: render only supplied props; move this work into the refresh function and use an image
`…` requests data during render; move it into the refresh function and pass its answer as props
`…`: a snapshot declares no resource; write `inject` with `…: <shape>` and read the family's width and height from it
a snapshot image cannot fetch; the refresh must download it into the app group, then use an `app:/` path, a bundle-relative path, or a `symbol:` source
```

### `snapshot-row`

```text
`…`: remove color-scheme; the widget follows the system's colour scheme
`…`: remove this row from the entry; the snapshot driver cannot draw it
`…`: use display: none or a condition
`…`: use document order to set the paint order
```

### `snapshot-rows`

```text
intents.entities.…: `rows` names `…`; give the root component a `derive`, `state` or `resource` of that name with the type `{ id: string, title: string, description: string?, within: string? }[]`. `description` and `within` may be left out
```

### `snapshot-tag`

```text
`…` has no snapshot drawing; replace it with boxes, text, an image or a link
```

### `snapshot-text-align`

```text
`…`: use text-align: start, center or end
```

### `snapshot-text-overflow`

```text
`…`: use line-clamp instead of text-overflow: ellipsis
```

### `snapshot-timer`

```text
a snapshot has no timer or `every`; return dated entries from the refresh function and use `time` for ticking text
```

### `snapshot-undrawn`

```text
the iPhone widget does not draw `…`; …
the iPhone widget draws a `text` in one style; put the pieces beside each other in a `row`
```

### `snapshot-value`

```text
`…`: a snapshot cannot scroll or stick; write static, relative or absolute as literal choices
`…`: a snapshot cannot scroll; write visible, hidden or clip on both axes
a tap on the Android notification opens one `link` of `lockScreen`, and this one is inside an `if`, a `match` or a `for`: choose the address in one `link` outside of it, such as `path("order", id)` with string fields of the state
a tap on the Android notification opens the first `link` of `lockScreen`: write its `href` there as a path such as `/orders`, or as `path("order", id)` with string fields of the state
```

### `snapshot-viewport`

```text
`snapshot_viewport.…` needs …; declare `…: ……` and `type … = { …: number }`
`snapshot_viewport.…`: `….…` is `number` in the viewport fact; declare it `…: number`
`snapshot_viewport.…`: `…` has a field `…` the viewport fact does not supply; use only `…` and `…`
`…` is declared with another shape in `…`; every component reads the family's size through one shape
`…` needs a declared shape of the viewport's fields: declare `type … = { width: number, height: number }`
`…` needs its shape: `inject` with `…: <shape>` of `width` and `height`
`…` takes a shape of the viewport's fields (`width`, `height`, …), not `…`; declare `type … = { width: number, height: number }` and write `…: …`
`…`: `….…` is `…` in the viewport fact; declare it `…: …`
`…`: `…` has a field `…` the viewport fact does not supply; its fields are …
```

### `terminal-length`

```text
`…=…` on `…`: a terminal length is in cells — `Nch` (columns), `Nlh` (rows), a percentage, `auto` or 0; a number is pixels
```

### `terminal-refused`

```text
`…` cannot fit a corner to the box around it. Write the radius of that box less the distance between the two edges, such as `border-radius=16` in a card with `border-radius=24 padding=8`.
`…` cannot scale `font-size` with `-exact-scaled()`. Use `font-size=20` for a fixed size or `font-size="-exact-title2"` for the platform size.
`…` cannot shorten the middle of a line. Give the part that has to stay, such as a file name, a `text` of its own, or write `text-overflow="ellipsis"`.
`…` cannot show `progress start=… end=…`. Use `progress value=…` with a fraction from 0 to 1, or target iOS, macOS or Android.
`…` on `…`: a terminal entry cannot draw `…`…
```

### `terminal-tag`

```text
`…` in a terminal entry: …
```

### `watch-calc`

```text
`…` on `…`: the watch driver draws boxes at plain lengths; write points or a percentage, not calc() or env()
```

### `watch-class`

Read the full message for this ID in the compiler output for your program.

### `watch-component`

```text
app.json's watch.component is `…`, which is not the first component of …; make it the first, or name the first
```

### `watch-handler`

```text
`…` on `…`: the watch delivers press, input and the platform's Back; remove this handler from the watch entry
```

### `watch-hatch`

```text
`…` on `…`: the watch has no native hatch; remove it from the watch entry
```

### `watch-image`

```text
Use a literal system symbol on the watch, such as `image "symbol:heart.fill" alt="Heart" width=20 height=20`.
the watch draws an image from the app: an `app:/` path, a bundle-relative path, or a `symbol:` source
```

### `watch-manifest`

Read the full message for this ID in the compiler output for your program.

### `watch-prop`

```text
`…` on `…`: the watch driver cannot offer a drag; remove it from the watch entry
`…` on `…`: the watch driver does not draw this prop; remove it from the watch entry
```

### `watch-row`

```text
`…` on `…`: the watch driver cannot draw this row; remove it from the watch entry
```

### `watch-scroll-x`

```text
`…` on `…`: the watch scrolls vertically only; write overflow-y, or overflow-x="hidden"
```

### `watch-state`

```text
`…` on `…`: the watch draws no pressed, hovered or focus paint; remove this state from the watch entry
```

### `watch-surface`

```text
`…` on `…`: the watch has no GPU surface or media player; remove it from the watch entry
```

### `watch-sync`

Read the full message for this ID in the compiler output for your program.

### `watch-tabs`

```text
the watch shows one tab's routes; declare one `tab` in the watch entry's routes
```

### `watch-tag`

```text
`…` has no watch drawing; …
```

### `watch-unanswered`

```text
nothing answers `…` on the watch. Keep the value in a `state` and name it in `watch.sync` to send it from the iPhone.…
```

### `watch-undrawn`

```text
Give watch progress a value, such as `progress value=1 max=2`.
the watch app does not draw `…`; …
the watch app draws a button's label alone; give this `button` one `text`, alone or in an `if`
the watch app draws only the platform's button: …. Remove that, or put the layout on a `column` around the button; a label always has words
```

## Previews, assertions and tools

### `assert-action-effectful`

```contract
component App:
  action copy:
    copyText("hi")
  view:
    button("Copy", press=copy)
assert App():
  do copy
```

```text
7:3 [assert-action-effectful] action `App.copy` invokes host command `copyText` and cannot run in pure `assert`
```

### `assert-budget`

```text
`assert …` exceeded … action turns
compile-time assertion trapped during evaluation: …
```

### `assert-component-impure`

```contract
routes nav:
  home "/" Home

component App:
  view:
    with style(color=(top(nav).name == "home" ? "#111" : "#222")):
      text "hi"

component Home:
  view:
    text "home"

assert App():
  expect true
```

```text
13:1 [assert-component-impure] component `App` reads `routes` (`nav`) and is not pure for compile-time `assert`: test routed flows in `app.test.contract` instead
```

### `assert-eval`

```text
compile-time assertion trapped during evaluation: …
failed to boot `assert …` scenario: …
failed to decode compile-time assertion bytecode: …
failed to evaluate `expect` at turn …
failed to evaluate `expect` rhs at turn …
failed to evaluate argument … of `do …`
failed to … `assert …` scenario wrapper: …
lifted action `…` not found in scenario plan
```

### `assert-failed`

```contract
assert 2 + 2 === 5
component App:
  view:
    text("x")
```

```text
1:1 [assert-failed] compile-time assertion failed: expected `5`, got `4`
```

### `assert-state-failed`

```contract
component App:
  view:
    Counter(step=2)
component Counter:
  props:
    step: number
  state count: number = 0
  action inc:
    count = count + step
  view:
    button "Add" press=inc
assert Counter(step=2):
  do inc
  expect count === 99
```

```text
14:3 [assert-state-failed] turn 1 (do inc): expected `99`, got `2`; slots: count: 0 -> 2
```

### `fmt-slate-tree-change`

```text
Slate formatting would change the parsed program; source was not written
```

### `fmt-token-change`

```text
formatting would change a source token; source was not written
```

### `fmt-tree-change`

```text
formatting would change the parsed program; source was not written
```

### `lean-unexpanded`

Read the full message for this ID in the compiler output for your program.

### `preview-a11y-empty-label`

```text
… has no accessible label (no text, `aria-label`, or `a11y-merge=true` content)
```

### `preview-boot`

```text
preview failed to boot: …
```

### `preview-clock`

```text
failed to set deterministic preview clock: …
```

### `preview-invalid-option`

```text
Give setup once as `setup="words/threeWords"` for modules/words/previews/threeWords.swift.
Swift preview setup requires exact dev ios --preview on a Simulator or exact dev macos --preview. Remove setup to use sample props on this host.
preview option `height` must be a finite positive number
preview option `now` must be a finite epoch millisecond number
preview option `reduced-motion` must be a boolean (`true` or `false`)
preview option `scheme` must be `"light"` or `"dark"`
preview option `text-scale` must be a finite positive number
preview option `width` must be a finite positive number
```

### `preview-lint`

Read the full message for this ID in the compiler output for your program.

### `preview-name`

```text
More than one preview is named …. Give each a unique name.
No preview named …. …
```

### `preview-text-scale`

```text
failed to apply preview text-scale: …
```

### `preview-unknown-option`

```text
unknown preview option `…`: expected `width`, `height`, `scheme`, `text-scale`, `reduced-motion`, `setup`, or `now`
```

### `tool-action`

```text
`tool …` runs `…`, which is not an action of the root component; its actions: …
```

### `tool-command`

```text
`tool …` reaches `…`, which acts in the person's name, waits for them or reaches outside the app, and a caller is not the person: write the tool's own action without it
```

### `tool-condition-type`

```contract
enum Sort = Newest | Oldest
routes nav:
  home "/" Home
  note "/n/:id: uint" ?by: Sort = Newest Note
component App:
  state n = 1
  tool more writes "Adds one." = add
    fails when n
  action add:
component Note(id: number, by: string):
  view:
    text "note"
```

```text
7:3 [tool-condition-type] `fails when` of `tool more` is a condition, a bool; this is `number`
```

### `tool-duplicate`

```text
`tool …` is declared twice
```

### `tool-reads-command`

```text
`tool …` says it `reads`, and its action reaches `…`, which acts: say `writes`
```

### `tool-root`

```text
`tool …` is in component `…`: a tool names a root action, so only the root component declares one
```
