# Contract language reference

This is the formal reference for the language of a `.contract` file in Exact 3, called Contract Slate v1. The chapters give the grammar, the rules the compiler adds to it, and examples that compile:

- [Lexical rules](#lexical-rules): lines, comments, names and literals.
- [Declarations](#declarations): each form at the top level of a file.
- [Components and actions](#components-and-actions): props, state, requests, tasks, tools and statements.
- [Views](#views): elements, conditions and loops.
- [Expressions and types](#expressions-and-types): precedence, `match`, options, records and types.
- [Semantic restrictions](#semantic-restrictions): rules that the grammar does not show, and limits.
- [Built-in tags](#built-in-tags): tags, attributes, style parts and states.
- [Events](#events): what each event passes to its action, and its record.
- [Host commands](#host-commands): what an action can ask the host to do.

To learn the language, start with the [Contract guide](contract.md). Three other pages cover what this reference leaves out:

- [Standard functions](../../@main/contract/reference/docs/contract-grammar.md) lists each built-in function and method with its result.
- [Test and verify an app](testing.md) covers the steps of an `app.test.contract` file.
- [Compiler diagnostics](../../@main/contract/reference/DIAGNOSTICS.md) explains a refusal by its ID, such as `syntax-tab-indent`.

### Grammar notation

The grammar blocks use these marks:

| Mark | Meaning |
| --- | --- |
| `name = … ;` | Defines a part of the grammar. |
| `"text"` | Text that you type as shown. |
| `a \| b` | Either `a` or `b`. |
| `[ a ]` | `a` is optional. |
| `{ a }` | `a` repeats zero or more times. |
| `( a )` | Groups parts. |
| `block(a)` | An optional `:`, a new line, then one or more `a` lines indented under it. |

`NAME` is an identifier, `STRING` a quoted string, `NUMBER` a number and `NL` the end of a line. `INDENT` opens a level of indentation and `DEDENT` closes it.

`TAG` names an element and `LENGTH` is a length with its unit. A `literal` is a value written directly. A `value` can also be an expression. A `call` is a name followed by arguments in parentheses, as in `notes()` or `api.save(draft)`.

### Host support

A form can be valid Contract and still be refused by a host. A **Hosts** column in this reference says which hosts accept a form when you run `exact check <host>`, for the web, iOS, macOS, Android and Linux. "None yet" means that all five refuse it.

A host can accept an event or a control before it sends or draws it. [Interactions across hosts](interactions.md) and [Controls on each host](controls.md) list those cases.

## Lexical rules

A Contract file is UTF-8 text, with or without a byte order mark. Lines end in `\n` or `\r\n`.

### Lines and indentation

Indentation makes blocks. Use two spaces per level. Tabs are refused (`syntax-tab-indent`). When a line moves back out, it must line up with an enclosing block (`syntax-bad-dedent`).

```contract
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column(gap=8):
      text(`Count: ${count}`)
      button("Add one", press=add)
```

- A block header ends in `:`. The parser accepts a header without it, and `exact fmt --canonical` adds it.
- Braces never make a block (`syntax-legacy-brace-block`).
- Inside `( )` and `[ ]`, line breaks and indentation have no meaning, so an expression or a list of attributes can span lines.
- Outside them, a line that ends in `||`, `&&`, `??`, `+`, `-`, `*`, `/`, `==`, `!=`, `<=` or `>=` continues on the next line. Put a ternary that spans lines in parentheses.
- `;` can separate two items on one line.

### Comments

`//` starts a comment that runs to the end of the line. There is no block comment. A comment inside `${…}` is refused (`syntax-template-expr`).

`/-` removes the next item from the program and still parses it. It works before a declaration, a component member, a view node, a list item, a field, an enum case, a `match` case, a style row or an attribute in parentheses. It cannot stand before an operand (`syntax-slashdash-placement`).

```contract
component App:
  /- state unused = 2
  view:
    column:
      /- text("Not drawn")
      text("Drawn")
```

### Names

```text
NAME   = ( letter | "_" ) { letter | digit | "_" | "-" letter } ;
letter = "a" … "z" | "A" … "Z" ;
digit  = "0" … "9" ;
```

A hyphen belongs to a name only when a letter follows it. `max-size` is one name, and `max - size` is a subtraction.

These 16 words are reserved, so a state, an action or a parameter cannot use them:

`when`, `if`, `else`, `for`, `in`, `match`, `case`, `as`, `fn`, `and`, `or`, `not`, `true`, `false`, `none`, `some`

Other words, such as `state` and `view`, are keywords only where the grammar expects them. A record field, a named argument and an attribute can use any word.

### Literals

| Literal | Form | Rules |
| --- | --- | --- |
| Number | `12`, `12.5`, `1e3` | Starts with a digit. No leading zero (`syntax-bad-number`) and no leading dot. |
| Length, angle or time | `8px`, `50%`, `2s` | The unit touches the number, and the value is a string. Units: `px`, `ms`, `s`, `deg`, `rem`, `em`, `vh`, `vw`, `dvh`, `dvw`, `fr`, `ch`, `%`. Put any other unit in quotes (`syntax-unquoted-length`). |
| String | `"text"` | On one line. |
| Template | `` `Hello, ${name}` `` | On one line. Each `${…}` holds an expression whose type is a number, a string or a bool. |
| Bool | `true`, `false` | |
| Missing value | `none` | The empty case of an option. |
| List | `[1, 2, 3]` | A trailing comma is allowed. |
| Colour | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` | An attribute value. |

A string and the text of a template take these escapes: `\n`, `\t`, `\"`, `\\`, `` \` ``, `\$`, `\u2011` (four hex digits) and `\u{1F600}` (one to six). Any other escape is refused (`syntax-bad-escape`).

`%` after a number is a unit when it touches the number and no operand follows. Otherwise it is the remainder operator, as in `n % 2`.

## Declarations

A file is a list of declarations. An app's first `component` is its root, which is the screen that opens.

```text
file        = { declaration } ;
declaration = use | type | enum | fn | data
            | source | api | collection
            | style | keyframes | theme | font | sound | timeline
            | decoration | atom | color-profile
            | app | routes | component | assert | preview ;
```

Tests and properties (`test`, `always`, `after` and `never`) go in a [test file](testing.md) beside the app.

### use

```text
use      = "use" ( names | "{" names "}" ) "from" STRING NL ;
names    = use-name { "," use-name } [ "," ] ;
use-name = NAME [ "as" NAME ] ;
```

`use Card, Row as ListRow from "./parts.contract"` brings in declarations from another file. A relative path ends in `.contract`. The string can also name a package. A TypeScript or JSON file cannot be imported (`contract-no-imports`): call its exports as a [source](typescript.md), or read a JSON file with [`data`](#data).

### type and enum

```text
type    = "type" NAME "=" "{" member-field { "," member-field } [ "," ] "}" ;
member-field = NAME ":" type-expr [ where ] ;
enum    = "enum" NAME "=" ( cases | strings ) ;
cases   = [ "|" ] case { "|" case } ;
case    = NAME [ "(" member-field { "," member-field } ")" ] ;
strings = [ "|" ] [ "*" ] STRING { "|" [ "*" ] STRING } ;
where   = "where" ( [ "-" ] NUMBER ".." [ "-" ] NUMBER | "!isEmpty" ) ;
```

```contract
type Book = {
  title: string where !isEmpty,
  rating: number where 0..5,
}

enum Shelf = Unread | Reading(page: number) | Finished

enum Sort = *"title" | "rating"

component App:
  state book = Book(title="Dune", rating=4)
  state shelf = Shelf.Reading(12)
  state sort: Sort = "title"
  action rate:
    book = book with { rating: 5 }
  view:
    column(gap=8):
      text(`${book.title}: ${book.rating}`)
      text(match shelf { case Unread => "Not started", case Reading(p) => `Page ${p}`, case Finished => "Done" })
      text(`Sorted by ${sort}`)
      button("Rate it 5", press=rate)
```

- Build a record with its type's name and every field: `Book(title="Dune", rating=4)`. A missing field is refused (`type-record-missing`). Contract has no `{ … }` record literal.
- An enum's cases start with a capital letter and can carry fields. A string enum lists quoted strings instead, and `*` marks its default.
- After `=` you can also indent one member per line, each with an optional leading `|`. The old headers `shape Name:` and `enum Name:` are refused (`syntax-legacy-shape`, `syntax-legacy-enum`).

### fn

```text
fn      = "fn" NAME "(" [ params ] ")" "->" type-expr [ where ]
          ( "=" expr NL | block(fn-line) ) ;
params  = param { "," param } [ "," ] ;
param   = NAME ":" type-expr [ where ] ;
fn-line = "let" NAME "=" expr NL | expr NL | if-expr | match-block ;
if-expr = "if" expr block(fn-line)
          { "elif" expr block(fn-line) }
          "else" block(fn-line) ;
```

A `fn` can read its parameters, local bindings and file-level `data`. It cannot read component state. Its block ends with one result after any `let` bindings. Each branch of an `if` follows the same rule. A `fn` cannot call itself (`type-fn-recursive`).

```contract
fn grade(score: number) -> string:
  let rounded = floor(score)
  if rounded >= 90:
    "A"
  elif rounded >= 80:
    "B"
  else:
    "C"

component App:
  state score = 84.5
  view:
    text(grade(score))
```

### data

```text
data = "data" NAME ":" type-expr [ where ] ( "from" STRING | "=" literal ) NL ;
```

`data` holds a value fixed when the app compiles, and nothing can assign it (`type-assign-const`). `from "./file.json"` reads a `.json`, `.md` or `.txt` file. After `=`, write a literal such as `6` or `["a", "b"]`, not a calculation (`data-const-expr`). See [Data from a file at build time](contract.md#data-from-a-file-at-build-time).

### source and api

```text
source      = "source" NAME "(" [ params ] ")"
              ( "->" type-expr | "as" "remote" "X3RS" ) block(source-line) ;
api         = "api" NAME block( source-line | endpoint ) ;
endpoint    = "source" NAME "(" [ params ] ")" "->" type-expr block( verb-line | source-line ) ;
verb-line   = ( "get" | "post" | "patch" | "put" | "delete" ) STRING NL ;
source-line = ( "url" STRING
              | "origin" "serving"
              | "method" STRING
              | "header" STRING STRING
              | "body" "json"
              | "graphql" STRING
              | "pointer" STRING
              | "refusal" ( STRING | "none" )
              | "live"
              | "next" ( "link" | "from" STRING "query" STRING )
              | "max-pages" NUMBER ) NL ;
```

| Line | Meaning |
| --- | --- |
| `url "https://…/{id}"` | The address. `{id}` inserts the parameter `id`. An `api` can set a shared base URL, including `url "{env:NAME}"` for a declared build setting. |
| `origin serving` | Lets `url` be a path on the server that serves the app. |
| `method "POST"` | The HTTP method defaults to `GET` for requests without a body. |
| `header "Name" "value"` | A request header. `{id}` inserts a parameter, and `{secret:name}` a stored secret. |
| `body json` | Sends the parameters as one JSON object, without any that only a `header` line names. Set a method other than `GET`. |
| `graphql "query …"` | Sends a GraphQL operation by `POST` with the parameters as its variables. Omit `method` and `body`. |
| `pointer "/data"` | Reads the reply from this JSON Pointer. |
| `refusal "error"` | Checks `error` for a refusal code after `reason`. Use `refusal none` to clear the fallback set by an `api`. |
| `live` | [Keeps the answer up to date](contract.md#keep-a-resource-up-to-date) while a resource shows it. Exact asks again on its own. |
| `next link` | Follows the next link in a served collection's `GET` response. |
| `next from "/cursor" query "cursor"` | Reads the next cursor at the given JSON Pointer and sends it as a query parameter. Use a separate `pointer` for the items. |
| `max-pages 25` | Limits a source with `next` to 25 pages. The default is 50 and the range is 1 to 1,000. |

Only `header` can appear more than once in a source. [Resources and mutations](contract.md#resources-and-mutations) shows `source` and `api` in an app. The [server-driven UI demo](sdui.md) declares a source with `as remote X3RS`. On the web, [mount the screen with a script](server-driven-ui.md#draw-the-screen). The declaration alone does not fill a `remote-surface`.

### collection

```text
collection = "collection" NAME ":" NAME
             ( "key" key ( "origin" | "from" call ) [ block(clause) ]
             | ":" NL INDENT "key" NAME NL { clause } DEDENT ) ;
key        = NAME | "(" NAME "," NAME ")" ;
clause     = "order" ( "(" NAME [ "asc" | "desc" ] ")" | "served" ) NL
           | "partition" "account" "keep-sealed" NL
           | NAME "from" STRING NL ;
```

A collection is a set of records of one type, each found by its key. With `origin`, or with the indented form, the app creates the records. With `from source()`, a server does, and the collection must set an `order`.

- `partition account keep-sealed` keeps each signed-in account's records apart. Only an `origin` collection takes it.
- `title from "/meta/title"` reads a field from another place in the reply. Only a collection with `from` takes it.

An `origin` collection has one string key. A served collection can use a two-field key. An app declares at most one collection, and not every host accepts one. See [Keep records in a collection](data.md#keep-records-in-a-collection).

### style

```text
style      = "style" NAME block(style-line)
           | "style" NAME "=" NAME "with" block(style-line)
           | "style" NAME "(" params ")" block(row) ;
style-line = row | style-state | part | media ;
row        = NAME "=" value { NAME "=" value } NL ;
style-state = ":" ( "hover" | "active" | "focus-visible" | "disabled" | "checked" ) block(row) ;
part       = "::" NAME block(row) ;
media      = "@media" "(" ( "min-width" | "max-width" ) ":" LENGTH ")" block(row)
           | "@media" "(" "prefers-reduced-motion" ":" "reduce" ")" block(row)
           | "when" "env" "." "reducedMotion" block(row) ;
```

```contract
style Card:
  padding=12
  border-radius=8
  @media (min-width: 600px):
    padding=24

style Wide = Card with:
  padding=32

style Inset(amount: number):
  padding=amount

component App:
  state wide = false
  state amount = 4
  action toggle:
    wide = !wide
    amount = amount + 4
  view:
    column(gap=8):
      column(class=(wide ? Wide : Card)):
        text("A card")
      column(style=Inset(amount)):
        text("An inset")
      button("Change", press=toggle)
```

- Apply a style with `class=Card`, or choose among up to 16 with ternaries. `none` applies no style. An element's own attributes win over its class.
- `style Child = Base with:` copies `Base` and changes some rows.
- A style with parameters can compute its rows. Apply it with `style=Inset(amount)`.
- The rows in a plain style are literals.

[Style parts and states](#style-parts-and-states) lists the names that `::` and `:` accept and the hosts that draw them.

### keyframes

```text
keyframes = "keyframes" NAME block(stop) ;
stop      = ( "from" | "to" | NUMBER "%" ) { "," ( "from" | "to" | NUMBER "%" ) } row ;
```

Use one with the `animation` attribute, as in `animation="Fade 1s"`. The rows are literals.

### theme, font, sound and other resources

```text
theme         = "theme" block( NAME "=" STRING NL ) ;
font          = "font" STRING ( "=" STRING NL | block(face) ) ;
face          = NUMBER [ NUMBER ] [ "italic" ] "=" STRING NL ;
sound         = "sound" STRING NL ;
timeline      = "timeline" NAME NL ;
decoration    = "decoration" NAME row ;
atom          = "atom" NAME row [ INDENT { row | style-state } DEDENT ] ;
color-profile = "color-profile" "--" NAME row ;
```

- `theme` names colours for the app. [Name colours, lengths and modes](forma.md) covers `app.forma`, which does more.
- A `font` names a TTF or OTF file. A face starts with its weight, or the two ends of a variable font's weight range.
- `timeline` names a scroll timeline that an `animation-timeline` can follow.
- `decoration` [colours a range](#decorations) in a plain `textarea` on iOS.
- `atom` styles an inline token in Markdown text. It takes `prefix="@"` or `link="user:"`, which say which text or links become tokens. The web and Linux refuse text that uses one.

### decorations

In a standalone iOS app, a plain `textarea` needs both `value` and an `input` handler to use `decorations`. A `decoration` names the paint. Pass `decorations` the text you used to find the ranges and a list of spans. Here the handler saves each edit so the first mention grows as you type, up to the next space.

```contract
decoration mention color="light-dark(#d52052, #ff85ad)"
component App:
  state note = "hi @sam"
  derive atSign = note.indexOf("@")
  derive start = atSign < 0 ? note.length : atSign
  derive space = note.slice(start).indexOf(" ")
  derive end = space < 0 ? note.length : start + space
  action typed(value: string):
    note = value
  view:
    textarea value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name="mention", start=start, end=end)])
```

Offsets count UTF-16 code units from zero. The span includes `start` and stops before `end`. Exact truncates fractions, clips ranges to the text and skips empty spans and unknown names. If a span’s `start` or `end` expression yields infinity or `NaN`, the field shows the new text without decorations. If you calculate an offset in a separate `derive`, guard against division by zero. A non-finite result in a `derive` rejects the whole update.

Use `color` and `background-color` for the text and its background. For colours from a declared `color-profile`, supply an sRGB value or a `light-dark` pair instead. Later spans win for each colour they set. To use `background-color="currentcolor"`, set an explicit `color` on the same decoration. An `unset` colour leaves that part of the range unchanged, as do `color="inherit"` and `color="currentcolor"` for the text.

Use `text-decoration-line="underline"`, `"line-through"` or `"underline line-through"` to add lines. Overlapping lines combine. A span with `"none"` adds no line and leaves the others in place. Omit `text-shadow` or set it to `"none"`.

The paint leaves the text and typing style unchanged. While the keyboard marks text for composition, the field hides its decorations. They return when composition ends.

Other targets require you to omit `decorations`. A single-line `input` and a Markdown editor also require plain values without `decorations`.

### routes

```text
routes   = "routes" NAME [ field { field } ] block( route | redirect ) ;
route    = [ "tab" ] NAME STRING [ route-query ] [ "split" ] [ present ]
           ( NAME { field } | { field } [ NAME ] )
           [ block( route-query NL | field { field } NL | guard | route | redirect ) ]
         | "notfound" [ NAME ] { field } ;
present  = "modal" | "fullscreen" | "modal-on-compact" ;
route-query = "?" param-q { "&" param-q } ;
param-q  = NAME ":" type-expr [ "=" literal ] ;
field    = NAME "=" value ;
guard    = "when" expr "else" "redirect" NAME NL ;
redirect = "redirect" STRING "->" NAME [ "status" "=" NUMBER ] NL ;
```

```contract
routes nav:
  tab home "/" Home
  item "/item/:id: uint" Item:
    edit "/item/:id: uint/edit" modal detents="medium,large" Edit
  notfound render=build
  redirect "/old" -> home status=301

component App:
  view:
    main(width="100%", height="100%"):
      outlet

component Home:
  view:
    text("Home")

component Item(id: number):
  view:
    text(`Item ${id}`)

component Edit(id: number):
  view:
    text(`Edit ${id}`)
```

- `:id` in a path is a parameter, and the route's component takes it as a prop of the same name. It is a `string` unless you type it as `uint`, `int`, `bool` or an enum: `/item/:id: uint`.
- A `number` or `Id<Book, number>` prop requires a `uint` or `int` parameter. A `bool` prop requires a `bool` parameter. A `string` or `Id<Book>` prop takes the decoded text of any parameter, including an enum. Use `formatId(id)` to display either kind of ID. A route always passes a value, so the prop cannot be optional. A mismatch gives `route-param-type`.
- An indented route opens on top of the one above it. Repeat the parent's parameters with their types, as `edit` does.
- `search "/search" ?q: string = "" Search` declares a query parameter that supplies the `q` prop. Separate two with `&`. Give path and query parameters distinct names.
- The default must match the query parameter's type, even on a route without a component. For a non-string parameter, `""` can mean missing only when a `string` or `Id<Book>` prop reads that query.
- If no parameter has the same name, the outlet supplies `url` and `visitId` as text and `entry` as an `Entry`.
- `when signedIn else redirect login`, indented under a route, is its guard. A route has at most one. Query, field and guard lines come before the indented routes (`syntax-route-clause-order`).
- The status of a redirect is 301, 302, 307 or 308, and 302 unless you set it.

`exact check web` can refuse a routed app that the other hosts accept, for example when a screen reads a query as it opens, or when the root keeps state. Run it for your routes.

A route line takes these fields:

| Field | Values | Meaning |
| --- | --- | --- |
| `render` | `client`, `build`, `cached`, `request` | Defaults to `client`. Use `build` to prerender pages. The static web publisher emits a shell for an open route even with `cached` or `request`. The browser renders the requested URL. |
| `activate` | `idle`, `never`, `interaction` | When the web page starts its script. |
| `paint` | `settled`, `boot` | Defaults to `settled`. `boot` requires `render=cached` or `render=request`. Neither option enables server rendering. |
| `pages` | An expression | The parameter values to make pages for. A route with parameters needs it for `render=build`, and `render=client` refuses it. |
| `scroll` | A string | The ID of the element that scrolls for the screen. |
| `window` | `current`, `reuse`, `single`, `new` | The window that opens the route. |
| `pending` | A component | Drawn while a guard waits for an answer. |
| `detents` | `"medium"`, `"large"`, `"fit-content"`, a height or a percentage, separated by commas | The heights where a modal rests. |
| `sizing` | `"form"`, `"page"` | The size of a modal on a large screen. |
| `width` on a form | A positive number literal | The preferred width in points on iOS and macOS or CSS pixels on the web. Omit it on other hosts. |
| `undimmed` | One of the route's detents | The largest detent that leaves the screen behind it undimmed. |
| `edgeAttached`, `scrollExpands`, `widthFollowsPreferredContentSize` | `true`, `false` | How a modal attaches, grows and sizes itself. |
| `width`, `minWidth`, `minPane`, `maxPane` | A whole number | The pane widths of a `split` route. Set `minPane` and `maxPane` together. |
| `empty` | A component | Drawn in the second pane of a `split` route before a child opens. |

`detents`, `sizing` and the sheet options need `modal` or `modal-on-compact`. See [Routes and overlays](contract.md#routes-and-overlays).

Use `results "/results" modal sizing="form" width=640 detents="fit-content"` to fit the height to the text at the width the form gets. Compact presentations use the available width. On macOS, resizing the sheet by hand takes precedence over the preference.

### component

A `component` holds state, actions and a view. [Components and actions](#components-and-actions) gives its grammar.

### app

```text
app        = "app" NAME "uses" "[" capability { "," capability } "]" NL ;
capability = "http" "(" STRING ")" | "routes" | "timers" | "storage" | NAME ;
```

`app App uses [http("https://api.example.com"), timers]` states what the app may use. The compiler refuses a use that the list leaves out (`analyze-undeclared-capability`).

### assert and preview

```text
assert  = "assert" expr [ "===" expr ] NL
        | "assert" NAME "(" [ args ] ")" block( "do" call NL | "expect" expr [ "===" expr ] NL ) ;
preview = "preview" STRING [ "(" args ")" ] block( node ) ;
```

```contract
fn half(n: number) -> number = n / 2

component App:
  state n = 8
  action halve:
    n = half(n)
  view:
    button(`${n}`, press=halve)

assert half(8) === 4

assert App():
  do halve()
  expect n === 4

preview "Dark" (scheme="dark"):
  App()
```

An `assert` runs when the file compiles, and a false one is an error (`type-assert-mismatch`). `===` is valid only here. A `preview` draws a component in [Studio](studio.md).

## Components and actions

A component is a header, then sections and members in any order, with one `view`. The first component in the app's file is the root. It takes no props (`analyze-root-props`).

```text
component = "component" NAME [ "(" header { "," header } ")" ] block( section | member ) ;
header    = param [ "=" expr ] | "@" NAME [ "?" ] ":" "view" ;
section   = "props" block( param [ "=" expr ] NL )
          | "in" param [ "=" expr ] NL
          | "event" NAME "(" [ params ] ")" NL
          | "slot" [ NAME ] NL
          | "provide" block( NAME [ "=" expr ] NL )
          | "inject" block( param NL )
          | "fragment" NAME "(" [ params ] ")" block( node )
          | "chrome" block( field NL )
          | "parts" block( NAME ":" NAME { NAME } NL )
          | "params" block( NAME ":" NAME "=" STRING { field } NL )
          | "requires" expr NL
          | "view" block( node ) ;
member    = state | derive | query | resource | mutation
          | task | sequence | tool | action ;
```

### Props, events and slots

```contract
component App:
  state picked = ""
  action pick(name: string):
    picked = name
  view:
    column(gap=8):
      Card(title="Drinks"):
        Choice(label="Tea", chosen=pick)
        Choice(label="Coffee", chosen=pick)
        @footer:
          text(picked == "" ? "Nothing picked" : picked)

component Card(title: string, @footer?: view):
  slot
  view:
    column(gap=4):
      text(title, font-weight=600)
      children
      @footer

component Choice(label: string, chosen: action(string)):
  view:
    button(label, press=chosen(label))
```

- Give a prop a default of its declared type to make it optional. A default can use file-level `data`, functions and enum cases. Pass values that depend on other props or state at the use site. An `action` prop takes no default. A use that leaves out a required prop is refused (`syntax-missing-prop`).
- `in label: string` and `event chosen(name: string)` declare one prop each, on their own lines. An `event` is a prop that takes an action.
- `slot` accepts the unnamed nodes indented under a use, and `children` draws them.
- `@footer: view` requires a fill at every use (`type-missing-slot`). Write `@footer?: view` or put `slot footer` on its own line to allow omission. A route cannot fill a named slot.
- Draw each declared slot in the component’s view with a placeholder such as `@footer` (`type-undrawn-slot`).
- Put `@footer:` directly under the use. For a conditional fill, write `@footer when shown:`. Indent content under either form, even for an optional slot. A bare `@footer` under the use goes to `children`. To forward a slot, put its placeholder inside the fill. The compiler refuses unknown names (`type-unknown-slot`) and misplaced fills (`type-misplaced-slot`).
- `provide:` gives a value to every component below, and `inject:` reads it.
- Data goes down as props and comes back through actions. Two-way bindings (`in-out`) are refused (`syntax-no-two-way-binding`).

### State and derived values

```text
state  = "state" NAME [ ":" type-expr [ where ] ] "=" expr [ "persist" ] NL ;
derive = "derive" NAME "=" expr NL ;
query  = "query" NAME "=" "from" NAME "in" NAME [ "where" expr ]
         [ "order" "by" expr [ "asc" | "desc" ] ] [ "limit" NUMBER ] NL ;
```

Write the type of a state when its first value does not say it, as in `state items: string[] = []`. Otherwise the compiler infers it from the value and the actions that write it.

`persist` asks the host to [keep a value across launches](data.md). Only the root's state takes it (`type-persist-child`). It accepts a number, string, bool, string enum or ID, or an option or list of those (`type-persist-type`).

### Resources and mutations

```text
resource = "resource" NAME "=" call
           [ "for" NAME "in" expr [ "key" "=" expr ] ]
           [ "with" NAME { "," NAME } ]
           [ "pages" "cursor" ":" type-expr "next" NAME "=>" expr "limit" NUMBER ]
           [ "as" "shape" type-expr ]
           [ "else" ( "empty" "(" [ args ] ")" | call ) ]
           [ "transient" ] [ "keep" ] [ "when" expr ] NL ;
mutation = "mutation" NAME [ "as" "shape" type-expr ] [ "queue" | "parallel" ]
           [ "refreshes" NAME { "," NAME } ] [ "then" NAME ]
           [ "on" "failed" "(" NAME ")" block( statement ) ] ;
```

The clauses go in this order. The clauses of a mutation can also go on indented lines under it.

```contract
type Note = {
  id: string,
  text: string,
}

type Saved = {
  ok: bool,
}

source notes() -> Note[]:
  url "https://api.example.com/notes"

source save(text: string) -> Saved:
  url "https://api.example.com/save"
  method "POST"
  body json

component App:
  state draft = ""
  state problem = ""
  resource feed = notes()
  mutation saved as shape Saved
    refreshes feed
    then clear
    on failed(e):
      problem = e.message
      saved = none
  action edit(text: string):
    draft = text
  action clear:
    draft = ""
    problem = ""
  action send:
    if !(saved is Pending):
      send saved = save(draft)
  view:
    column(gap=8):
      input(value=draft, input=edit, aria-label="Note")
      button("Save", press=send, disabled=pending(saved))
      if problem != "":
        text(problem)
      match feed:
        Ok(all):
          for note in all key=note.id:
            text(note.text)
        Pending:
          text("Loading…")
        Failed(e):
          text(e.message)
```

| Clause | Meaning |
| --- | --- |
| `when cond` | Asks only while the condition is true. |
| `with a, b` | Passes these values as further arguments. |
| `for x in xs key=x` | One request for each item. It excludes `with`, `when` and `else`. |
| `pages … limit N` | Reads a list page by page, up to `N` pages. `more` asks for the next one. It excludes `with`, `else`, `keep` and `for`. |
| `else empty()` | The value until the first answer. |
| `keep` | Keeps the last answer while a new one is on its way. |
| `transient` | Leaves the answer out of the cache for the next launch. |
| `queue`, `parallel` | Sends a mutation's requests one after another, or all at once. Without either, a new `send` replaces the one in flight. |
| `refreshes a, b` | Asks these resources again after a reply. |
| `then act` | Calls the action after a success. `parallel` excludes it. |
| `on failed(e):` | Runs once per accepted failure on a later turn. A retry leaves `e` unchanged. Here `saved = none` clears only that failure and leaves a newer send alone. |

### Tasks

```text
task     = "task" NAME gate block( timer ) ;
gate     = "mount" | "when" expr [ "key" "=" expr ] | "key" "=" expr ;
timer    = "every" "(" ( duration | "frame" ) "," NAME { "," option } ")" NL
         | "after" "(" ( duration | expr ) "," NAME { "," option } ")" NL
         | "change" "(" NAME ")" NL ;
duration = NUMBER [ "ms" | "s" ] ;
option   = "wait" "=" ( "frame" | "update" | "scrollend" | "idle" )
         | "max" "=" NUMBER
         | "tolerance" "=" NUMBER ;
```

A task holds one timer, and its action takes no parameters. An interval is a whole number of milliseconds from 1 to 4,294,967,295. Write `2000`, `2000ms` or `2s` for two seconds.

```contract
component App:
  state running = false
  state seconds = 0
  state saved = 0
  action tick:
    seconds = seconds + 1
  action save:
    saved = seconds
  action toggle:
    running = !running
  task clock when running:
    every(1s, tick)
  task autosave when running key=seconds:
    after(300ms, save)
  view:
    column(gap=8):
      text(`${seconds}s, saved at ${saved}s`)
      button(running ? "Stop" : "Start", press=toggle)
```

- `mount` starts the timer when the component appears. `when` runs it while the condition is true. `key=` starts it again when the value changes.
- `every` and a `mount` task's `after` need a literal duration. With `when` or `key=`, `after(delay, act)` reads the delay in milliseconds each time the timer starts.
- `change(act)` calls the action when the `key=` value changes. It needs `key=` and takes no options.
- `wait=` holds the action for the next frame, the next update, the end of a scroll or an idle moment. `max=` limits that wait in milliseconds, for `scrollend` and `idle`. `tolerance=` lets the host group timers, and cannot be used with `wait=`. `every(frame, …)` takes no `wait=` or `tolerance=`.

### Sequences and tools

```text
sequence = "sequence" NAME gate block( "play" "(" expr { "," arg } ")" NL ) ;
tool     = "tool" NAME ( "reads" | "writes" [ "additive" ] | "destroys" )
           [ "idempotent" ] [ "closed" ] STRING "=" NAME
           { "returns" expr | "fails" "when" expr | "available" "when" expr } NL ;
```

A `sequence` describes tracks of sounds and notes on one clock. `contract build` accepts the declaration, but `exact check` refuses it on all five hosts. Its `play` takes the tracks then `bpm=` or `clock=`, and any of `from=`, `countIn=`, `clockOut=` and `ended=`.

A `tool` offers a root action to an agent or the system. Its string describes it to the caller. The `returns`, `fails when` and `available when` clauses can go on indented lines.

### Actions

```text
action    = "action" NAME [ "(" [ params ] ")" ] block( statement ) ;
statement = "requires" expr NL
          | NAME "=" expr NL
          | "let" NAME "=" expr NL
          | NAME "(" [ args ] ")" NL
          | "send" NAME "=" call NL
          | ( "refresh" | "more" | "retry" ) NAME NL
          | "write" [ NAME "=" ] NAME "." write-op "(" args ")" NL
          | "if" expr block(statement)
            { "elif" expr block(statement) }
            [ "else" block(statement) ]
          | "match" expr block( [ "case" ] pattern block(statement) ) ;
write-op  = "add" | "put" | "set" | "remove" ;
```

| Statement | Rule |
| --- | --- |
| `requires cond` | Comes first. It is checked only when an [`assert`](#assert-and-preview) runs the action, and the app does not include it. Use an `if` to stop an action in the app. |
| `count = count + 1` | Writes a state, the router, or `none` to a mutation. A derived value cannot be written (`type-assign-not-state`). |
| `let next = count + 1` | Names a value for the rest of its block. It cannot be written again (`type-let-reassign`) or reuse a name in scope (`type-let-shadow`). |
| `reset()` | Runs another action or a [host command](#host-commands). |
| `send saved = save(draft)` | Starts a request for a mutation (`type-send-not-mutation`). |
| `refresh`, `retry` | Asks a resource again. `retry` does so only when it failed. |
| `more feed` | Asks for the next page of a resource with `pages` (`type-more-not-paginated`). |
| `write notes.add(…)` | Changes an `origin` collection. |
| `match value:` | Runs one case of an option or an enum. |

An action with an empty body does nothing. The compiler works out what an action writes, so an Exact 2 `writes` clause is refused (`syntax-writes-clause`).

## Views

A `view` holds exactly one root element (`lower-one-root`). The root cannot be an `if`, a `for` or a `match` (`lower-root-region`): put those in a `column` or a `main`.

```text
node      = element | use-node | if-node | for-node | match-node | let-node
          | "children" NL | "@" NAME NL | "outlet" NL | with-node ;
element   = TAG [ "#" NAME ]
            ( "(" [ ( content | attr ) { "," attr } [ "," ] ] ")" | [ content ] { attr } )
            [ block( attr-line | style-state | part | media | node ) ] ;
attr-line = attr { attr } NL ;
content   = expr ;
use-node  = NAME "(" [ args ] ")" [ "key" "=" expr ]
            [ block( node | "@" NAME [ "when" expr ] block(node) ) ] ;
attr      = NAME [ "." NAME ] "=" value | NAME ;
if-node   = "if" expr block(node) { "elif" expr block(node) } [ "else" block(node) ] ;
for-node  = "for" NAME [ "," NAME ] "in" expr [ "key" "=" expr ] block(node)
            [ "empty" block(node) ] ;
match-node = "match" expr block( [ "case" ] pattern block(node) ) ;
let-node  = "let" NAME "=" expr NL ;
with-node = "with" "style" "(" attr { "," attr } ")" block(node) ;
```

### Elements

Both spellings of an element, with and without parentheses, mean the same.

```contract
component App:
  state name = ""
  action edit(text: string):
    name = text
  view:
    column(gap=8):
      input(value=name, input=edit, aria-label="Name")
      text#greeting(`Hello, ${name}`)
      text "The same element without parentheses" font-size="0.875rem"
```

- Put an element's content first: `text("Hi")`, `button("Save", …)`, `link("Docs", …)`, `image("symbol:…", …)`. The headings `h1` to `h6` take content too.
- In the form without parentheses, put a value with operators in parentheses: `opacity=(on ? 1 : 0.5)`.
- `tag#name` sets the element's `id`.
- In parentheses, a bare name passes the value of the same name: `input(value, …)` is `input(value=value, …)`. `autofocus`, `switch` and `multiple` stand for `true`.
- A handler names an action, with or without arguments: `press=save` or `press=remove(item.id)`.
- `part="title"` names a part from the component's `parts` section.
- An attribute can appear once (`syntax-duplicate-attr`).

`contract vocab <name>` prints the values an attribute takes. An unknown tag or attribute is refused with the name to use instead (`lower-unknown-tag`, `lower-unknown-attr`).

### Conditions, loops and cases

```contract
component App:
  state names: string[32] = ["Tea", "Coffee"]
  state picked: string? = none
  action pick(name: string):
    picked = some(name)
  view:
    column(gap=8):
      for name, i in names key=name:
        let position = i + 1
        button(`${position}. ${name}`, press=pick(name))
      empty:
        text("No names yet")
      match picked:
        some(name):
          text(`Picked ${name}`)
        none:
          text("Pick a name")
      if names.length > 1:
        text("More than one name")
      elif names.length == 1:
        text("One name")
```

- `if` needs a bool (`type-condition`). Contract does not treat an empty string or zero as false.
- `Card(id=selected) key=selected` gives one child a string, finite number or Boolean key. While the key stays equal, the child receives new props and keeps its state. Changing the key starts the child and its descendants afresh. Inside the parentheses, `key` is an ordinary prop.
- `for` needs `key=`, a value that no two items share, so that each row keeps its state. A loop over a collection takes no `key=`.
- `empty:` follows a `for` at the same indentation, and draws when the list has no items.
- `match` draws one case of an option, an enum or a resource. A resource's cases are `Ok(value)`, `Pending`, `Failed(e)` and `Idle`.

### Local defaults

`with style(…):` sets text and colour rows for the nodes inside it, without adding an element. It takes only properties that children inherit, such as `color`, `font-size`, `font-weight`, `text-align` and `color-scheme` (`syntax-with-style-non-inherited`).

```contract
component App:
  view:
    column(gap=8):
      with style(color="AccentColor", font-weight=600):
        text("Accented")
        text("Also accented")
      text("Plain")
```

## Expressions and types

### Operators

From the loosest binding to the tightest:

| Level | Operators | Notes |
| --- | --- | --- |
| 1 | `cond ? a : b` | Groups from the right. |
| 2 | `a ?? b` | `b` when the option `a` is `none`. |
| 3 | `\|\|` | |
| 4 | `&&` | |
| 5 | `==`, `!=`, `x is Ok` | `is` tests a resource or a mutation: `Ok`, `Failed`, `Pending` or `Idle`. |
| 6 | `<`, `<=`, `>`, `>=` | |
| 7 | `+`, `-` | `+` also joins two strings. |
| 8 | `*`, `/`, `%` | |
| 9 | `-x`, `!x` | |
| 10 | `x.field`, `x?.field`, `x.method(…)`, `x with { … }` | |

Operators on one level group from the left, except the ternary. `??` binds more loosely than `+`, so `count ?? 0 + 1` is `count ?? (0 + 1)`.

```text
expr       = binary [ "?" expr ":" expr ] ;
binary     = unary { operator unary } ;
unary      = { "-" | "!" } postfix ;
postfix    = primary { "." NAME [ "(" [ args ] ")" ] | "?." NAME
           | "with" "{" update { "," update } [ "," ] "}" } ;
update     = NAME ":" expr ;
primary    = NUMBER | STRING | template | "true" | "false" | "none"
           | "some" "(" expr ")" | list | "(" expr ")" | match-expr
           | "parseId" "<" NAME [ "," ( "string" | "number" ) ] ">" "(" expr ")"
           | NAME [ "(" [ args ] ")" ] | "?" ;
list       = "[" [ expr { "," expr } [ "," ] ] "]" ;
args       = arg { "," arg } [ "," ] ;
arg        = expr | NAME "=" expr | arrow ;
arrow      = ( NAME | "(" [ NAME { "," NAME } ] ")" ) "=>" expr ;
match-expr = "match" expr "{" "case" pattern "=>" expr { [ "," ] "case" pattern "=>" expr } [ "," ] "}" ;
match-block = "match" expr block( [ "case" ] pattern ":" expr NL ) ;
pattern    = "some" "(" NAME ")" | "none"
           | [ NAME "." ] NAME [ "(" binding { "," binding } ")" ]
           | STRING { "|" STRING } | "_" ;
binding    = NAME | "_" ;
```

- An arrow function is only an argument, as in `xs.map(x => x * 2)`. It cannot be stored.
- A named argument uses `=`: `Book(title="Dune", rating=4)`. A `:` there is refused (`syntax-named-argument`).
- `?` alone is a typed hole. The compiler reports the type it expects there and the names that fit (`type-hole`).

### match

A `match` must cover every case. Write cases in any order, with `_` last to cover the rest. A string enum's cases are strings, which `|` can join. A plain string needs a final `_` (`type-match-nonexhaustive`). Compare numbers with `==`.

An option has two cases, `some(x)` and `none`. You can replace the second case with `_`. For example, `match note { case none => "Empty", case _ => "Saved" }` tests for a value without naming it. Cover both cases (`contract-match-arms`) unless this is a view, where omitting `none` draws nothing for a missing value.

```contract
enum Size = Small | Medium | Large

fn points(size: Size) -> number:
  match size:
    Small: 12
    Medium: 16
    Large: 24

fn describe(note: string?, sort: enum<"new", "old", "top">) -> string:
  let order = match sort { case "new" | "top" => "first", case "old" => "last" }
  match note { case some(text) => `${text} (${order})`, case none => order }

component App:
  state size = Size.Medium
  state note: string? = none
  action grow:
    size = Size.Large
    note = some("Bigger")
  view:
    column(gap=8):
      text(describe(note, "new"), font-size=`${points(size)}px`)
      button("Grow", press=grow)
```

Use the form in braces anywhere an expression goes. An indented `match` expression works as the result of a `fn` block or one of its `if` branches.

### Options

`T?` is a value that can be missing. Contract does not convert between `T` and `T?`:

- Write `some(3)` to store a value in an option (`type-assign`).
- Read it with `match`, `x ?? fallback` or `x?.field`. A chain such as `x?.a?.b` gives one option. It gives `none` if `x`, `a` or `b` is `none`.
- `?.` reads fields only. Use `match` to call a method or read the length of a string or list. For example, `match x { case some(v) => some(v.length), case none => none }` gives the length when `x` is present.
- `x.isSome()` and `x.isNone()` test it.
- `xs.at(i)`, `xs.find(…)` and other lookups return an option. `xs[i]` is refused (`syntax-refused-idiom`).

An option cannot hold another option directly (`syntax-nested-optional`, `type-option-option`). Put the inner one in a record.

### Records and lists

`book with { rating: 5 }` copies a record and changes the fields you name. The braces need at least one field (`syntax-record-empty-update`), and each uses `:` (`syntax-record-field-colon`).

A file input passes a list of `Picked` records to its `change` action. To add a file your app already holds to the same list, supply all seven fields. For example, `Picked(path="app:/tmp/a.jpg", name="a.jpg", type="image/jpeg", size=42000, width=some(640), height=some(480), duration=none)` describes a photo.

Give the size in bytes, dimensions in pixels and duration in seconds. Use `none` for unknown dimensions or duration. Building or updating a `Picked` record does not read the file or grant access to it.

List methods leave the original list unchanged. Use `xs.concat([x])`, `xs.append(x)` or `xs.prepend(x)` instead of a spread. `xs.prepend(x, 20)` also keeps only the first 20 items.

### Types

```text
type-expr   = type-atom { "[" [ NUMBER ] "]" } [ "?" ]
            | "action" [ "(" [ action-param { "," action-param } [ "," ] ] ")" ] ;
action-param = [ NAME ":" ] type-expr ;
type-atom   = "number" | "string" | "bool" | NAME
            | "option" "<" type-expr ">"
            | "enum" "<" STRING { "," STRING } ">"
            | "Id" "<" NAME [ "," ( "string" | "number" ) ] ">" ;
```

| Type | Values |
| --- | --- |
| `number` | A double-precision number. There is no integer type. |
| `string`, `bool` | Text, and `true` or `false`. |
| `T[]`, `T[20]` | A list, and a list of at most 20 items. The limit is 1 to 4,294,967,295 (`syntax-list-maximum`). `number[2][3]` holds up to three lists of at most two numbers each. |
| `T?` | A `T` or `none`. `option<T>` is the same type, and `option<T>[]` is a list of options. |
| `enum<"a", "b">` | One of these strings. |
| `Id<Book>`, `Id<Book, number>` | An ID for one `Book`. The default is `string`. Use `parseId<Book>("b1")` for text or `parseId<Book, number>(4)` for a number. |
| `action`, `action(string)` | The type of a prop that takes an action. |
| `Book`, `Size` | A declared `type` or `enum`. |

`list<T>` is the Exact 2 spelling (`syntax-list-type`).

The two results of a ternary need compatible types. For `+`, use two numbers or two strings (`type-operand`).

`where` narrows a type. A `number where 0..10` is a number from 0 to 10, and a `string where !isEmpty` has at least one character. The compiler must be able to prove the condition (`type-refinement-unproved`). For example, `max(0, min(10, n))` keeps `n` in range.

### Forms from JavaScript and Exact 2

| Not Contract | Write |
| --- | --- |
| `a === b`, `a !== b` | `a == b`, `a != b` |
| `and`, `or`, `not` | `&&`, `\|\|`, `!` |
| `n++` | `n = n + 1` |
| `xs[0]` | `xs.at(0)` |
| `[...xs, x]` | `xs.concat([x])` |
| `map(xs, f)` | `xs.map(f)` |
| `null`, `undefined` | `none` |
| `match x { else => … }` | `match x { case _ => … }` |

## Semantic restrictions

A program can follow the grammar and still be refused. These rules cover names, state, components and limits. They apply on every host, except where a section names one.

### Names

- The props, states, derived values, resources, mutations and actions of a component share one set of names (`type-duplicate-name`).
- A `let`, an action and a method cannot reuse a name that is already in scope (`type-let-shadow`, `syntax-method-shadowed`).
- Actions cannot call each other in a loop (`syntax-call-cycle`), derived values cannot depend on each other in one (`type-derive-cycle`), and a component cannot use itself (`syntax-inline-depth`).
- A state whose type cannot be inferred, such as `state items = []` that nothing writes, needs a type (`type-cannot-infer`).

### State and actions

- Every read in an action sees the state from before the action. Reading a state after writing it is refused (`analyze-read-after-assign`): keep the new value in a `let`.
- An action's writes take effect together when it ends.
- One path through an action sends a mutation at most once (`analyze-send-twice`), unless the mutation is `queue` or `parallel`.
- One path through an action makes at most 8 collection writes (`lower-collection-write-limit`).

### Where members can go

| Member | Place |
| --- | --- |
| `persist`, `tool` | The root component (`type-persist-child`, `tool-root`). |
| `routes`, `app` | Once in an app. |
| A child's `resource` | At a fixed use, under `if` and view `match` arms, in a route screen or in a keyed row as described below. An option `match` arm or a tab panel cannot own it. |
| A child's `mutation` | At a fixed use or, except in a static web build, under `if` and view `match` arms. A row, an option `match` arm, a tab panel, a route screen or a component `key=` cannot own it (`syntax-child-request-place`). |
| A child's `task` | At a fixed use or under `if` and view `match` arms. A row, an option `match` arm, a tab panel or a route screen cannot own it. |
| `chrome` | A component that a route draws (`lower-chrome-non-route`). |

If a child cannot own a request or task, declare it in the root and pass the value or action as a prop.

#### A read per keyed row

Keep a screen's read in the component that shows the answer. Give each live screen a unique key. Swapping two screens keeps both requests. Removing a key cancels its request and discards its answer. Opening that key again starts a fresh read.

```contract
source load(id: number) -> string:
  url "https://example.invalid/item/{id}"

component App:
  state ids = [1, 2]
  view:
    column:
      for id in ids key=id:
        Item(id=id)

component Item(id: number):
  resource name = load(id) as shape string
  view:
    text name
```

The child must stay mounted for the whole row. Use one `for` outside other branches and loops, without virtualization. The key, request arguments and `when` condition can use the item and values available at the root. Keep the index, row state and other row answers out of them.

A row read starts with the shape's empty value. Pass all inputs in the source call. Each input identifies the answer, so a row read cannot use `with`. Keep `pages`, `keep` and custom placeholders outside the row.

Read the value directly. To show when a read is idle, test its `when` condition in the view. For shared status, outcome matching or refresh, declare a list resource in the root. Device facts such as `exactViewport()` are shared across rows. Declare them without `when` and put the condition in the view.

### Accessible controls

- `press` needs a control. Use a `button` or a `link`, or give a `view` a role such as `role="button"` (`lower-press-not-control`).
- A field needs a name, such as `aria-label` (`lower-control-unnamed`).

### Restrictions on the web

The web compiler selects a script for the page’s actions and [state-bound attributes](controls.md#state-bound-attributes-on-the-web). If it cannot translate an expression or action, `exact check web` points to it with `web.static-required`.

### Compile limits

| Limit | Value | Refusal |
| --- | --- | --- |
| Nested parentheses, calls and lists in an expression | 64 | `syntax-expression-depth` |
| Depth of an expression, counting each operator | 100 | `syntax-expression-depth` |
| Nested `if` and `match` statements | 64 | `syntax-statement-depth` |
| Nested view nodes | 256 | `syntax-view-depth` |
| Nested types, such as a list of records of lists | 64 | `type-too-deep` |
| Styles in one `class=` choice | 16 | `type-class-name` |
| Errors in one report | 20 | The compiler still reports typed holes and reads after writes past this limit. |

### Evaluation limits

These limits apply each time the app evaluates an action, a derived value or a part of the view:

| Limit | Value |
| --- | --- |
| List steps: the items that `map`, `filter`, `find` and other list methods visit | 65,536 |
| Derived values that read other derived values, nested | 64 |
| Reads of derived values | 65,536 |
| Nesting of a value, such as lists in records in lists | 64 |
| Values in one list, record or option, counting nested ones | 16,777,216 |
| Length of a string that an expression builds | 64 MiB |

An evaluation that passes a limit stops, and its result is discarded. The compiler warns when it cannot prove that the list steps stay within the limit (`lower-termination-bound`). Give the list a maximum, as in `state items: Item[256] = []`, or cut it with `slice` first. [Evaluation limits](contract.md#evaluation-limits) in the guide has an example.

## Built-in tags

The compiler has 102 tags, including the headings `h1` to `h6`. Other tags with a hyphen, such as `map-view`, come from [native modules](../../@main/modules/AUTHORING.md). `contract vocab <tag>` prints what a tag sets.

### Layout and structure

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `view`, `box` | A plain box. | All five |
| `column`, `row` | A flex container that stacks its children down or across. | All five |
| `main`, `header`, `footer`, `nav`, `section`, `article`, `aside` | A box with the meaning of the HTML element. | All five |
| `blockquote` | A quotation. | Web, Android, Linux |
| `hr` | A thin line between groups. | All five |
| `scroll` | A box that scrolls. | All five |
| `ul`, `ol`, `li` | A list and its items. | All five |
| `list` | A list of rows. `virtualized=true` creates only rows near the visible area. Use `listStyle="inset-grouped"` for groups of sections. | All five. For a vertical list with a `for` directly inside it on the web, use `listStyle="none"` or `virtualized=true`. |
| `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | A table. `colspan` and `rowspan` go on a cell, and `scope` on a `th`. | All five |
| `dl`, `dt`, `dd` | A list of terms and descriptions. | iOS, macOS, Android, Linux |
| `dialog` | A modal dialog. | All five |
| `head` | A page's `title`, `description`, `image`, `canonical`, `robots`, `status` and `edited`. | All five |

### Text

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `text` | Text. `role="heading"` with `aria-level` makes a heading. | All five |
| `h1` to `h6` | A heading of that level. | All five |
| `p` | A paragraph. | Web, Android, Linux |
| `strong`, `em` | Bold and italic text, alone or inside a `text`. | All five |
| `time` | A date or time, with `datetime` and `format`. | All five |

### Controls

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `button`, `link` | A button, and a link with `href`. | All five |
| `input`, `textarea` | A field. `type` chooses its kind. | All five. [Controls on each host](controls.md) lists the types. |
| `select`, `option` | A choice from a list. | All five |
| `progress` | A progress bar with `value`, or a spinner without it. | All five. `start` with `end` runs on iOS, macOS and Android. |

### Media and embedded content

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `image` | A picture or a `symbol:` icon. | All five |
| `video` | A video. | Web, iOS, macOS, Android |
| `audio` | A sound with playback events. | Web, iOS |
| `canvas` | A surface that a module or a game draws. | macOS, Android. The web needs a module or a game that draws it. |
| `iframe` | Another page. Set `sandbox`. | Web, Android. macOS takes a local HTML file or a `data:text/html` URL. |
| `remote-surface`, `widget-surface` | A place for content from a server or a widget. | Web, iOS, macOS, Android |

### SVG

| Tags | Hosts |
| --- | --- |
| `svg`, `g`, `path`, `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon` | All five |
| `text` in an `svg`, `tspan`, `defs`, `linearGradient`, `radialGradient`, `stop`, `use`, `symbol`, `mask`, `pattern`, `marker`, `foreignObject` | Web |
| `clipPath`, `filter` | None yet |
| `feBlend`, `feColorMatrix`, `feComponentTransfer`, `feComposite`, `feConvolveMatrix`, `feDiffuseLighting`, `feDisplacementMap`, `feDistantLight`, `feDropShadow`, `feFlood`, `feFuncA`, `feFuncB`, `feFuncG`, `feFuncR`, `feGaussianBlur`, `feMerge`, `feMergeNode`, `feMorphology`, `feOffset`, `fePointLight`, `feSpecularLighting`, `feSpotLight`, `feTile`, `feTurbulence` | None yet |

### HTML names with another spelling

`div`, `a` and `img` compile as `view`, `link` and `image`. These names are refused, and the message gives the one to use:

| Name | Write |
| --- | --- |
| `span`, `b`, `i`, `small`, `code`, `pre`, `label` | `text`, styled with attributes |
| `br` | A new `text`, or `\n` with `white-space="pre-line"` |
| `form` | Nothing. Enter in a field is its `submit`, and a `button` has `press`. |
| `details`, `summary` | A `button` that changes a state, and an `if` |
| `grid` | `view display="grid"` |
| `spacer` | `view flex=1` |
| `picture`, `icon` | `image` |
| `title`, `meta` | `head` |

### Attributes

An attribute is a CSS property (`padding`, `font-size`), an HTML or ARIA attribute (`href`, `aria-label`), an [event](#events), or one of Exact's own. Exact's own names start with `-exact-` or are in camel case, such as `testId`.

- A length without a unit is in pixels: `padding=12`.
- `data-` attributes need an entry in the `data` list of [app.json](../../@main/contract/reference/APP-JSON.md).
- A few attributes belong to one platform and carry its name, such as `apple.allowsMagnification` on an `iframe`.

[Web elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) lists the CSS that the web host accepts, and [Style and lay out an app](styles.md) shows it on each host.

### Style parts and states

A part styles a piece that the host draws inside an element. A state styles an element while it is hovered, pressed, focused, disabled or checked. Write either as an indented block, in a `style` or under an element, before the children.

```contract
style Field:
  padding=8
  ::placeholder:
    color="#808080"

component App:
  state name = ""
  state level = 4
  state on = false
  action edit(text: string):
    name = text
  action slide(value: number):
    level = value
  action toggle:
    on = !on
  view:
    column(gap=8):
      input(class=Field, value=name, input=edit, placeholder="Name", aria-label="Name")
      input(type="range", min=0, max=10, value=level, input=slide, aria-label="Level"):
        ::slider-track:
          height=6
      button(role="checkbox", aria-checked=on, press=toggle, appearance="none", background-color="Canvas"):
        :checked:
          background-color="AccentColor"
        text("Remember me")
```

Android refuses the range in this example, and Linux refuses its `::slider-track`.

| Part | Element | Rows | Hosts |
| --- | --- | --- | --- |
| `::placeholder` | `input`, `textarea` | `color` | All five, with a literal colour |
| `::selection` | A field, or `text` with `user-select="text"` | `background-color` | Web, iOS, macOS. Android accepts it on a field. |
| `::backdrop` | `dialog` | `background-color`, `backdrop-filter` | Web |
| `::slider-track` | A range `input` | `height`, `background-color` | Web, iOS, macOS |
| `::slider-fill` | A range `input` | `background-color` | Web, iOS, macOS |
| `::slider-thumb` | A range `input` | `width`, `background-color`, `box-shadow`, `transition` | Web, iOS, macOS |
| `::color-swatch` | A colour `input` | `border-width`, `border-radius` | Web, iOS, Android |

Slider part colours are literal, such as `#808080`. `:hover::slider-thumb` and `:active::slider-thumb` set the shadow of the thumb in those states.

| State | Hosts |
| --- | --- |
| `:hover`, `:focus-visible` | Web |
| `:active` | Web, iOS, Android |
| `:disabled`, `:checked` | All five |

A native control draws its own states, so a state block needs an element that you style yourself, such as a `button` with `appearance="none"` (`lower-state-target`). The rows of a state are literals (`lower-state-literal`).

An element accepts `@media` with `min-width` or `max-width`. Put `prefers-reduced-motion` in a `style`.

### Popover position-area

`position-area` says which side of its button a [popover](interactions.md#popovers) opens on. The web follows it. iOS, macOS and Android accept every value and place the popover themselves. Linux accepts only `right span-bottom`, on a menu.

| Side | Values |
| --- | --- |
| Above | `top`, `top span-left`, `top span-right`, `top span-all` |
| Below | `bottom`, `bottom span-left`, `bottom span-right`, `bottom span-all` |
| Left | `left`, `left span-top`, `left span-bottom`, `left span-all` |
| Right | `right`, `right span-top`, `right span-bottom`, `right span-all` |
| Corners | `top left`, `top right`, `bottom left`, `bottom right` |
| Over the button | `center` |
| Not set | `none` |

`span-right` starts the popover at the button's left edge and extends it to the right. The other `span-` values follow the same pattern.

## Events

An event attribute names the action to call. The action takes the arguments you write, then the event's values. If the action takes an event record, it comes last.

```contract
component App:
  state log = ""
  action typed(field: string, value: string, event: InputEvent):
    log = `${field}: ${value} (${event.inputType})`
  action pressed(key: string, event: KeyboardEvent):
    if event.metaKey && key == "s":
      preventDefault()
      log = "Saved"
  view:
    column(gap=8):
      input(value=log, input=typed("name"), keydown=pressed, aria-label="Name")
```

Here `"name"` is the written argument, `value` the event's value and `event` its record. An action with the wrong parameters is refused, and the message shows the ones to declare (`analyze-handler-arity`).

The tables give the values in order. **Hosts** lists the hosts whose `exact check` accepts the event. A host may not send it yet: see [Interactions across hosts](interactions.md).

### Controls

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `press` | A control | | `MouseEvent` | All five. Only the web and macOS accept reads of `detail`, the click count. |
| `input`, `change` | A text field, `textarea` or `select` | `value: string` | `InputEvent` | All five |
| `input`, `change` | A range `input` | `value: number` | `InputEvent` | Web, iOS, macOS, Linux |
| `change` | A checkbox or switch | `checked: bool` | `InputEvent` | All five |
| `change` | A file `input` | `files: Picked[]` | `InputEvent` | iOS, Linux. The web needs [a module that picks files](../../@main/web/DATA.md). |
| `cancel` | A file `input` | | | The same as `change` on a file `input` |
| `submit` | A field | | | All five |
| `beforeinput` | A text field | | `InputEvent` | None yet |
| `select` | A text field | | `InputEvent` | Web |
| `select` | A Markdown editor | `selection: MarkdownSelection` | | Web |
| `selectionchange` | A text field | | `InputEvent` | Web, iOS, macOS |
| `selectionchange` | A `text` | | `Selection` | Web, macOS |
| `selectionchange` | A [preview column with `data-markdown-source`](../../@main/web/DATA.md#quote-across-a-markdown-preview) | | `Selection` | Web |
| `atompress` | Text or a field with `atoms` | | `AtomEvent` | None yet |

`select` on a text field always passes its record, so its action must take it.

### Focus

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `focus`, `blur` | The control itself | | `FocusEvent` | All five |
| `focusin`, `focusout` | The control or an ancestor | | `FocusEvent` | All five. On iOS, Android and Linux, listen for focus on text fields. |

On the web, use `within` to close a popup only when focus leaves it. Tabbing from Edit to Delete keeps this popup open. Tabbing to Outside closes it.

```contract
component App
  state open = true
  action left(e: FocusEvent)
    if !e.within
      open = false
  view
    column
      if open
        column focusout=left
          button "Edit"
          button "Delete"
      button "Outside"
```

On `focusout` and `blur`, the other element is where focus goes. On `focusin` and `focus`, it is where focus came from. Each listener gets `within = true` if that element is the listener itself or one of its descendants. This follows the document tree even for popovers and dialogs. No IDs are needed. If there is no other element, `within` is false.

`target` is the focused control's ID, or `""` if it has none. On the web, `relatedTarget` is the other element's ID, or `none` if the element or its ID is missing. If you save a focus event in state, `within` keeps the answer from when the listener ran. Comparing two focus events with `==` or `!=` compares all three fields.

Native hosts always supply `none` for `relatedTarget` and refuse reads of `within` at check time, including comparisons of whole events. You can compare the ID fields or check whether a saved event is `none`.

### Keys

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `keydown` | A field, a `main` or a focusable element | `key: string` | `KeyboardEvent` | All five |
| `keyup` | The same | `key: string` | `KeyboardEvent` | All five |
| `keycapture` | The same | `key: string` | `KeyboardEvent` | All five |

`keydown` goes from the focused element out to the root. `keycapture` goes the other way, before it. Linux accepts these events on fields and on `main`, not on a `view` with `tabindex`.

### Pointer

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `pointerdown`, `pointerup`, `pointermove` | Any element | | `PointerEvent` | Web, macOS |
| `hover` | Any element | `hovered: bool` | | All five |
| `contextmenu` | Any element | | `PointerEvent` | All five |
| `dblclick`, `longpress` | Any element | | | All five. iOS needs a matching `gesture`. |
| `swipeleft`, `swiperight` | Any element | | | All five. iOS needs a matching `gesture`. |
| `wheel` | Any element | | `WheelEvent` | Web, macOS |
| `pan` | Any element | `dx: number`, `dy: number` | | Web, iOS, macOS |
| `pancancel` | An element with `pan` | | | Web, iOS, macOS |
| `panrelease` | Any element | `vx: number`, `vy: number` | | All five. iOS needs `pan` too. |

For iOS, add `gesture="tap(taps=2)"`, `gesture="long-press(…)"`, `gesture="swipe(left)"` or `gesture="swipe(right)"`. Linux refuses the first two, so check both hosts.

These events end a drag that resizes or moves an element:

| Event | Values | Hosts |
| --- | --- | --- |
| `heightrelease` | `height: number`, `velocity: number` | All five, with `heightDragFor` |
| `detentrelease` | `target: number`, `velocity: number` | Web, macOS, Android, Linux |
| `transformgeometry` | `bw: number`, `bh: number`, `pw: number`, `ph: number` (the size of the box and its parent) | All five. Use it with `transformrelease`. iOS needs `transformDragFor`. |
| `transformrelease` | `x`, `y`, `scale`, `vx`, `vy`, `vscale`, all `number` | The same as `transformgeometry` |

`heightDragFor` needs a target whose `height` is a number in state on the web, and a box with a numeric height on Linux.

### Scrolling and layout

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `scroll` | `scroll`, `list` | `scrollLeft: number`, `scrollTop: number` | `ScrollEvent` | All five |
| `scrollend` | `scroll`, `list` | | | All five |
| `scrolldragstart` | `scroll` | | | iOS |
| `scrolldragend` | `scroll` | | `ScrollDragEvent` | None yet |
| `reachstart`, `reachend` | A virtualized `list` with one `for` | | | All five |
| `refresh` | `scroll`, `list` | | | Web, iOS, macOS, Linux |
| `resize` | Any element | `width: number`, `height: number` | `DOMRectReadOnly` | Web, macOS |
| `intersect` | Any element | | `IntersectionObserverEntry` | macOS, standalone iOS. On the web, use a virtualized `list` row or a marker with `intersect-margin`. |
| `keyboardgeometrychange` | The root `main` | | `KeyboardGeometryEvent` | iOS, macOS, Android, Linux |

### Drag, drop and reorder

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `dragstart`, `dragend` | A `link` with `draggable` and `dataTransfer` | | | iOS, macOS, Android, Linux |
| `dragenter`, `dragover`, `dragleave` | Any element | | `DragEvent` | iOS, macOS, Android. Linux needs a drag source in the same app. |
| `drop` | An element with `dropAccept` | | `DragEvent` | iOS, macOS, Android, Linux. The web accepts it without `dropAccept`, and its record only in an app with a module that picks files. |
| `reorderdrop` | A vertical virtualized `list` | `item: string`, `before: string?` | `ReorderEvent` | All five |
| `reorderdrop` | One keyed section in a `grouped` or `inset-grouped` list | `item: string`, `before: string?` | `ReorderEvent` | Web, iOS |
| `reorderdrop` | A [fully mounted grid of tiles](interactions.md#reorder-a-grid-of-tiles-on-the-web) | `item: string`, `before: string?` | `ReorderEvent` | Web |

### Clipboard

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `copy`, `cut` | The focused element | | `ClipboardEvent` | None yet |
| `paste` | A `textarea` or text `input` | | `ClipboardEvent` | macOS |

`paste` is sent before the text goes into the field, unless files from an earlier paste are still being copied. Copied files, or a picture with no text beside it, arrive in `files` instead, and the field stays as it was. Each entry is the path of a copy, such as `app:/tmp/picked/…/report.pdf`. A picture arrives as `image.png`. The system clears these copies, so move the ones the app keeps. A `password`, `search` or `multiple` input refuses `paste`.

To put text on the clipboard, call [`copyText`](#text-and-the-clipboard).

### Dialogs, popovers and navigation

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `close`, `cancel` | `dialog` | | | All five |
| `toggle` | An element with `popover` | | `ToggleEvent` | Web, macOS |
| `navigate` | The root with `navigationKey` | `location: string`, which the action can leave out | | All five |
| `historyswipe` | The root with `navigationKey` | | `HistorySwipeEvent` | macOS |
| `beforeunload` | Any element | | | Web |

### Media

| Event | On | Values | Hosts |
| --- | --- | --- | --- |
| `load` | `image`, `iframe` | | All five on an `image`. On an `iframe`, Android, web previews and local macOS documents. |
| `error` | `image`, `video`, `audio` | `message: string` | iOS, macOS, Android and Linux on an `image`. Web on a `video` or `audio`. |
| `loadedmetadata`, `canplay`, `play`, `playing`, `pause`, `waiting`, `ended`, `seeking`, `seeked`, `ratechange`, `volumechange` | `video`, `audio` | | Web |
| `timeupdate` | `video`, `audio` | `currentTime: number` | Web |
| `durationchange` | `video`, `audio` | `duration: number` | Web |
| `fullscreenchange` | The element entering or leaving full screen | `fullscreen: bool` | Web |
| `enterpictureinpicture`, `leavepictureinpicture` | `video`, `image` | | Web on a `video` with a `src` |
| `pictureinpictureerror` | `video`, `image` | `message: string` | Web on a `video` with a `src` |
| `seekbackward`, `seekforward`, `seekto`, `previoustrack`, `nexttrack`, `stop` | `video` or `audio` with `metadata` | Record: `MediaSessionActionDetails` | None yet |
| `midimessage` | Any element | Record: `MIDIMessageEvent` | None yet |

### Frames and canvases

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `message` | `canvas`, `iframe` | `data: string` | | macOS and Android. On the web, an `iframe` needs a separately hosted page. |
| `navigate` | `iframe` | | `FrameNavigation` | macOS with `sandbox=""` |
| `currententrychange`, `navigatesuccess`, `navigateerror` | `iframe` | | `FrameNavigation` | None yet |
| `newwindow` | `iframe` | | `FrameNewWindow` | None yet |
| `download` | `iframe` | | `FrameDownload` | None yet |
| `capture` | `iframe` | | `FrameCapture` | None yet |
| `userpromptopened` | `iframe` | | `FrameUserPrompt` | None yet |

On macOS, `navigate=` requires a passive frame with `sandbox=""` and no `message=` or `close=` handler. When someone clicks an HTTP or HTTPS link that targets the same frame, the action receives the link in `e.destination`. The frame blocks the navigation even without `preventDefault()`. The message stays visible and the committed URL in `e.url` stays `about:blank`. To open the link in the default browser, call `openURL` in the action.

```contract
component App
  action follow(e: FrameNavigation)
    openURL(e.destination)
  view
    iframe src="data:text/html,<a href='https://example.com/'>Read more</a>" sandbox="" navigate=follow
```

### Event records

The fields of each record, in order. A field is a `number` unless the table says otherwise.

| Record | Fields |
| --- | --- |
| `MouseEvent` | `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool), `clientX`, `clientY`, `detail` |
| `PointerEvent` | `offsetX`, `offsetY`, `button`, `buttons`, `pressure`, `pointerType` (string), `pointerId`, `clientX`, `clientY`, `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool) |
| `WheelEvent` | `offsetX`, `offsetY`, `deltaX`, `deltaY`, `deltaMode` (0 pixels, 1 lines, 2 pages), `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool), `phase` (string), `momentum` (bool) |
| `KeyboardEvent` | `key` (string), `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool), `code` (string), `repeat`, `isComposing` (bool) |
| `InputEvent` | `value` (string), `checked` (bool), `selectionStart`, `selectionEnd`, `selectionDirection` (`"forward"`, `"backward"` or `"none"`), `inputType` (string), `data` (`string?`), `cancelable`, `isComposing` (bool) |
| `FocusEvent` | `target` (string), `relatedTarget` (`string?`), `within` (bool, [web only](#focus)) |
| `Selection` | `text` (string), `start`, `end`, `rects` (`Geometry[]`) |
| `Geometry` | `x`, `y`, `width`, `height`, `provisional`, `unavailable` (bool) |
| `MarkdownSelection` | `formats` (string), `mixed` (bool), `link`, `unavailable`, `atom` (string) |
| `AtomEvent` | `kind`, `source`, `href` (string), `start`, `end`, `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool) |
| [`Picked`](#records-and-lists) | `path`, `name`, `type` (string), `size` (number), `width`, `height`, `duration` (`number?`) |
| `ScrollEvent` | `scrollLeft`, `scrollTop`, `scrollWidth`, `scrollHeight`, `clientWidth`, `clientHeight`, `firstVisibleKey` (`string?`), `firstVisibleOffset` |
| `ScrollDragEvent` | `velocityX`, `velocityY`, `targetLeft`, `targetTop` (`number?`) |
| `DOMRectReadOnly` | `x`, `y`, `width`, `height`, `top`, `right`, `bottom`, `left` |
| `IntersectionObserverEntry` | `isIntersecting` (bool), `intersectionRatio` |
| `KeyboardGeometryEvent` | `height` |
| `DragEvent` | `offsetX`, `offsetY`, `files` (`string[]`, on `drop` only), `shiftKey`, `ctrlKey`, `altKey`, `metaKey` (bool), `clientX`, `clientY`, `types` (`string[]`), `items` (`DragDataItem[]`) |
| `DragDataItem` | `index`, `type`, `data` (string) |
| `ReorderEvent` | `from`, `to` (string) |
| `ClipboardEvent` | `text` (string), `files` (`string[]`) |
| `ToggleEvent` | `oldState`, `newState` (string) |
| `HistorySwipeEvent` | `phase`, `direction` (string), `amount`, `clientX`, `clientY` |
| `MediaSessionActionDetails` | `action` (string), `seekOffset`, `seekTime`, `fastSeek` (bool) |
| `MIDIMessageEvent` | `input` (string), `data` (`number[]`), `timeStamp`, `beat` |
| `FrameNavigation` | `url`, `destination` (string), `navigationId`, `navigationType`, `title` (string), `icons` (`string[]`), `canGoBack`, `canGoForward`, `loading`, `partitioned` (bool), `controller`, `error`, `message` (string), `recovering` (bool) |
| `FrameNewWindow` | `url`, `disposition` (string) |
| `FrameDownload` | `url`, `suggestedFilename`, `state`, `path` (string) |
| `FrameCapture` | `path` (string), `width`, `height`, `error`, `message` (string) |
| `FrameUserPrompt` | `type`, `message`, `defaultValue` (string) |

## Host commands

A host command is a statement in an action that asks the host to do something, such as move focus or open a page.

```contract
component App:
  state query = ""
  action edit(text: string):
    query = text
  action clear:
    query = ""
    focus("search")
    haptic("selection")
  view:
    column(gap=8):
      input(id="search", value=query, input=edit, aria-label="Search")
      button("Clear", press=clear)
```

In the forms below, `id` is an element's `id` as a string, and square brackets mark an optional argument. **Hosts** lists the hosts whose `exact check` accepts the command. A command that Contract does not have is refused with `type-unknown-command`.

A host can accept a command and do nothing. For example, `haptic` plays only on the web and iOS. [Where built-ins run](../../@main/modules/BUILTINS.md#where-built-ins-run) lists these cases.

### Focus and selection

| Command | Does | Hosts |
| --- | --- | --- |
| `focus(id)` | Focuses an element. | All five |
| `focus()` | Brings the app's window forward. | iOS, macOS, Android, Linux |
| `blur()`, `blur(id)` | Removes focus. | All five |
| `selectText(id)` | Selects a field's text. | Web, iOS, macOS, Linux |
| `setSelectionRange(id, start, end[, direction])` | Selects a range. The direction is `"forward"`, `"backward"` or `"none"`. | Web, iOS, macOS, Linux. iOS refuses the direction. |
| `setRangeText(id, text[, start, end[, mode]])` | Replaces a range of a field. The mode is `"select"`, `"start"`, `"end"` or `"preserve"`. | Web, iOS, macOS, Linux |
| `removeAllRanges()` | Clears the selection. | macOS |

### Text and the clipboard

| Command | Does | Hosts |
| --- | --- | --- |
| `copyText(text)` | Copies text. It needs the `clipboard.write` grant. | All five |
| `format(id, command[, value])` | Formats the selection in a Markdown editor. | Web |

### Events in progress

| Command | Does | Hosts |
| --- | --- | --- |
| `preventDefault()` | Stops what the host does for the event. | All five for `press`, `keydown` and `contextmenu`. Web and macOS for `wheel`. |
| `stopPropagation()` | Keeps the event from the elements around this one. | Web, iOS and macOS for `keydown`. Web for `press` and pointer events. |

### Scrolling

| Command | Does | Hosts |
| --- | --- | --- |
| `scrollIntoView(id[, block=, inline=, behavior=])` | Scrolls an element into view. `block` and `inline` are `"start"`, `"center"`, `"end"` or `"nearest"`. `behavior` is `"auto"`, `"instant"` or `"smooth"`. | All five |
| `scrollIntoView(list, key[, row=, offset=])` | Scrolls a virtualized list to the row with this key. | All five |
| `scrollBy(id, x, y)` | Scrolls by a distance in pixels. | Web, iOS, macOS |

### Dialogs, popovers and windows

| Command | Does | Hosts |
| --- | --- | --- |
| `showModal(id)`, `close(id)` | Opens and closes a `dialog`. | All five |
| `showPopover(id[, source=])`, `hidePopover(id)` | Opens and closes a popover. `source` is the ID of the element it opens beside. | Web, iOS, macOS |
| `togglePopover(id[, source=])` | Opens a closed popover, or closes an open one. | Web |
| `openWindow(location[, reuse=])` | Opens a route in a window. It needs `routes`. | All five |
| `close()` | Closes the window. | iOS, macOS, Android, Linux |
| `hideWindow()` | Hides the window. | macOS |
| `setWindowOpacity(value)` | Sets the window's opacity, from 0 to 1. | macOS |
| `exitFullscreen()` | Leaves full screen for the app's element on the web or the window on macOS. | Web, macOS |

### Links, sharing and files

To resume an action when a reader closes a web page, use
[`openBrowser(url=link)`](../../@main/modules/PACKAGES.md#exactin-app-browser)
from `@exact/in-app-browser`. It opens Safari on iOS, a Custom Tab on Android
or a new tab on the web. On macOS it hands the link to the default browser
and returns immediately.

| Command | Does | Hosts |
| --- | --- | --- |
| `openURL(url)` | Opens an address in the browser or another app. | Web, iOS, macOS, Android |
| `openURL(url, id)` | The same, with an ID for the reply. | None yet |
| `share(title=, text=, url=, files=)` | Opens the share sheet. It needs `text`, `url` or `files`. | Web, iOS, macOS. The web refuses `files`. |
| `saveFile(id, text=, suggestedName=)` | Saves text to a file that the person picks. It needs an `fs.write` grant. | macOS |
| `saveFile(id, path, name)` | Saves a copy of a file that the app holds. | Web, in an app with [a module that picks files](../../@main/web/DATA.md) |
| `showPicker(id)` | Opens a file input's picker. | Web, in an app with a module that picks files |
| `showOpenFilePicker(id[, multiple])`, `showDirectoryPicker(id)`, `showSaveFilePicker(id, name)` | Asks for a file, a folder or a place to save. | None yet |
| `requestPermission(id, path, mode)` | Asks to read (`"read"`) or change (`"readwrite"`) a picked file. | None yet |

### Appearance and feedback

| Command | Does | Hosts |
| --- | --- | --- |
| `haptic(kind)` | Plays a haptic: `"selection"`, `"impact-light"`, `"impact-medium"`, `"impact-heavy"`, `"impact-soft"`, `"impact-rigid"`, `"success"`, `"warning"` or `"error"`. | All five |
| `setScheme(scheme)` | Uses `"light"`, `"dark"` or `"system"` colours. | All five |
| `setRootFontSize(size)` | Sets the size that `rem` follows: a number of pixels, a percentage such as `"125%"`, or `"medium"` for the host's own. | All five |
| `setMode(axis, value)` | Sets a mode that `app.forma` declares. | Web |
| `setPageZoom(factor)` | Zooms the window's content. | macOS |
| `setLocale(tag)` | Chooses a language for `t`. The choice lasts for the macOS session. A web page saves it for this app when local storage is available. Pass `""` to follow the system or browser language again. Requires string tables. | Live standalone web pages and macOS |

### Frames, canvases and games

| Command | Does | Hosts |
| --- | --- | --- |
| `postMessage(text, id)` | Sends text to a `canvas` or an `iframe`. | macOS, Android. On macOS, an `iframe` must show a local file. |
| `sendGameMessage(id, topic, payload[, reply])` | Sends a message to a game. | Web, in an app that [mounts a game](../../@main/web/GAME-INPUT.md) |
| `reload(id[, ignoreCache=true])` | Loads an `iframe` again. | macOS with a local file, Android |
| `navigate(id, url)`, `traverseHistory(id, delta)`, `stopLoading(id)` | Moves an `iframe` to a page, moves through its history, or stops it loading. | None yet |
| `captureScreenshot(id, path[, clip=])`, `openDevTools(id)` | Saves a picture of an `iframe`, or opens its inspector. | None yet |

### Media and MIDI

| Command | Does | Hosts |
| --- | --- | --- |
| `load(id)`, `fastSeek(id, seconds)` | Loads a `video` or `audio` again, or moves it to a time. | None yet |
| `requestFullscreen(id)` | Asks the browser to show an element full screen. Call it from a press. To [keep custom video controls visible](migrate.md#keep-custom-video-controls-in-full-screen-on-the-web), pass the container's ID. | Web |
| `requestPictureInPicture(id[, presentation=, title=, width=, height=])`, `exitPictureInPicture()` | Opens and closes a floating picture. The options are for an `image`. | Web for a [`video`](../../@main/web/INTERACTIONS.md#float-a-video) with a `src`, without options |
| `playSound(src[, at=, gain=, group=, playbackRate=, pan=])`, `playSounds(hits)` | Plays one or more declared sounds. | None yet |
| `setSounds(group=, gain=, playbackRate=, pan=, ramp=)`, `stopSounds([group=])` | Changes and stops sounds. | None yet |
| `requestMIDIAccess()`, `sendMIDI(output, bytes[, at=])` | Asks for MIDI devices, and sends to one. Both need the `device.midi` grant. | None yet |

### The app and its updates

| Command | Does | Hosts |
| --- | --- | --- |
| `reload()` | Starts the app again. | iOS, macOS, Android, Linux |
| `relaunch()` | Quits the app and opens it again. | None yet |
| `deliveryActivate()` | Starts the update that the app has downloaded. | iOS, macOS, Android, Linux |
| `deliveryCheck()` | Looks for an update. | None under a plain `exact check`. It needs a [build with an update channel](../../@main/modules/BUILTINS.md). |
| `observe(name[, attributes[, "warn"]])`, `observeAttributes(attributes)`, `observeError(message[, type])` | Records an event, attributes or an error for monitoring. | None yet |
| `startTrace_EXPERIMENTAL()`, `stopTrace_EXPERIMENTAL([maxBytes])` | Records how frames are drawn, and copies the result. | None yet |
