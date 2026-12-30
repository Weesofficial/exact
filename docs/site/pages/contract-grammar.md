# Contract language reference

This is the formal reference for the language of a `.contract` file in Exact, called Contract Slate v1. The chapters give the grammar, the rules the compiler adds to it, and examples that compile:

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

- A block header ends in `:`. The parser accepts a header without it (except on a `fn` block without `=`), and `exact fmt --canonical` adds it.
- Braces never make a block (`syntax-legacy-brace-block`). Braces are used only for `use { … }`, `type = { … }`, `with { … }` record updates and braced `match` expressions.
- Inside `( )` and `[ ]`, line breaks and indentation have no meaning, so an expression or a list of attributes can span lines.
- Outside them, a line that ends in `||`, `&&`, `??`, `+`, `-`, `*`, `/`, `==`, `!=`, `<=` or `>=` continues on the next line. Put a ternary that spans lines in parentheses.
- `;` can separate two items on one line at the top level and in `type`, `style`, action and declaration blocks (not between view nodes).

### Comments

`//` starts a comment that runs to the end of the line. There is no block comment. A comment inside `${…}` is refused (`syntax-template-expr`).

`/-` removes the next item from the program and still parses it. It works before a declaration, a component member, an action statement, a view node, a list item, a `use { … }` name, an `app` capability, a `type` field, a `with { … }` update, an enum case, a `match` case, a `routes`/`source`/`api`/`assert` entry, a style row, a component call argument or an attribute in parentheses. It cannot stand before an operand (`syntax-slashdash-placement`).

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

A hyphen belongs to a name only when a letter follows it. `max-size` is one name, and `max - size` is a subtraction. Before `=`, attribute names can also start with `-exact-`, `-webkit-`, `-apple-` or `--`, and `tag#id` sets an element's `id`.

These 16 words are reserved, so a state, an action or a parameter cannot use them:

`when`, `if`, `else`, `for`, `in`, `match`, `case`, `as`, `fn`, `and`, `or`, `not`, `true`, `false`, `none`, `some`

Other words, such as `state` and `view`, are keywords only where the grammar expects them. A record field, a named argument and an attribute can use any word.

### Literals

| Literal | Form | Rules |
| --- | --- | --- |
| Number | `12`, `12.5`, `1e3`, `1e-3`, `1E3` | Starts with a digit. No leading zero (`syntax-bad-number`), no leading dot, and must fit in a finite double. |
| Length, angle or time | `8px`, `-8px`, `50%`, `2s` | The unit touches the number, and the value is a string (except `ms` and `s` in a `task` duration, which evaluate to a number of milliseconds; other units there fail with `syntax-unit-mismatch`). Units: `px`, `ms`, `s`, `deg`, `rem`, `em`, `vh`, `vw`, `dvh`, `dvw`, `fr`, `ch`, `%`. Put any other unit in quotes (`syntax-unquoted-length`). |
| String | `"text"` | On one line. |
| Template | `` `Hello, ${name}` `` | On one line. Each `${…}` holds an expression whose type is a number, a string, a string enum or a bool. |
| Bool | `true`, `false` | |
| Missing value | `none` | The empty case of an option. |
| List | `[1, 2, 3]` | A trailing comma is allowed. |
| Colour | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` | A string literal, valid anywhere a string is accepted. |

A string and the text of a template take these escapes: `\n`, `\t`, `\"`, `\\`, `` \` ``, `\$`, `\u2011` (four hex digits) and `\u{1F600}` (one to six). Any other escape is refused (`syntax-bad-escape`).

`%` after a number is a unit when it touches the number and no operand follows. Otherwise it is the remainder operator, as in `n % 2`.

## Declarations

A file is a list of declarations. An app's first `component` is its root (the screen that opens), unless an [`app`](#app) declaration names another component.

```text
file        = { declaration } ;
declaration = use | type | enum | fn | data
            | source | api | collection
            | style | keyframes | theme | font | sound | timeline
            | decoration | atom | color-profile
            | app | routes | component | members | assert | preview ;
members     = "members" NAME block(member) ;
```

To split a component across files, write its [members](#components-and-actions) in a separate file under `members Name:`, where `Name` is the component's name. Load the file with `members "./path.contract"` inside the component.

Write tests (`test`) and top-level properties (`always`, `after` and `never`) in a [test file](testing.md) beside the app. A component can also declare properties inside its body.

### use

```text
use      = "use" ( names | "{" names [ "," ] "}" | "*" "as" NAME ) "from" STRING [ "by" "platform" ] NL ;
names    = use-name { "," use-name } ;
use-name = NAME [ "as" NAME ] ;
```

`use Card, Row as ListRow from "./parts.contract"` brings in declarations from another file. The specifier is a relative `.contract` path, a built-in `exact:` module (`exact:content`, `exact:motion`) or a package name. A TypeScript or JSON file cannot be imported (`contract-no-imports`): call its exports as a [source](typescript.md), or read a JSON file with [`data`](#data).

`use * as shop from "./shop.contract"` lets this file call the other file's functions, record constructors and package operations as `shop.total(cart)`. Only the names that the file calls are imported. To use a component, a style or a type name, import it by name. The alias must differ from every other name in the file, including its states and parameters and the members of its component in other files (`contract-use-shadows`, `contract-use-duplicate`).

With `by platform` at the end of the line, a build for iOS reads `parts.ios.contract` when it exists beside `parts.contract`. `parts.contract` must exist, and its path must start with `./` or `../`. Both files declare each name in the line, with the same props, callbacks, slots, parameters, results, fields and values (`contract-use-interface`). See [Use another file on one platform](contract.md#use-another-file-on-one-platform) and [Give a platform its own styles](styles.md#give-a-platform-its-own-styles).

### type and enum

```text
type          = "type" NAME "=" "{" member-field { ( "," | ";" | NL ) member-field } [ "," ] "}" ;
member-field  = NAME ":" type-expr [ where ] [ "=" field-default ] ;
field-default = [ "-" ] NUMBER | STRING | "true" | "false" | "none" | "[" "]" ;
variant-field = NAME ":" type-expr ;
enum          = "enum" NAME "=" ( cases | strings ) ;
cases         = [ "|" ] case { "|" case } ;
case          = NAME [ "(" variant-field { "," variant-field } [ "," ] ")" ] ;
strings       = [ "|" ] [ "*" ] STRING { "|" [ "*" ] STRING } ;
where         = "where" ( [ "-" ] NUMBER ".." [ "-" ] NUMBER | "!isEmpty" ) ;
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

- Build a record with its type's name and its fields, as in `Book(title="Dune", rating=4)`. Contract has no `{ … }` record literal.
- You can leave out a field that declares a default, such as `rating: number = 4`. Use a literal of the field's type, including a quoted string enum member, `none` for an option or `[]` for a list. Any other missing field is refused (`type-record-missing`).
- An enum's cases start with a capital letter and can carry typed fields (without `where`). A string enum lists quoted strings instead, and `*` marks its default.
- In one file, every type and enum needs its own name. A repeated name is refused with `type-duplicate-shape` for two types, `syntax-duplicate-declaration` for two string enums and `type-duplicate-enum` for any other pair.
- After `=` you can also indent one member per line, each with an optional leading `|`. The old headers `shape Name:` and `enum Name:` are refused (`syntax-legacy-shape`, `syntax-legacy-enum`).

### fn

```text
fn      = "fn" NAME "(" [ params ] ")" "->" type-expr [ where ]
          ( "=" ( expr NL | match-block | NL INDENT fn-body DEDENT )
          | ":" NL INDENT fn-body DEDENT ) ;
params  = param { "," param } [ "," ] ;
param   = NAME ":" type-expr [ where ] ;
fn-body = { "let" NAME "=" ( expr NL | match-block ) } ( expr NL | if-expr | match-block ) ;
if-expr = "if" expr block(fn-body)
          { "elif" expr block(fn-body) }
          "else" block(fn-body) ;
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
data = "data" NAME ":" type-expr [ where ] ( "from" STRING | "=" const-expr ) NL ;
```

`data` holds a value fixed when the app compiles, and nothing can assign it (`type-assign-const`). `from "./file.json"` reads a `.json`, `.md` or `.txt` file. After `=`, write a constant value (a literal, negative number, `!bool`, `none`, `some(…)`, list, record constructor or earlier `data` name), not a runtime calculation (`data-const-expr`).

A declaration in a component hides file-level `data` of the same name only in that component. See [Data from a file at build time](contract.md#data-from-a-file-at-build-time).

### source and api

```text
source      = "source" NAME "(" [ params ] ")"
              ( "->" type-expr | "as" ( "shape" type-expr | "remote" "X3RS" ) )
              block(source-line) ;
api         = "api" NAME block( source-line | endpoint ) ;
endpoint    = "source" NAME "(" [ params ] ")" ( "->" type-expr | "as" "shape" type-expr )
              [ block( verb-line | source-line ) ] ;
verb-line   = ( "get" | "post" | "patch" | "put" | "delete" ) STRING NL ;
source-line = ( "url" STRING
              | "socket" NAME
              | "origin" "serving"
              | "method" STRING
              | "header" STRING STRING
              | "body" "json"
              | "graphql" STRING
              | "pointer" STRING
              | "refusal" ( STRING | "none" )
              | "live"
              | "readonly"
              | "timeout" ( NUMBER | "none" )
              | "next" ( "link" | "from" STRING "query" STRING )
              | "max-pages" NUMBER ) NL ;
```

| Line | Meaning |
| --- | --- |
| `url "https://…/{id}"` | The address. `{id}` inserts the parameter `id`. An `api` can set a shared base URL, including `url "{env:NAME}"` as the entire base URL for a declared build setting (endpoints that inherit `url` can omit their body). |
| `socket book` | Sends each `send` call as a JSON message on the open WebSocket of the source `book`, which a root resource in `event_streams` must read. Add only `body json` and return `bool`. See [Subscribe to a WebSocket](../../@main/contract/reference/docs/recipes/socket-ticket.md). |
| `origin serving` | Lets `url` be a path on the server that serves the web page. A build for another host refuses it unless only the web uses the source. |
| `method "POST"` | The HTTP method defaults to `GET` for requests without a body. |
| `header "Name" "value"` | A request header. `{id}` inserts a parameter, and `{secret:name}` a stored secret. |
| `body json` | Sends the parameters as one JSON object, without any that only a `header` line names. Set a method other than `GET`, except with `socket`, which takes no `method`. |
| `graphql "query …"` | Sends a GraphQL operation by `POST` with the parameters as its variables. Omit `method` and `body`. |
| `pointer "/data"` | Reads the reply from this JSON Pointer. |
| `refusal "error"` | Checks `error` for a refusal code after `reason`. Use a JSON Pointer such as `refusal "/error/code"` for a nested code. Use `refusal none` to clear the fallback set by an `api`. |
| `live` | [Keeps the answer up to date](contract.md#keep-a-resource-up-to-date) while a resource shows it. Exact asks again on its own. |
| `readonly` | Says that a `POST` is safe to repeat and asks for no change, so that a resource can [`keep`](#resources-and-mutations) its answer. The server may still do bookkeeping of its own, such as a log entry. Exact cannot check this. The line alone never makes Exact send a request early or again. |
| `timeout 20000` | [Ends a request](contract.md#limit-how-long-a-request-may-take) that takes longer than this many milliseconds, at least 100. Use `timeout none` to clear the limit set by an `api`. |
| `next link` | Follows the next link in a served collection's `GET` response. |
| `next from "/cursor" query "cursor"` | Reads the next cursor at the given JSON Pointer and sends it as a query parameter. Use a separate `pointer` for the items. |
| `max-pages 25` | Limits a source with `next` to 25 pages. The default is 50 and the range is 1 to 1,000. |

A source that [answers `Image`](contract.md#show-a-picture-that-needs-a-header) reads a picture instead of JSON.

Only `header` can appear more than once in a source. [Resources and mutations](contract.md#resources-and-mutations) shows `source` and `api` in an app. The [server-driven UI demo](sdui.md) declares a source with `as remote X3RS`. On the web, [mount the screen with a script](server-driven-ui.md#draw-the-screen). The declaration alone does not fill a `remote-surface`.

### collection

```text
collection = "collection" NAME ":" NAME
             ( "key" key ( "origin" | "from" call ) [ block(clause) ]
             | [ ":" ] NL INDENT "key" NAME NL { clause } DEDENT ) ;
key        = NAME | "(" NAME "," NAME ")" ;
clause     = "order" ( "(" ( NAME [ "asc" | "desc" ] | NAME "," NAME ) ")" | "served" ) NL
           | "partition" "account" "keep-sealed" NL
           | NAME "from" STRING NL ;
```

A collection is a set of records of one type, each found by its key. With `origin`, or with the indented form, the app creates the records. With `from source()`, a server does, and the collection must set an `order`.

- Composite keys (`key (a, b)` with `order (a, b)`) and `order served` are for `from` collections only. `desc` is for `origin` collections only; a `from` collection's `order (…)` matches its key ascending.
- `partition account keep-sealed` keeps each signed-in account's records apart. Only an `origin` collection takes it.
- `title from "/meta/title"` reads a field from another place in the reply. Only a collection with `from` takes it.

An `origin` collection has one string key. A served collection can use a two-field key. An app declares at most one collection, and not every host accepts one. See [Keep records in a collection](data.md#keep-records-in-a-collection).

### style

```text
style        = "style" NAME block(style-line)
             | "style" NAME "=" NAME "with" block(style-line)
             | "style" NAME "(" style-params ")" block(style-line) ;
style-params = NAME ":" type-expr { "," NAME ":" type-expr } [ "," ] ;
style-line   = row | style-state | part | media ;
row          = NAME "=" value { NAME "=" value } NL ;
style-state  = [ "&" ] ":" ( "hover" | "active" | "focus-visible" | "disabled" | "checked" | "destructive" | "has(:active)" ) block(row)
             | ":" ( "hover" | "active" ) "::slider-thumb" block(row) ;
part         = "::" NAME block(row) ;
media        = "@media" "(" ( "min-width" | "max-width" ) ":" NUMBER [ "px" ] ")" block(media-line)
             | "@media" "(" "prefers-reduced-motion" ":" "reduce" ")" block(media-line)
             | "when" "env" "." "reducedMotion" block(media-line) ;
media-line   = row | part | [ "&" ] ":" ( "active" | "disabled" | "checked" | "destructive" ) block(row) ;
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

- Apply a style with `class=Card`, choose among up to 16 with ternaries, or compose styles in order with `style=[Card, wide ? Wide : none, Inset(amount)]`. `none` applies no style. An element's own attributes win over its class or style list.
- `style Child = Base with:` copies `Base` and changes some rows. Neither can have parameters. Instead, put only the added rows in a style of their own and apply both, as in `style=[Base(active), Child(active)]`.
- A style with parameters can compute its rows. Apply it with `style=Inset(amount)` or inside `style=[…]`.
- The rows in a plain style are literals (plus unquoted `animation-timeline=Name` for a declared `timeline`).
- `@media` widths take a nonnegative pixel number (`600px` or `600`); other units are refused (`syntax-media-unsupported`). `:hover` and `:focus-visible` cannot go inside `@media` (`lower-media-state-literal`), and neither can `:has(:active)` (`lower-state-literal`).

[Style parts and states](#style-parts-and-states) lists the names that `::` and `:` accept and the hosts that draw them.

### keyframes

```text
keyframes = "keyframes" NAME block(stop) ;
stop      = ( "from" | "to" | NUMBER "%" ) { "," ( "from" | "to" | NUMBER "%" ) } row ;
```

Use one with the `animation` attribute, as in `animation="Fade 1s"`. Percentages run from `0%` to `100%`. The rows take literals or constant palette calls (such as `accent()` or `tone(…)`), never booleans.

### theme, font, sound and other resources

```text
theme         = "theme" block( NAME "=" STRING NL ) ;
font          = "font" STRING ( "=" STRING NL | block(face) ) ;
face          = NUMBER [ NUMBER ] [ "italic" ] "=" STRING NL ;
sound         = "sound" STRING NL ;
timeline      = "timeline" NAME NL ;
decoration    = "decoration" NAME ( row | block(row) ) ;
atom          = "atom" NAME [ row ] [ INDENT { row | style-state } DEDENT ] ;
color-profile = "color-profile" "--" NAME row ;
```

- `theme` names colours for the app. [Name colours, lengths and modes](forma.md) covers `app.forma`, which does more.
- A `font` names a TTF or OTF file. A face starts with its whole-number weight (`1` to `1000`), or the lighter and heavier ends of a variable font's weight range (`syntax-font-weight`).
- `sound` registers a WAV file under `assets/` (16-bit int or 32-bit float PCM, 1 or 2 channels, 8 to 96 kHz, up to 10 seconds).
  On the web, iOS, macOS and Android, declare `sound "assets/kick.wav"` and call `playSound("assets/kick.wav", group="drums")` on a press. A new hit in the group ends the previous one when it starts. Omit the group to let hits overlap.
  For a lesson chime in a music app, keep `"audio_session": "playback"` in `app.json` and call `playSound("assets/chime.wav", session="ambient")` after declaring the file. On iOS the chime follows the silent switch and mixes with other apps. iOS skips the chime if an instrument, audio or video holds playback when the chime is due. An instrument that starts at the same time wins. Starting one during a chime ends that chime and leaves later chimes scheduled. On Android, macOS and the web the option leaves playback unchanged. `playSounds(hits)` uses the app’s policy.
  In a drag action, `setSounds(group="drums", playbackRate=x)` changes pitch without restarting the clip. Gain ranges from 0 to 1, rate from 0.25 to 4, and pan from −1 to 1. Waiting hits take changes immediately.
  `playSound("assets/rain.wav", group="rain", loop=true)` repeats the clip without a gap. It ends on `stopSounds(group="rain")`, on a new hit in its group, or when the person leaves the page that started it. A sheet that opens over the page does not end it.
  An app can have 32 sounds playing and 256 waiting. Further hits are dropped, as are hits that a browser blocks and hits that are ready more than 100 ms late (250 ms on Android). A loop counts until it ends. On iOS, `audio_session` in `app.json` decides whether sounds follow the silent switch and mix with other apps. On Android it decides whether other apps' audio stops for a sound, and leaving the app ends every sound. On iOS a loop goes on when the person returns.
  Linux and Windows refuse `sound` declarations and these commands, as do iOS and macOS apps with `surfaces`, `worlds` or a `collection`. On iOS, a `canvas` drawer also rules out sounds.
  The prebuilt hosts that `exact build ios` stamps lack a sound player. `exact dev ios` plays sounds. An app that also uses a Swift or Rust provider needs a CLI [built from an Exact checkout](platforms/ios.md#link-the-whole-app-from-a-checkout). On a Mac with Xcode, that CLI [links the whole app](platforms/ios.md#build-the-app) with its sounds. Run `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` and sign the device app separately. Leave out `--host-pack` and `--profile app-drop`.
  Installed Android toolchains refuse sounds too, so build the Android app from a source checkout or [install the audio module](../../@main/modules/AUTHORING.md#schedule-short-sounds).
- `timeline Beat` names an animation clock. The compiler reads `animation-timeline=Beat` as `-exact-clock(Beat)`. Every host refuses that clock. The web accepts [CSS scroll and view timelines](../../@main/web/ELEMENTS-AND-STYLES.md) such as `animation-timeline="--feed"`, `animation-timeline="scroll()"` and `animation-timeline="view()"`.
  - On iOS and macOS, use [`animation-timeline="view()"`](motion.md#follow-one-scroller-or-one-element) to follow the animated view through its nearest scroller. To animate a child as its card moves through the scroller, set `view-timeline="--card y"` on the card and `animation-timeline="--card"` on the child. To follow the scroller’s offset, give it a name with `scroll-timeline="--feed y"` and set `animation-timeline="--feed"` on the animated view.
  - To [follow a drag](motion.md#follow-a-drag) on the web, iOS, Android, macOS and Linux, put `-exact-drag-timeline="--grade x"` on an element that its own `gesture` moves along that axis. Then set `animation-timeline="--grade"` and an `animation-range` of two lengths, such as `"0px 64px"`, on another element.
- `decoration` [colours a range](#decorations) in a `text` or a field on the web, iOS and macOS, and in a field on Android and Linux.
- `atom` shows part of a text as an inline label. On iOS and macOS a [`textarea` or a Markdown `text`](#atoms) draws it, and on Android a plain `textarea` or a Markdown `text`. So does the web, in a [`textarea`](../../@main/web/DATA.md#edit-plain-text-with-mentions) or a [Markdown `text`](../../@main/web/DATA.md#open-something-from-a-label-in-a-message). It takes `prefix="@"`, or `link="user:"` or `link="relative"` with `markup="markdown"`, and an optional `role` of `"button"`, `"link"` or `"none"`. The web takes an atom's colours from `atomFaces` and refuses style rows on the declaration.
- `color-profile` registers an ICC profile with `src="assets/…"` and optional `rendering-intent` (`"relative-colorimetric"`, `"absolute-colorimetric"`, `"perceptual"` or `"saturation"`).

### decorations

On the web and in standalone iOS and macOS apps, use `decorations` to highlight a match in a `text`. Give the `text` one string. It can be selectable. Use the string after Markdown formatting and before `text-transform` for both `value` and the offsets. Here the highlight covers “quick”. The four asterisks take no space in the count.

```contract
decoration found background-color="#ffe08a"

component App:
  derive line = "The quick brown fox"
  derive matchSpan = TextDecorationSpan(name="found", start=4, end=9)
  view:
    text "The **qui**ck brown fox" markup="markdown" decorations=TextDecorations(value=line, spans=[matchSpan])
```

On iOS and macOS, use horizontal text with the default text renderer. Vertical text and the Tier-2 glyph renderer refuse highlights.

The web, Android, iOS, macOS and Linux also take `decorations` on a plain `textarea` and on an `input` whose `type` is `text`, `search`, `email`, `url` or `tel`. Android, iOS and macOS need a standalone app. The field needs both `value` and an `input` handler. A `decoration` names the paint. Pass `decorations` the text you used to find the ranges and a list of spans. Here the handler saves each edit so the first mention grows as you type, up to the next space.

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

Use `color` and `background-color` for the text and its background. On Android, iOS, macOS and Linux, replace a colour from a declared `color-profile` with an sRGB value or a `light-dark` pair. Later spans win for each colour they set. To use `background-color="currentcolor"`, set an explicit `color` on the same decoration. An `unset` colour leaves that part of the range unchanged, as do `color="inherit"` and `color="currentcolor"` for the text.

Use `text-decoration-line="underline"`, `"line-through"` or `"underline line-through"` to add lines. Overlapping lines combine. A span with `"none"` adds no line and leaves the others in place. Omit `text-shadow` or set it to `"none"`.

On the web, in standalone iOS, macOS and Android apps and on Linux, `font-style` and `font-weight` change the letters of a range in a `textarea`, for example to set the comments of a source text in italics. Write a weight as its number.

```contract
decoration comment color="#15803d" font-style="italic"
component App:
  state source = "let x = 1;\n// note"
  derive slashes = source.indexOf("//")
  derive start = slashes < 0 ? source.length : slashes
  derive line = source.slice(start).indexOf("\n")
  derive end = line < 0 ? source.length : start + line
  action typed(value: string):
    source = value
  view:
    textarea value=source input=typed aria-label="Source" font-family="monospace" decorations=TextDecorations(value=source, spans=[TextDecorationSpan(name="comment", start=start, end=end)])
```

The text wraps with the letters it shows, and the caret follows them. The value stays a string, and its offsets, undo and copied text are those of the plain source. A browser without [`contenteditable="plaintext-only"`](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Global_attributes/contenteditable) keeps the ordinary `textarea` and its one font. A `text` or an `input` refuses both font properties. Remove them from the decorations in scope to keep the colours.

For a bundled font, declare the italic and bold files in the same family as the field. Native text areas choose a matching face at the field's size. If the family lacks that face, the host uses the closest available face. The system may simulate bold or italic, or the letters may look unchanged.

The paint leaves the text, the caret, undo and the clipboard unchanged. Until your handler returns new ranges, each range stays on its characters. A keyboard can temporarily hide the paint during composition. The web, Android and Linux keep it visible. On Android, a selection hides the backgrounds under it.

On the web, the colours and lines need a browser with the [CSS Custom Highlight API](https://drafts.csswg.org/css-highlight-api-1/) and, in a field without `font-style` or `font-weight`, `createValueRange`. In any other browser the field shows its plain text and works as usual.

Windows refuses `decorations`, and Android and Linux refuse them on a `text`. On Linux, an app with Rust queries, live activities or signed updates refuses them too. A Markdown editor and a `text` or field with `atoms` have paint of their own, so they refuse it everywhere.

### atoms

In a standalone iOS, Mac or Android app, a `text` with `markup="markdown"` can show a link or a token as a pill with an icon and a label of its own. A `textarea` can too, on Android one without `markup="markdown"`. Name the declared kinds in `atoms`, and pass `atomFaces` one record for each token that needs more than the link's text.

```contract
atom rank link="rank:" padding-inline="0" background-color="transparent" -exact-icon-size="0.9em" gap="0"

component App:
  state rank = "1"
  derive faces = [AtomFace(source="[1](rank:key)", label=rank, icon="symbol:checkmark", title="", color="", backgroundColor="", direction="", ariaLabel=`Rank ${rank}`)]
  view:
    text "Food [1](rank:key)" markup="markdown" atoms="rank" atomFaces=faces
```

| `AtomFace` field | On iOS, macOS and Android |
| --- | --- |
| `source` | The whole token as the Markdown writes it. Equal tokens share a face. |
| `label` | The text in the pill. `""` keeps the link's own text. |
| `icon` | An image source, or `""` for none. A symbol takes the label's colour. A picture keeps its own colours, and the pill holds its place while it loads. |
| `color`, `backgroundColor` | An sRGB colour, a `light-dark()` pair or a theme colour that no mode or run-time dial changes. `""` keeps the declaration's colour. |
| `direction` | `"ltr"`, `"rtl"` or `""` for the direction of the line. |
| `ariaLabel` | What a screen reader reads in place of `label`. |
| `title` | Not used. |

A link with a declared scheme is a pill even without a face, so `atomFaces=[]` is enough for it. A `prefix` token and a `link="relative"` link need one.

The declaration takes `color`, `background-color`, `border`, `border-radius` in px, `text-decoration-line`, `padding-inline`, `gap` and `-exact-icon-size`. All three hosts refuse `outline` and do not use `:hover` or `:checked`.

A line can break before or after a pill but not inside it. A pill wider than its line shortens its label. Copying from a text with `user-select="text"` gives the Markdown source of each pill on iOS, macOS and Android, and its label on the web. On those three hosts a selection takes a pill whole.

In a `textarea` on iOS, macOS and Android the value stays the source. An arrow key passes a pill in one step. Backspace selects a pill, and a second Backspace deletes it. The pill stays while you edit the paragraph around it.

For a field in which only the tokens are special, such as a list of recipients, leave out `markup`. Android draws pills only in such a field. `*word*` and `# ` then stay as typed, and a `prefix` token is a pill. Links need `markup="markdown"`.

```contract
atom mention prefix="@"

component Recipients:
  state to = "@ada and *you* "
  action edit(v: string):
    to = v
  view:
    textarea value=to input=edit atoms="mention" atomFaces=[AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")] aria-label="To"
```

#### Press a pill

`atompress` runs an action when a person presses one of the element's pills: a `text` on the web, iOS, macOS and Android, or a `textarea` on the web, iOS and macOS. It needs `atoms` on the same element. The press does not reach a `press` around the text.

```contract
atom who link="who:"
atom tag link="tag:" role="none"

component App:
  state open = ""
  state draft = "Ask [Sam](who:1) about [new](tag:7)"
  action pressed(e: AtomEvent):
    open = e.href
  view:
    column:
      text "By [Sam](who:1)" markup="markdown" atoms="who" atomFaces=[] atompress=pressed
      textarea bind=draft markup="markdown" atoms="who tag" atomFaces=[] atompress=pressed aria-label="Message"
      text open
```

The [`AtomEvent`](#event-records) names the pill. `kind` is its declaration and `source` its whole token. `href` is the link's address as the Markdown writes it, or `""` for a `prefix` token. `start` and `end` are the token's place in the Markdown when the person pressed, in UTF-16 units. A press opens nothing by itself, also not a web address. Call `openURL(e.href)` or go to a page in the action.

The `role` of the declaration decides what a pill is. With `role="button"`, which it has when you leave `role` out, or `role="link"`, a person can press it, and VoiceOver reads it as a button or a link of its own. TalkBack lists each of these pills by name among the actions of its text, or of the `button` or the outer `text` that it is in. With `role="none"` it cannot be pressed. Give that role to a pill that only shows something.

In a field a press leaves the selection and the focus as they are. For a pill that a person can remove, put the button beside the field: a pill has no part of its own to press. In a `text` on macOS, Tab stops at each of these pills where it [stops at a button](accessibility.md#focus), and Return presses one. Space also presses one whose role is `"button"`.

iOS, macOS and Android refuse `atoms` without `atomFaces`. Android also refuses both on a `textarea` with `markup="markdown"` or `atompress` and in an app whose text needs `text-wrap="balance"`, `text-align="justify"` or `overflow-wrap="anywhere"`. Linux and Windows refuse them everywhere. An app that uses `atomFaces` also links the image loader, because an icon can be a picture.

### routes

```text
routes      = "routes" NAME [ field { field } ] block( route | redirect ) ;
route       = [ "tab" ] NAME STRING [ route-query ] [ "split" ] [ present ]
              ( NAME { field } | { field } [ NAME ] )
              [ block( route-query NL | field { field } NL | guard | route | redirect ) ]
            | "notfound" [ NAME ] { field } ;
present     = "modal" | "fullscreen" | "modal-on-compact" | "modalOnCompact" | "inspector" ;
route-query = "?" param-q { "&" param-q } ;
param-q     = NAME [ ":" route-type ] [ "identity" ] [ "=" literal ] [ "identity" ] ;
route-type  = "string" | "uint" | "int" | "bool" | NAME ;
field       = ( NAME | "android.detents" ) "=" value ;
guard       = "when" expr "else" "redirect" NAME NL ;
redirect    = "redirect" STRING "->" NAME [ "status" "=" NUMBER ] NL ;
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

- The `routes` header takes optional `back="back"` (back action name), `shell=Component` and `pending=Component` (default guard pending component).
- `:id` in a path is a parameter, and the route's component takes it as a prop of the same name. It is a `string` unless you type it as `uint`, `int`, `bool` or a unit enum (one without payload fields): `/item/:id: uint`.
- A `number` or `Id<Book, number>` prop requires a `uint` or `int` parameter. A `bool` prop requires a `bool` parameter. A `string` or `Id<Book>` prop takes the decoded text of any parameter, including an enum. Use `formatId(id)` to display either kind of ID. A route always passes a value, so the prop cannot be optional. A mismatch gives `route-param-type`.
- An indented route opens on top of the one above it. Repeat the parent's parameters with their types, as `edit` does.
- `search "/search" ?q: string = "" Search` declares a query parameter that supplies the `q` prop. Separate two with `&`. Give path and query parameters distinct names. The `: type` is optional (defaults to `string`), and `identity` marks a parameter that identifies the screen visit.
- The default must match the query parameter's type, even on a route without a component. For a non-string parameter, `""` can mean missing only when a `string` or `Id<Book>` prop reads that query.
- If no parameter has the same name, the outlet supplies `url` and `visitId` as text and `entry` as an `Entry`.
- `when signedIn else redirect login`, indented under a route, is its guard. A route has at most one. Query, field and guard lines come before the indented routes (`syntax-route-clause-order`). The target route cannot require path parameters or query parameters without defaults (`route-guard-target-params`). If it has a query named `next`, that query receives the refused address and must be a `string` (`route-guard-next-type`). Guards cannot redirect in a cycle (`route-guard-cycle`), unless two of them are opposites, such as `signedIn` on `diary` and `!signedIn` on `login`, which can then redirect to each other. An opposite that reads the router does not count, because each redirect changes the router. Also, guarded routes cannot use `render=build` or `render=cached` (`route-guard-static-render`).
- A guard sees the state at the end of an action. An action can sign the user in and open the guarded screen, in either order. A guard that reads `top(nav)` sees the screen that opens.
- A tab that refuses a person from the start leaves the open screen alone until the person selects it. If the guard has let the person in and then refuses, the redirect opens at once, also when the tab is not the open one.
- While a guard waits for an answer, the `pending` screen shows in place of the `outlet`. A view without an `outlet` shows it in place of everything inside its root element, but only while the guard of the open screen waits.
- In an `outlet`, a screen that its guard refuses draws nothing and makes no request, also behind a modal login screen or in a tab that is not open. This needs a guard made of names, fields, literals, comparisons, `&&`, `||`, `!` and `?:`, the same in the derives it reads. Do not give a name that the guard reads to a loop or match variable of the root view or to an action parameter of another component, and declare no function named `top`. Any other guard, such as one that calls a function, computes a number, or reads the router in a derive or for more than `top(nav)`, still chooses the screen, but the refused screen can keep its view and its requests there.
- A guard chooses the screen and protects no data. The published files of a web app contain the text of guarded screens, so your server must check who asks before it sends an answer. The browser hides a guarded screen until the guard is asked, but shows it when JavaScript is off.
- A `redirect` can capture typed path parameters (`redirect "/old/:id: uint" -> item`) and can appear nested under a route. Its status is 301, 302, 307 or 308, and 302 unless you set it.

Run `exact check web` for your routes.

A route line takes these fields:

| Field | Values | Meaning |
| --- | --- | --- |
| `render` | `client`, `build`, `cached`, `request` | Defaults to `client`. Use `build` to prerender pages. The static web publisher emits a shell for an open route even with `cached` or `request`. The browser renders the requested URL. |
| `activate` | `idle`, `never`, `interaction` | When the web page starts its script. |
| `paint` | `settled`, `boot` | Defaults to `settled`. `boot` requires `render=cached` or `render=request`. Neither option enables server rendering. |
| `pages` | A `string[]` expression or external `source` call | The parameter values to make pages for. Requires a route with exactly one path parameter (`type-route-pages`); needed for `render=build` and refused on `render=client`. |
| `scroll` | A string or template (referencing `id`) | The ID of the element that scrolls for the screen. |
| `restore` | A resource declared in the route's component | The local resource whose answer a returning window waits for on iOS and iPadOS 27 and later. |
| `window` | `current`, `reuse`, `single`, `new` | The window that opens the route. |
| `handoff` | `true`, `false` | Whether iOS offers the open page's web address to the person's other devices through Handoff. |
| `pending` | A component | Drawn while a guard waits for an answer. |
| `detents` | `"medium"`, `"large"`, `"fit-content"`, a height or a percentage, separated by commas or spaces | The heights where a modal rests. |
| `android.detents` | A second list of detents | Overrides `detents` on Android. Supply both lists. |
| `sizing` | `"form"`, `"page"` | The size of a modal on a large screen. |
| `width` on a form | A positive number literal | The preferred width in points on iOS and macOS or CSS pixels on the web. Omit it on other hosts. |
| `undimmed` | A quoted string that occurs exactly once in each detent list | The largest detent that leaves the screen behind it undimmed. |
| `edgeAttached`, `scrollExpands`, `widthFollowsPreferredContentSize` | `true`, `false` | How a modal attaches, grows and sizes itself. |
| `width`, `minWidth`, `minPane`, `maxPane` | A whole number | The pane widths of a `split` route. Set `minPane` and `maxPane` together. |
| `empty` | A component | Drawn in the second pane of a `split` route before a child opens. |

`detents`, `sizing` and the sheet options need `modal` or `modal-on-compact`. An `inspector` route also takes `detents`, and needs a parent route. See [Routes and overlays](contract.md#routes-and-overlays).

Use `lookup "/lookup" modal detents="medium large" -exact-sheet-placement="trailing"` to keep the leading side visible when space allows. Choose `leading`, `center`, `trailing` or `automatic`. The edges follow the writing direction. iOS 27 and later decide where the sheet fits. Earlier versions keep automatic placement. The web applies the preference from 840 pixels wide. Omit it on other hosts.

On iOS, put `-exact-detent-change=recordStop` on the sheet’s keyed root. The action `action recordStop(stop: string):` receives the declared word when the sheet opens and whenever the selected stop changes. Dragging leaves `navigationSelectedDetent` unchanged.

Use `results "/results" modal sizing="form" width=640 detents="fit-content"` to fit the height to the text at the width the form gets. Compact presentations use the available width. On macOS, resizing the sheet by hand takes precedence over the preference.

Write `article "/articles/:id" Reader restore=position` to hold restoration until `position` answers, such as a saved reading position. On iOS and iPadOS 27 and later, a returning window waits up to one second, except in an app with an account collection. The web, macOS, Android, Linux and Windows accept the field and do not wait. The resource must call a `read` of an app module (`local/name`) that declares no network grants, and cannot use `when`, `for`, `pages` or `keep`.

On iOS, write `article "/articles/:id" Article handoff=true` to let a person continue an article on another device. Set `app.origin` in `app.json` to your site's HTTPS origin without a path, such as `"https://example.org"`. Handoff offers the page's address on that site.

Only the routes with `handoff=true` are offered. Leave it off pages with private addresses. The web, macOS, Android, Linux and Windows refuse `handoff=true`, so omit it from routes that you also build for another host. An app with a `collection` cannot use the field, even as `handoff=false`.

### component

A `component` holds state, actions and a view. [Components and actions](#components-and-actions) gives its grammar.

### app

```text
app        = "app" NAME [ "uses" "[" [ capability { "," capability } [ "," ] ] "]" ] NL ;
capability = "http" "(" STRING ")" | "routes" | "timers" | "storage" | NAME ;
```

`app App uses [http("https://api.example.com"), timers]` names the root component (reordering it ahead of earlier components; an unknown component fails with `syntax-app-unknown-root`) and states what the app may use. Omitting `uses […]` declares an empty capability list. Built-in named capabilities are `audio`, `camera`, `clipboard`, `files`, `haptics`, `midi`, `open-url`, `share`, `wakelock` and `window`, plus any declared module name (an unknown name fails with `analyze-unknown-capability`). The compiler refuses a use that the list leaves out (`analyze-undeclared-capability`).

### assert and preview

```text
assert   = "assert" expr [ "===" expr ] NL
         | "assert" NAME "(" [ named-args ] ")" block( "do" NAME [ "(" [ args ] ")" ] NL | "expect" expr [ "===" expr ] NL ) ;
preview  = "preview" STRING [ "(" [ named-args ] ")" ] [ ":" ] NL INDENT [ provide ] node DEDENT ;
provide  = "provide" block( NAME "=" expr NL ) ;
named-args = NAME "=" expr { "," NAME "=" expr } [ "," ] ;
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

An `assert` runs when the file compiles. A false top-level assertion fails with `assert-failed`, a false `expect` in a component scenario fails with `assert-state-failed`, and a type mismatch fails with `type-assert-mismatch`. `===` is valid only in `assert` and scenario `expect` lines. `assert Component(…)` names an uppercase component with `prop=expr` arguments (no positional arguments), and `do action` can omit `()`.

A `preview` shows one root node. An optional `provide:` block supplies values to that node. The options are `width`, `height` and `text-scale` (positive numbers), `scheme` (`"light"` or `"dark"`), `reduced-motion` (a boolean) and `now` (milliseconds since the epoch). On [macOS](platforms/macos.md#run-the-app) and the [iOS Simulator](platforms/ios.md#seed-a-swift-preview), `setup="words/threeWords"` seeds a private folder for Swift providers. Run `contract previews app.contract --verify` to check the preview. It reports unknown options as `preview-unknown-option`.

## Components and actions

A component is a header, then sections and members in any order, with one `view`. The first component in the app's file is the root unless an [`app`](#app) declaration names another component. The root takes no props (`analyze-root-props`).

```text
component  = "component" NAME [ "(" header { "," header } [ "," ] ")" ] block( section | member ) ;
header     = param [ "=" expr ] | "@" NAME [ "?" ] [ ":" "view" ] ;
section    = "props" block( param [ "=" expr ] NL )
           | "in" param [ "=" expr ] NL
           | "event" NAME "(" [ action-param { "," action-param } [ "," ] ] ")" NL
           | "bind" NAME "=" NAME NL
           | "slot" ( [ NAME ] NL | block( NAME [ "=" expr ] NL ) )
           | "provide" block( NAME [ "=" expr ] NL )
           | "inject" block( NAME ":" type-expr [ "=" expr ] NL )
           | "fragment" NAME [ "(" [ frag-param { "," frag-param } [ "," ] ] ")" ] block( node )
           | "chrome" block( chrome-row NL )
           | "parts" block( NAME ":" NAME { NAME } NL )
           | "params" block( NAME ":" NAME "=" STRING { NAME "=" ( STRING | NUMBER ) } NL )
           | "members" STRING NL
           | "requires" expr NL
           | ( "always" | "after" | "never" ) ...
           | "view" block( node ) ;
frag-param = NAME [ ":" type-expr ] ;
chrome-row = ( "title" | "tab-bar" | "bar" ) "=" expr | "scroll-edge" "=" "primary" ;
member     = state | derive | query | resource | mutation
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

- Give a prop a default of its declared type to make it optional. A default can use file-level `data`, functions and enum cases. Pass values that depend on other props or state at the use site. The only default of an `action` prop is `noop`, an action that does nothing, as in `closed: action(string) = noop`. With this default, a bare `action` means `action()`, which takes no arguments. An `event` and an injected action take no default. A use that leaves out a required prop is refused (`syntax-missing-prop`).
- `in label: string` and `event chosen(name: string)` (or `event chosen(string)`) declare one prop each, on their own lines. An `event` is a prop that takes an action.
- `style: sizing?` lets a use set the component's size with `style=[Name]`. The component writes `style=[style]` once, on its one outer element. See [Size a component where it is used](styles.md#size-a-component-where-it-is-used).
- `slot` accepts the unnamed nodes indented under a use, and `children` draws them. A component that has only named slots refuses unnamed nodes (`syntax-no-slot`). A component has at most one unnamed `slot`. A [`slot:` block](contract.md#let-a-group-own-the-selection) lists values and actions that components in that content can read with `inject:`.
- `@footer: view` (or `@footer`) requires a fill at every use (`type-missing-slot`). Write `@footer?: view` or put `slot footer` on its own line to allow omission. A route cannot fill a named slot.
- Draw each declared slot in the component’s view with a placeholder such as `@footer` (`type-undrawn-slot`).
- Put `@footer:` directly under the use. For a conditional fill, write `@footer when shown:`. Indent content under either form, even for an optional slot. A bare `@footer` under the use goes to `children`. To forward a slot, put its placeholder inside the fill. The compiler refuses unknown names (`type-unknown-slot`) and misplaced fills (`type-misplaced-slot`).
- `provide:` supplies a value to components below it. An `inject:` row reads the nearest binding by name. A default such as `compact: bool = true` applies only when no binding supplies that name.
- In `component WordField(value: string, edit: action(string))`, declare `bind value = edit` to let the caller write `WordField(bind=draft.front)`. This passes `draft.front` as `value` and supplies an `edit` action that updates the field.
- `params:` rows accept optional `range`, `step`, `control`, `options`, `label`, `help`, `group` and `priority` fields.
- Data goes down as props and comes back through actions. Two-way bindings (`in-out`) and `out` members are refused (`syntax-no-two-way-binding`, `syntax-no-out-member`).

### State and derived values

```text
state  = "state" NAME [ ":" type-expr [ where ] ] "=" expr [ "persist" | "restore" ] NL ;
derive = "derive" NAME "=" expr NL ;
query  = "query" NAME "=" "from" NAME "in" expr [ "where" expr ]
         [ "order" "by" expr [ "asc" | "desc" ] ] [ "limit" expr ] NL ;
```

`query` clauses (`from`, `where`, `order by`, `limit`) can continue on indented lines.

Write the type of a state when its first value does not say it, as in `state items: string[] = []`. Otherwise the compiler infers it from the value and the actions that write it.

`persist` asks the host to [keep a value across launches](data.md). Only the root's state takes it (`type-persist-child`). It accepts a number, string, bool, string enum or ID, a record of accepted types, or an option or list of those (`type-persist-type`).

`restore` keeps a value [with its window or browser tab](data.md#keep-a-value-with-its-window) instead, as in `state selection = "" restore`. Only the root's state takes it (`type-persist-child`). A state takes `persist` or `restore`, not both (`syntax-state-storage`).

`restore` accepts a number, string, bool, string enum or ID, or one option or list of those. It refuses a record, a list of lists and an optional list (`type-persist-type`).

`exact check windows` refuses `restore` (`lower-window-restore`), and so do a tvOS build and the Contract of a watch app. Use an ordinary state there.

### Resources and mutations

```text
resource = "resource" NAME "=" call
           [ "for" NAME "in" expr [ "key" "=" expr ] ]
           [ "with" expr { "," expr } ]
           [ "pages" NAME ":" type-expr "next" ( NAME | "(" NAME "," NAME ")" ) "=>" expr "limit" NUMBER ]
           ( "when" expr options [ "keep" ]
           | options [ "keep" [ "when" expr ] | "when" expr [ "keep" ] ] ) NL ;
options  = [ "as" ( "shape" type-expr | "remote" "X3RS" ) ]
           [ "else" ( "empty" "(" [ named-args ] ")" | call ) ]
           [ "transient" ] ;
mutation = "mutation" NAME [ "as" ( "shape" type-expr | "remote" "X3RS" ) ] [ "queue" | "parallel" ]
           [ "refreshes" NAME { "," NAME } ] [ "then" NAME ]
           [ "on" "failed" "(" NAME ")" block( statement ) ] ;
```

The clauses of a mutation, and the clauses of a paginated `resource`, can also go on indented lines under it.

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
| `with a, b` | Passes these values as further arguments. A change asks again even at the same address. While the same request shows as pending, it finishes first. One or more changes during that read trigger one more read with the latest values. A change replaces a quiet poll immediately. |
| `for x in xs key=x` | One request for each item. It excludes `with`, `when` and `else`. |
| `pages … limit N` | Reads a list page by page, up to `N` pages. `more` asks for the next one. It excludes `with`, `else`, `keep` and `for`. |
| `else empty(…)`, `else source(…)` | The value until the first answer: a zero record with optional field overrides (`empty(field=val)`), or a fallback source call. |
| `keep` | Keeps the last answer for the next launch, to show while a new one is on its way and without a connection. A `when` that turns false takes it off the screen, as without `keep`. The paragraphs below the table say where this works and what deletes the answer. |
| `transient` | Leaves the answer out of the cache for the next launch. |
| `queue`, `parallel` | Sends a mutation's requests one after another, or all at once. Without either, a new `send` replaces the one in flight, and `saved = none` cancels it. A reply to a cancelled send is dropped. |
| `refreshes a, b` | Asks these resources of the same component again after a reply or a failure. Another component's resource with the same request [keeps its answer](contract.md#refresh-a-page-from-its-sheet). |
| `then act` | Calls the action after a success. The action can take the answer, as in `action act(r: Saved)`. It gets the answer that ran it, also when `saved` has changed since. Several mutations with the same answer type can share one action. On a `parallel` mutation the action must take the answer, and `act(reply, id)` also receives the key of its send. |
| `on failed(e):` | Runs once per accepted failure on a later turn. A retry leaves `e` unchanged. Here `saved = none` clears only that failure and leaves a newer send alone. |
| `on failed(e, id):` | Also receives the key of the send that failed, on a `parallel` mutation whose sends have `key=`. |

The web, iOS, macOS and Android store the answers of `keep`. `exact check` accepts `keep` for Linux and Windows too, but an app without `partition account` stores no answers there. On the web only a release build (`exact build web --release`) stores them, and none in an app with an `auth` block.

`keep` works on a resource of the root component whose source only reads: a `GET`, a GraphQL query, or a `POST` that says `readonly`. The next launch must know the request before any answer arrives. So the arguments and the `when` can read literals, the router, `persist` states and other resources that say `keep`, but not `current(…)` or a state without `persist` (`lower-resource-keep-identity`). [Show rows without a connection](contract.md#show-rows-without-a-connection) has an example.

A stored answer shows only for the same request, with the same arguments, address, headers and body. An answer 401 or 403 to any request with `keep` deletes all stored answers, or with `partition account` its own, and the refused resource shows its first value again. An answer with `Cache-Control: no-store` or `Vary: *`, or over the size limit, also deletes it and is not stored itself. In an app without `partition account`, [`reset(nav, …)`](sign-in.md#show-screens-only-to-signed-in-people) deletes every stored answer. One answer can take 256 KiB, and all together 512 KiB.

In `send archived = archive(id) key=id`, the key names one send of a `parallel` mutation. `pending(archived, id)` is true until the last send with that key ends. The key is a string, number or bool, and every send to the mutation supplies one of the same type. It is not part of the request.

### Tasks

```text
task     = "task" NAME gate block( timer ) ;
gate     = "mount" | "when" expr [ "key" "=" expr ] | "key" "=" expr ;
timer    = "every" "(" ( duration | expr | "frame" ) "," NAME { "," option } ")" NL
         | "after" "(" ( duration | expr ) "," NAME { "," option } ")" NL
         | "change" "(" NAME ")" NL ;
duration = NUMBER [ "ms" | "s" ] ;
option   = "wait" "=" ( "frame" | "update" | "scrollend" | "idle" )
         | "max" "=" NUMBER
         | "tolerance" "=" NUMBER ;
```

A task holds one timer, and its action takes no parameters. A literal duration is a whole number of milliseconds from 1 to 4,294,967,295. Write `2000`, `2000ms` or `2s` for two seconds.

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

- A route's screen with local state can own [a timer per visit](contract.md#pause-while-a-page-is-covered) on native hosts. A component in an optional `match` arm of the root cannot own a task. A component in a tab panel can, under [these conditions](#a-request-or-timer-in-a-tab-panel). [Timers](contract.md#timers) shows where to declare the task otherwise.
- `mount` starts the timer when the component appears (at launch in a tab panel, before its tab is selected). `when` runs it while the condition is true. `key=` starts it again when the value changes. Write `when` and `key=` in either order.
- `every` and `after` can compute their milliseconds, as in `every(pace, poll)`. They read the number when the timer starts and when `key=` changes, never while the timer runs. To slow a poller down, use `key=pace`. The number cannot read `performanceNow()`.
- A computed number rounds up to a whole millisecond. It must be finite and at most 4,294,967,295. `every` also needs at least 1, and `after` runs a number below 1 as 1. Any other number refuses the action that starts the timer, and undoes its writes.
- `change(act)` calls the action when the component appears (at launch in a tab panel, before its tab is selected) and after the `key=` value changes. If the value changes again before the action runs, the action runs once and reads the latest state. It needs `key=` and takes no options.
- `wait=` holds the action for the next frame, the next update, the end of a scroll or an idle moment. So far only macOS runs `wait=update`, and `exact check` refuses the other three on every host. To act on the next frame, use `every(frame, …)` with a `when` that the action ends. `max=` limits that wait in milliseconds (`1` to `4,294,967,295`), for `scrollend` and `idle`. `tolerance=` (`0` to `4,294,967,295`) is for a host that groups timers. None does yet, so `exact check` refuses a positive tolerance on every host. `every(frame, …)` takes no `wait=` or `tolerance=`.
- In a visible window, `every(frame, step)` follows the display's refresh rate on the web, on Android and in iOS and macOS apps without collections. On a 120 Hz display, `step` can run 120 times a second. On Linux, on Windows and in iOS and macOS apps with collections, the timer aims for 60 times a second. For motion at a constant speed, use `performanceNow()` in `step` to calculate the position from elapsed time.

### Sequences and tools

```text
sequence = "sequence" NAME gate block( "play" "(" expr { "," arg } ")" NL ) ;
tool     = "tool" NAME ( "reads" | "writes" | "destroys" )
           { "additive" | "idempotent" | "closed" } STRING "=" NAME
           [ "returns" expr ] [ "fails" "when" expr ] [ "available" "when" expr ] NL ;
```

A `sequence` describes tracks of sounds and notes on one clock. `contract build` accepts the declaration, but `exact check` refuses it on all five hosts. Its `play` takes the tracks then `bpm=` or `clock=`, and any of `from=`, `countIn=`, `clockOut=` and `ended=`.

A `tool` offers a root action to an agent or the system. Its string describes it to the caller. Each modifier (`additive`, `idempotent`, `closed`) can appear at most once in any order, and `additive` is valid only with `writes`. The `returns`, `fails when` and `available when` clauses appear at most once each in that order, and can go on indented lines.

### Actions

```text
action    = "action" NAME [ "(" [ act-param { "," act-param } [ "," ] ] ")" ] block( statement ) ;
act-param = NAME [ ":" type-expr [ where ] ] ;
statement = "requires" expr NL
          | NAME "=" expr NL
          | "let" NAME "=" expr NL
          | NAME [ "." NAME ] "(" [ args ] ")" NL
          | "send" NAME "=" call NL
          | ( "refresh" | "more" | "retry" | "forget" ) NAME NL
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
| `count = count + 1` | Writes a state, the router, or an `option<T>` (`none` or `some(…)`) to a mutation. A derived value cannot be written (`type-assign-not-state`), nor a `data` binding (`type-assign-const`). |
| `let next = count + 1` | Names a value for the rest of its block. It cannot be written again (`type-let-reassign`) or reuse a name in scope (`type-let-shadow`). |
| `reset()`, `mod.cmd(…)` | Runs another action, a [host command](#host-commands) or a module command. |
| `send saved = save(draft)` | Starts a request for a mutation (`type-send-not-mutation`). |
| `refresh`, `retry` | Asks a resource again. `retry` does so only when it failed. |
| `forget units` | Removes the saved value of a [`persist`](data.md#save-a-small-value) or [`restore`](data.md#keep-a-value-with-its-window) state (`syntax-forget-target`) and evaluates its declared value again. An action that uses `forget` cannot reuse a name that the declared value reads (`syntax-forget-name`). |
| `more feed` | Asks for the next page of a resource with `pages` (`type-more-not-paginated`). |
| `write notes.add(…)` | Changes an `origin` collection. |
| `match value:` | Runs one case of an option, an enum, a `string` (with `_`) or a resource or mutation (`Outcome`). |

An action with an empty body does nothing. The compiler works out what an action writes, so an Exact 2 `writes` clause is refused (`syntax-writes-clause`).

## Views

The root component's `view` holds exactly one element (`lower-one-root`). That element cannot be an `if`, a `for`, a `match` or a component call with `key=` (`lower-root-region`): put those in a `column` or a `main`. If the root `view` is only a call to another component, such as `Shell()`, that component's `view` follows the same two rules.

The `view` of any other component, such as a route's screen, can hold several top-level nodes:

```contract
routes nav:
  home "/" render=build Home

component App:
  view:
    main:
      outlet

component Home:
  view:
    text "Home"
    button "Add"
```

Put one element around those nodes when the component is:

- A row of a `list virtualized=true` (`lower-collection-template`).
- Called with `key=` (`lower-component-key`).
- Sized by its caller through a `style: sizing?` parameter (`syntax-sizing-place`).

```text
node         = element | use-node | if-node | for-node | match-node | let-node
             | "children" NL | "@" NAME NL | "outlet" NL
             | "empty" NL | "?" NL | with-node ;
element      = TAG [ "#" NAME ]
               ( "(" [ ( content | attr ) { "," attr } [ "," ] ] ")" | [ content ] { attr } )
               [ block( attr-line | style-state | child-state | part | media | node | section-node ) ] ;
attr-line    = attr { attr } NL ;
child-state  = [ "&" ] ":" ( "hover" | "active" | "focus-visible" ) block( row | "#" NAME block(row) ) ;
content      = expr ;
use-node     = NAME "(" [ args ] ")" [ "key" "=" expr ] [ block( node | fill ) ] ;
fill         = "@" NAME [ "when" expr ] ( for-node | block(node) ) ;
section-node = "@" NAME [ "(" [ attr { "," attr } ] ")" ] [ "when" expr ]
               ( for-node | block(node) ) ;
attr         = NAME [ "." NAME ] "=" value | NAME ;
if-node      = "if" expr block(node) { "elif" expr block(node) } [ "else" block(node) ] ;
for-node     = "for" NAME [ "," NAME ] "in" expr [ "key" "=" expr ] block(node)
               [ "empty" block(node) ] ;
match-node   = "match" expr block( [ "case" ] pattern block(node) ) ;
let-node     = "let" NAME "=" expr NL ;
with-node    = "with" "style" "(" attr { "," attr } ")" block(node) ;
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
- In parentheses, a bare name passes the value of the same name: `input(value, …)` is `input(value=value, …)`. Bare `autofocus` (on any element), `switch` (on `input`), `multiple` (on `input` and `select`), and `document` (on `scroll`) turn that setting on instead, as in `select(multiple, change=choose, aria-label="Filters")`. [`select multiple`](controls.md#choose-several-values-on-the-web) shows a list on the web and tokens in an iOS or macOS search field.
- Use `bind=stateName` or `bind=draft.front` to edit a state or one field of a record in that state. On `textarea`, `select` and `input`, the binding supplies the value and update action. Omit `value`, `checked`, `input` and `change`. An `input` can use a literal type of text, search, email, url, tel, password, checkbox, range, date, time or datetime-local.
- On iOS and macOS, `bind=selected` on a `list virtualized=true` with one keyed loop keeps the selected keys in a state of the component that holds the list. Give each list its own list of keys, an optional list of keys, or an optional key to select one row at a time. `delete=ask` on that `list` runs the action for the selected rows on macOS: Edit > Delete and the two Delete keys send it.
- `bind=pending` on a `dialog` with a literal `id` opens the dialog when an action assigns an item to `pending`, and clears `pending` when the dialog closes. See [Confirm before removing a row](interactions.md#confirm-before-removing-a-row).
  - Declare an optional state that starts as `none` in the same component, such as `state pending: string? = none`, without `persist`. Give each dialog its own state, and put the dialog outside repeated rows.
  - A `button` in it with `value="remove"`, `commandfor` and `command="close"` gives that value to the dialog's `close` action, as in `action finish(choice: string?)`. Any other close gives `none`.
- A `list` accepts `@section` blocks: `@header`, `@sticky`, `@grid(columns=N)` (`1` to `64`, default `2`), `@rows`, `@loading` / `@loading-more`, `@error` / `@error-more`, `@empty` and `@footer` (with optional `when cond` and optional inline `for`). A `virtualized=true` list accepts only `@rows` and `@empty` (`lower-virtualized-list-slot`, `lower-grid-virtualized`).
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
- `Card(id=selected) key=selected` gives one child a string, finite number or Boolean key. While the key stays equal, the child receives new props and keeps its state. Changing the key starts the child and its descendants afresh. Inside the parentheses, `key` is an ordinary prop. A `with style` outside the call reaches the text in the child if its values are fixed or read a state of the root component. One around `children` in the child can also read a prop (`lower-component-style`).
- `for` needs `key=`, a value that no two items share, so that each row keeps its state. A loop over a collection takes no `key=`.
- `empty:` follows a `for` at the same indentation, and draws when the list has no items.
- `match` draws one case of an option, an enum, a string or the outcome of a resource or mutation. The outcome cases are `Ok(value)`, `Pending` and `Failed(e)`. Every mutation also has an `Idle` case. A resource needs `when` to admit `Idle` (`type-match-unreachable`).

### Local defaults

`with style(…):` sets inherited text and colour rows for the nodes inside it, without adding an element. It accepts only these 11 properties: `color`, `font-size`, `font-weight`, `font-family`, `font-style`, `line-height`, `letter-spacing`, `text-align`, `color-scheme`, `direction` and `accent-color` (`syntax-with-style-non-inherited`).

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
| 2 | `a ?? b` | `b` when the option `a` is `none`. Every value of a chain but the last is an option, as in `nickname ?? name ?? ""`. |
| 3 | `\|\|` | |
| 4 | `&&` | |
| 5 | `==`, `!=`, `x is Ok` | `is` tests a resource or a mutation: `Ok`, `Failed`, `Pending` or `Idle`. |
| 6 | `<`, `<=`, `>`, `>=` | |
| 7 | `+`, `-` | `+` also joins two strings. |
| 8 | `*`, `/`, `%` | |
| 9 | `-x`, `!x` | |
| 10 | `x.field`, `x?.field`, `x.method(…)`, `x with { … }` | |

Operators on one level group from the left, except the ternary and `??`. `??` binds more loosely than `+`, so `count ?? 0 + 1` is `count ?? (0 + 1)`.

```text
expr       = binary [ "?" expr ":" expr ] ;
binary     = unary { operator unary } ;
unary      = { "-" | "!" } postfix ;
postfix    = primary { "." NAME [ "(" [ args ] ")" ] | "?." NAME
           | "with" "{" update { "," update } [ "," ] "}" } ;
update     = NAME ":" expr ;
primary    = NUMBER | LENGTH | STRING | template | "true" | "false" | "none"
           | "some" "(" expr ")" | list | "(" expr ")" | match-expr
           | "parseId" "<" NAME [ "," ( "string" | "number" ) ] ">" "(" expr ")"
           | NAME [ "(" [ args ] ")" ] | "?" ;
list       = "[" [ expr { "," expr } [ "," ] ] "]" ;
args       = arg { "," arg } [ "," ] ;
arg        = expr | NAME "=" expr | arrow ;
arrow      = ( NAME | "(" [ NAME { "," NAME } ] ")" ) "=>" expr ;
match-expr = "match" expr "{" "case" pattern "=>" expr { [ "," ] "case" pattern "=>" expr } [ "," ] "}" ;
match-block = "match" expr block( [ "case" ] pattern ( ":" | "=>" ) ( expr NL | match-block | NL INDENT fn-body DEDENT ) ) ;
pattern    = "some" "(" NAME ")" | "none"
           | [ NAME "." ] NAME [ "(" binding { "," binding } ")" ]
           | STRING { "|" STRING } | "_" ;
binding    = NAME | "_" ;
```

- An arrow function is only an argument, as in `xs.map(x => x * 2)`. It cannot be stored.
- Use `Array.from(text).length <= 500` for a 500-scalar limit. It counts Unicode scalars in the original spelling. For example, `𠮷` counts as one scalar and two UTF-16 code units. `text.length` counts code units. Only the single-string form followed by `.length` is supported.
- Use `firstGraphemes(text, n)` for the first `n` characters as people see them. An accent, a flag and a joined emoji stay whole, where `text.slice(0, 1)` takes one UTF-16 code unit. The text keeps its own spelling. A count of 0 or less gives `""`, and a computed fraction truncates.
- Use `canonicalLocale(tag)` to compare or store language tags: `EN-us` gives `en-US`, and text that is no language tag gives `""`. It is `Intl.getCanonicalLocales(tag)[0]`, except that an outdated code such as `iw` keeps its spelling, so every host gives the same text.
- A named argument uses `=`: `Book(title="Dune", rating=4)`. A `:` there is refused (`syntax-named-argument`).
- `?` alone is a typed hole. The compiler reports the type it expects there and the names that fit (`type-hole`).

### match

A `match` must cover every case. Write cases in any order, with `_` last to cover the rest. A string enum or a plain `string` matches quoted strings, which `|` can join. A plain string needs a final `_` (`type-match-nonexhaustive`). Compare numbers with `==`.

An option has two cases, `some(x)` and `none`. You can replace the second case with `_`. For example, `match note { case none => "Empty", case _ => "Saved" }` tests for a value without naming it. Cover both cases (`contract-match-arms`) unless this is a view, where omitting `none` draws nothing for a missing value.

A `match` expression in braces also reads a resource or a mutation. Its cases are `Ok(v)`, `Pending` and `Failed(e)`, plus `Idle` for a mutation or a resource with `when`.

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

Use the form in braces anywhere an expression goes. An indented `match` expression works where it ends the line: as the value of a `fn`, a `let`, a `derive`, a `state` or an assignment, and as the value of another case. A case can also have its value indented on the lines below it.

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

On iOS, macOS, Android and Linux, call `showPicker("docs")` from a button to open the file picker for the input with `id="docs"`. For file inputs, a press, key down or menu choice lets you open one picker within five seconds. On Linux, a `keydown` action does not count, so use a press or a menu choice. Other pickers require a call in the press handler. A disabled or inert input opens nothing. See [Controls on each host](controls.md) for an Import button with a hidden file input.

On a file input, `accept=".zip"` or `accept="application/zip"` filters that picker without registering the app to open ZIP files. Separate extensions, MIME types and the wildcards `image/*`, `audio/*` and `video/*` with commas. Omit `accept`, leave it empty or write `*/*` for any file. The compiler checks a literal list. iOS and macOS skip types they cannot resolve and list them once in the development log. If none resolve, the picker offers every file. When Android knows no MIME type for an extension, its picker offers every file. If an Android provider returns even one file outside the filter, `error` receives `"copy-failed"` and the app gets no files. Check the contents before importing.

On every host, `accept` also takes a string expression. For example, `accept=kinds` reads the current value of `kinds` each time the picker opens. The host ignores an entry it cannot read and names it in the development log. A list that only joins literals, such as `accept=("." + "zip")`, counts as a literal on every host.

On Android, this button switches the next selection between pictures and CSV files. The list shows the first 100 files in selection order with their sizes in bytes.

```contract
component Import:
  state photos = true
  state status = ""
  action toggle:
    photos = !photos
  action picked(files: Picked[]):
    status = files.slice(0, 100).map(f => f.name + " (" + f.size.toString() + ")").join(", ")
  action failed(message: string):
    status = message
  view:
    column:
      button "Switch kind" press=toggle
      input type="file" accept=(photos ? "image/*" : ".csv, text/csv") multiple=true change=picked error=failed aria-label="Choose files"
      text status
```

On iOS and macOS a computed list links the document picker. If a branch written directly in `accept` returns the literal `image/*` or `video/*`, as in `accept=(mode == "photo" ? "image/*" : ".csv, text/csv")`, it also links the system photo picker for that choice. A literal list or a reference such as `accept=kinds` uses only the document picker, even when `kinds` evaluates to `"image/*"`.

On the web, Linux, iOS and macOS, `input type="file" webkitdirectory=true change=picked` lets a person choose a folder. The action receives every matching file at any depth, sorted by path in UTF-16 code unit order, so `Z.jpg` comes before `a.jpg`. In each `Picked`, `name` is the file name and `relativePath` starts with the chosen folder, as in `"photos/2026/a.jpg"`. For an ordinary file `relativePath` is empty.

The folder picker applies the `accept` list it opened with. No match gives an empty list. With more than 10,000 matches the `error` action receives `"too-many-files"` and the app gets none. On the web, your module's `pickFiles` [fills in `relativePath`](../../@main/web/DATA.md). A phone browser without folder support offers files instead.

On Linux, iOS and macOS the host matches files by name and skips symbolic links and unreadable entries. Choosing the root folder `/` fails with `"copy-failed"`. Linux also skips names that are not UTF-8 and logs unreadable entries and names. The copies in one Linux window hold at most 512 MiB.

On Android and Windows, use `multiple` to choose individual files.

On Windows, press the [file button](platforms/windows.md#what-windows-shows) to open the system dialog. It combines the extensions and media types in `accept` into one filter and also offers **All files**. The button shows the name or count of the files you chose. Closing the dialog without choosing a file runs only `cancel`.

On macOS, a file input is a button with the title from `aria-label`, or "Choose File" without one. It opens the file panel as a sheet on its own window, so two windows can pick files at the same time. The app gets copies, which last until the window closes. The macOS view of an Origin app refuses the input.

On Android, a file input is a button that says "Choose file", and then the name of the chosen file or the number of files. The system's picker needs no permission. The app gets copies, which last until the window closes. If Android ends the window while the picker is open, no action runs, and the person has to choose again.

On Linux, a file input's `cancel` action runs once when the person closes the file dialog without a choice, or presses the button again to stop an import. The button keeps the name of the earlier selection, and `input`, `change` and `error` do not run. An input that the app removes while its dialog is open sends nothing.

A file input passes a list of `Picked` records to its `change` action. To add a file your app already holds to the same list, supply the seven fields from `path` to `duration`. You can leave out `relativePath`, which is then empty. For example, `Picked(path="app:/tmp/a.jpg", name="a.jpg", type="image/jpeg", size=42000, width=some(640), height=some(480), duration=none)` describes a photo.

A phone passes on a photo as its camera saved it: at full size, and from an iPhone often as HEIC, which Android and most browsers do not show. Before you send it to other people, make a smaller JPEG: on a phone in a [module](../../@main/modules/AUTHORING.md#hash-a-picked-file) that opens the file, and on the web with a `canvas` in [`pickFiles`](../../@main/web/DATA.md).

On Android, iOS, Linux, macOS and Windows, add `error=failedImport` to handle a failed copy. If any chosen file cannot be copied, the action runs once with `"copy-failed"`. The app receives none of the files. The button keeps its title, and `input`, `change` and `cancel` stay silent. Keep the previous draft in place by updating it only in `change`, as in the example below.

Without an `error` action, iOS posts an accessibility announcement, and Android, Linux, macOS and Windows show a message. On Linux and Windows, waiting for another import to finish shows a message without calling `error`. `exact check` refuses `error` on a file input for the other hosts, whether you name one in the command or under `host` in `app.json`. The web takes `error` only on a folder input.

```contract
component App:
  state names: string[] = []
  state problem = ""
  action loaded(files: Picked[]):
    names = files.slice(0, 100).map(f => f.name)
    problem = ""
  action failedImport(message: string):
    problem = "Could not import the files. Try again."
  view:
    column:
      input type="file" multiple aria-label="Import" change=loaded error=failedImport
      text problem
      for name in names key=name:
        text name
```

Give the size in bytes, dimensions in pixels and duration in seconds. Use `none` for unknown dimensions or duration. Building or updating a `Picked` record does not read the file or grant access to it.

List methods leave the original list unchanged. Use `xs.concat([x])`, `xs.append(x)`, `xs.prepend(x)` or `xs.toggle(x)` instead of a spread. `xs.prepend(x, 20)` and `xs.toggle(x, 20)` also keep at most the first 20 items.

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
| `Id<Book>`, `Id<Book, number>` | An ID for one `Book`. The default is `string`. Use `parseId<Book>("b1")` for text, `parseId<Book, number>(4)` for a number, and `formatId(id)` to turn an ID into a string. |
| `action`, `action()`, `action(string)` | The type of a prop that takes an action (parameters can carry optional names, such as `action(id: string)`). Cannot take `[]` or `?`. |
| `Book`, `Size` | A declared `type` or `enum`. |

`list<T>` is the Exact 2 spelling (`syntax-list-type`).

Both sides of an operator need compatible types (`type-operand`), and the branches of a ternary or `match` do too (`type-branches`).

`where` narrows a type. A `number where -10..10` is a number from -10 to 10, and a `string where !isEmpty` or `T[] where !isEmpty` has at least one character or item. The compiler must be able to prove the condition (`type-refinement-unproved`). For example, `max(0, min(10, n))` keeps `n` in range.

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

- The props, `inject` bindings, states, derived values, resources, mutations and actions of a component share one set of names (`type-duplicate-name`).
- A `let` cannot reuse a name that is already in scope (`type-let-shadow`). A `fn`, `type` or `action` cannot share the name of a built-in method (such as `trim`, `map` or `length`) that the same file calls with dot syntax (`syntax-method-shadowed`).
- Actions cannot call each other in a loop (`syntax-call-cycle`), derived values cannot depend on each other in one (`type-derive-cycle`), and a component cannot use itself (`syntax-inline-depth`).
- A state whose type cannot be inferred, such as `state items = []` that nothing writes, needs a type (`type-cannot-infer`).

### State and actions

- Every read in an action sees the state from before the action. To use a new value, keep it in a `let`. Reading the state after writing it is refused (`analyze-read-after-assign`).
- In one block without branches, successive `draft = draft with { … }` updates can change different fields of the same record. To change one field twice, compute its final value and write it once.
- An action's writes take effect together when it ends.
- One path through an action sends a mutation at most once (`analyze-send-twice`), unless the mutation is `queue` or `parallel`.
- One path through an action makes at most 8 collection writes (`lower-collection-write-limit`).

### Where members can go

| Member | Place |
| --- | --- |
| `persist`, `restore`, `tool`, `sequence`, list `resource … for …` | The root component (`type-persist-child`, `tool-root`, `type-child-resource`, `syntax-child-request-place`). Host-owned resources other than device facts (`exactViewport`, `exactPage`, `exactTime`) are also root-only or on a route screen rendered only through `outlet`. |
| `routes`, `app`, `collection` | Once in an app (`type-collection-count` for a second collection). |
| A child's `resource` | At a fixed use, under `if` and view `match` arms, in a route screen or in a keyed row as described below. It can also be [in a tab panel](#a-request-or-timer-in-a-tab-panel). An option `match` arm or a use with its own `key=` cannot own it (`syntax-child-request-place`). On a route screen, its arguments and `when` can read the screen’s own state, so each visit asks with its own draft. There it cannot use `pages`, `keep` or `for` (`syntax-resource-pages-for`, `type-route-resource-keep`). |
| A child's `mutation` | At a fixed use, under `if` or any view `match` arm, in a keyed `for` row, on a component with `key=`, in a tab panel or on a route screen, drawn by `outlet` or by a `for` loop over `stack(nav)`. |
| A child's `task` | At a fixed use or under `if` and view `match` arms. In a keyed `for` row or with `key=`, a child that keeps its own state in a component frame can own `after`, `every`, `every(frame)` or `change`, without scheduling options. A virtualized list accepts the call directly. On hosts that accept `listStyle="none"` (all except Windows), a non-virtualized list with that style can wrap the call in a `column`, `row` or `view`. A child can also own a task [in a tab panel](#a-request-or-timer-in-a-tab-panel). On iOS, macOS, Android, Linux and Windows, a screen shown by `outlet` can run the same tasks [for each visit](contract.md#pause-while-a-page-is-covered) if it declares `state` and omits scheduling options. Outside a tab panel, a child on that screen can do the same if it has local state and no mutation or data resource. On the web and tvOS, keep the task and its state in the root, and pass the state and actions with [`provide` and `inject`](contract.md#provide-and-inject). An option `match` arm outside a row or a page cannot hold a child with a task. |
| `chrome` | A component that a route draws (`lower-chrome-non-route`). |

Closing an editor leaves accepted saves running, including saves waiting in a `queue`. A successful save still triggers its declared `refreshes`. Name resources declared in the same component as the mutation. The closed editor receives no answer and runs neither `then` nor `on failed(e)`. Reopening it starts with no pending save, answer or failure. To refresh a root resource, show a toast or navigate after the editor closes, declare the mutation in the root and pass the save action to the editor.

In a keyed `for` row or with `key=`, a child that owns a task cannot also own a mutation or a data resource (`syntax-child-request-place`).

If a child cannot own a request or task, declare it in the root and pass the value or action as a prop.

#### A request or timer in a tab panel

A child in a tab panel can own a `resource` or a `task` when all of these are true:

- The panel is not inside another tab panel.
- No `for`, `if` or `match` surrounds the panel or the child.
- Neither the child nor a component around it has a `key=`.
- For a `task`, the panel is outside every route screen.

Its timers and requests do not wait for the tab to be selected, and they continue while another tab is selected.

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

- Use `press` on a control or give the element a widget role, as in `text "Apple" role="option" press=choose`. A computed role can come from state or data. Each literal arm must name a widget, including `row`, or clear the role with `""` or `"none"`. At least one arm must be able to name a widget (`lower-press-not-control`). On the web, a drag that selects text in such an element does not run its `press`.
- A [hidden mark](accessibility.md#focus) with a literal `aria-hidden=true` can also take `press` if the same action is available another way.
- Give each control an accessible name with `aria-labelledby` or `aria-label` (`lower-control-unnamed`). A `label` can name a field. Buttons, links, options and some widget roles also take their name from their text or an image’s `alt`. A control showing only an unnamed image or SVG needs a name of its own (`lower-control-image-unnamed`).
- Describe an `image` with `alt`, as in `image "assets/harbour.png" alt="A harbour"`, or write `alt=""` for decoration (`lower-image-unnamed`). An image with `aria-hidden=true` or inside a box with `aria-hidden=true` [needs neither](accessibility.md#names-images-and-headings). Nor does an image in a named control, unless it sets its own `role`, `tabindex`, `title` or `aria-hidden` (other than `aria-hidden=true`).
- Name a `dialog` (or an element with a literal `dialog` or `alertdialog` role) with `aria-label` (`lower-dialog-unnamed`). The rule also accepts `aria-labelledby`, which Linux and Windows refuse, and `title`, which Windows refuses. A heading alone does not name a plain `dialog`.
- A `dialog role="alertdialog"` with at most three buttons, one of them a cancel, can take its name from its first text. The web has [further conditions](accessibility.md#names-images-and-headings).
- `exact check` and the build refuse an image or a dialog that breaks these rules on every platform. `exact check web` and the web build report it as `web.input-invalid`.

### Restrictions on the web

The web compiler selects a script for the page’s actions and [state-bound attributes](controls.md#state-bound-attributes-on-the-web). If it cannot translate an expression or action, `exact check web` points to it with `web.static-required`.

- One run of an action cannot both send and assign the same mutation, and an action it calls is part of that run. An `if` can send in one branch and assign in the other.
- Expressions that run in the browser cannot call `sharedFiles`. In an action, use `frame`, `measure` or `rangeFrame` to [measure elements](geometry.md#the-functions).

### Compile limits

| Limit | Value | Refusal |
| --- | --- | --- |
| Nested parentheses, calls and lists in an expression | 64 | `syntax-expression-depth` |
| Depth of an expression, counting each operator | 100 | `syntax-expression-depth` |
| Nested `if` and `match` statements | 64 | `syntax-statement-depth` |
| Nested component uses | 32 | `syntax-inline-depth` |
| Nested view nodes | 256 | `syntax-view-depth` |
| Nested types, such as a list of records of lists | 64 (128 written syntax) | `type-too-deep`, `syntax-type-depth` |
| Styles in one `class=` choice | 16 | `type-class-limit` |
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
| Length of one string, or total string bytes inside one list, record or option | 64 MiB |

An evaluation that passes a limit stops, and its result is discarded. A published web page does not count the list steps of most evaluations, but a development page does and stops where the other hosts stop. The compiler warns when it cannot prove that the list steps stay within the limit (`lower-termination-bound`). Give the list a maximum, as in `state items: Item[256] = []`, or cut it with `slice` first. [Evaluation limits](contract.md#evaluation-limits) in the guide has an example.

## Built-in tags

The compiler has 108 tags, including the headings `h1` to `h6`. Other tags with a hyphen, such as `map-view`, come from [native modules](../../@main/modules/AUTHORING.md). `contract vocab <tag>` prints what a tag sets.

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
| `list` | A list of rows. `virtualized=true` creates only rows near the visible area. Use `listStyle="inset-grouped"` for groups of sections, and add [`compact`](interactions.md#compact-sections-and-prominent-headings) for less space between them. To virtualize a grouped list, repeat a single `section` in a keyed `for`. The list builds the sections near the visible area, and in an app only the nearby rows of a long section. | All five. A browser has no list cell, so the web draws the rows as written. |
| `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | A table. `colspan` and `rowspan` go on a cell, and `scope` on a `th`. A `rowspan` of 0 covers the rest of the row group. | All five. Linux refuses `colspan` and `rowspan`. |
| `dl`, `dt`, `dd` | A list of terms and descriptions. | All five. |
| `dialog` | A modal dialog. | All five |
| `head` | A page's `title`, `description`, `image`, `canonical`, `robots`, `status` and `edited`. | All five. The web refuses `edited`; Linux accepts only `title`, `description` and `status`. |

### Text

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `text` | Text. `role="heading"` with `aria-level` makes a heading. | All five |
| `h1` to `h6` | A heading of that level. | All five |
| `p` | A paragraph. | Web, Android, Linux |
| `strong`, `em` | Bold and italic text, alone or inside a `text`. | All five |
| `time` | A date or time, with `datetime` and `format`. | All five |

Use `text-wrap="pretty"` or `text-wrap-style="pretty"` to let the browser improve paragraph breaks. Native hosts wrap these paragraphs as `auto`. The style is inherited. Use `text-wrap="balance"` to even out the lines of a short heading.

#### The language of a text

A character can have one code point and a different shape in each language. Write `lang` with a [BCP 47 tag](https://www.rfc-editor.org/info/bcp47) to choose the shape, and the language's rules for breaking lines:

```contract
component App:
  view:
    column lang="ja":
      text "骨と直"
      text "骨与直" lang="zh-Hans"
      text "Ref. 骨" lang=""
```

A text uses the nearest `lang`, its own or that of an element around it. `lang=""` leaves the language unspecified there, and the platform chooses as it does without `lang`. The device needs a font with the shapes of the language. Without one, the platform falls back to a font it has.

A screen reader also uses `lang` to choose its voice. See [Name the language of a word](accessibility.md#name-the-language-of-a-word).

`lang` works on the web, iOS, macOS, Android, Linux and Windows. On Windows, `lang` does not change the text of a field while a person edits it, and a screen reader does not get the language. `contract build --target tvos` refuses `lang`. For an app that also runs on tvOS, put the text in a component and give tvOS [its own file](contract.md#use-another-file-on-one-platform) without `lang`.

An app reads the first 11 characters of a tag, up to a whole subtag, so `zh-cmn-Hans-CN` is `zh-cmn-Hans`. On Linux a text area changes to a font that the system prefers for the language, so two languages with one font look the same there. On iOS and macOS the text in an editable field stays in the system's language, and so do the options of a `select` and the titles in bars and tabs.

#### Vertical text on the web, iOS and macOS

Use `writing-mode="vertical-rl"` on a `text` block to read down each column, starting at the right. Japanese characters stand upright, punctuation takes its vertical form and Latin words and half-width digits run sideways. Inline text follows the block. The controls around it stay horizontal.

```contract
component App:
  view:
    column:
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl"
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl" user-select="text" align-self="flex-start"
      text "Font size"
```

Each column of text is 130 px tall. The first block stretches to the width of its parent. With `align-self="flex-start"`, the second takes only the width of its columns. Without `height`, the available height can limit the line length. Use `max-height` to set a limit even when the parent grows with its contents.

Switch with `writing-mode=(vertical ? "vertical-rl" : "horizontal-tb")`. The default is `horizontal-tb`. Add `user-select="text"` to the block to select across columns. On iPhone and iPad, touch and hold a word, then drag the handle down and into the next column on the left. Copy keeps the original reading order.

On iOS and macOS, `selectionchange` reports UTF-16 offsets and rectangles in window coordinates. Changing direction keeps the selected range. On iOS, a direction change alone sends no new event. The rectangles describe the layout when the selection changed. Switching back to horizontal text wraps the lines at the block’s width. Keep `user-select="text"` off runs and ancestors, and omit `text-decoration` on all three. If an older iOS host pack refuses selection, update the pack or build from source. On other native hosts and in terminal entries, omit `writing-mode`.

On iOS, a horizontal selectable paragraph ignores its own padding. To keep the same padding in both directions, put it on the surrounding box.

On the vertical `text` itself, use physical sides such as `padding-top` and `margin-right`. Exact refuses `padding-inline`, `margin-inline`, their `-start` and `-end` sides, `padding-block` and `margin-block` there. Keep Markdown and inline images outside the preview. Leave `text-overflow`, `line-clamp` and `text-box-trim` at their defaults. Set `hyphens="auto"` and `text-wrap="balance"` only on a surrounding box if you want the preview to inherit them. Put `columns`, `column-count` or `column-width` on a surrounding box so each vertical line can use the full height.

### Controls

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `button`, `link` | A button, and a link with `href`. | All five |
| `label` | A title and one `input`, `textarea` or `select`. Put the title in a `text` inside the label. | All five. On Android, wrap only a text field, `textarea`, checkbox, switch or slider. |
| `fieldset`, `legend` | A group of controls and its caption. Put `legend` directly inside `fieldset`. The group’s `disabled` setting applies to every control except those inside its first legend. | All five |
| `input`, `textarea` | A field. `type` chooses its kind. | All five. [Controls on each host](controls.md) lists the types. |
| `select`, `option` | A choice from a list. [`select multiple`](controls.md#choose-several-values-on-the-web) takes more than one. | All five. `multiple` works on the web and in iOS and macOS search |
| `optgroup` | Options of a `select` [under a heading](controls.md#group-options-under-headings), as in `optgroup label="Installed":`. It needs a `label`. | All five, Windows |
| `datalist` | Suggestions for an `input`, which names them with `list`. Its `option`s [mark a slider](controls.md#sliders-and-progress) or are [offered by a text, date, time or colour field](controls.md#offer-suggestions-under-a-field). It needs an `id` and shows nothing itself. | Web. iOS and macOS offer text and search suggestions, except on iOS when `data/` draws a `canvas`. iOS also marks suggested days in the calendar of a date field, but `exact check ios` refuses a date field beside such a `canvas`. iOS 26 and later, macOS, Linux and Windows mark a slider |
| `details`, `summary` | A section that opens and closes. The `summary` comes first, names the section and opens it. Keep the state with `open` and `toggle`. On the web you can omit both, and the browser keeps it. | All five, Windows |
| `progress` | A progress bar with `value`, or a spinner without it. | All five. `start` with `end` runs on iOS, macOS and Android. |

### Media and embedded content

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `image` | A picture or a `symbol:` icon. `placeholder` and `fadeDuration` [show something while it loads](styles.md#show-something-while-a-picture-loads). | All five. Linux swaps pictures without a fade. On iOS, macOS and Android, `placeholder` and `fadeDuration` need the default renderer. On Linux, `placeholder` does. |
| `video` | A video. `poster` names a picture that shows until the video plays, as in `video "assets/clip.mp4" poster="assets/cover.jpg"`. | Web, iOS, macOS, Android and [Linux](platforms/linux.md#play-a-video). On iOS and macOS, `poster` needs a standalone app. Linux has no `poster`. |
| `source` | One file of a `video` or `audio` that has several, as in `source "assets/clip.webm" type="video/webm"`. The browser plays the first file that it can. [A video with a clear background](#let-the-page-show-through-a-video) needs one for each system. | Web, iOS, macOS and Android. On Linux and Windows, write one `src`. |
| `audio` | A sound with playback events. An empty `src` is no file: nothing plays and no `error` runs until `src` names one. [Line up text with a sound](#line-up-text-with-a-sound). | Web, Android and standalone iOS and macOS apps. On native hosts, omit `controls`. They accept `preload` and do not act on it. For background audio on Android and iOS, set `audio_session` to `"playback"` and, on iOS, include `"audio"` in `host.ios.backgroundModes`. On iOS and the web `"playback-mix"` also works. |
| `canvas` | A surface that a module, a game or [your own Rust and shaders](../../@main/contract/reference/docs/recipes/gpu-module.md) draw. | macOS, Android. Web, iOS and Linux need a drawing module or a game. On iOS and Linux, the app's Rust data crate can draw it instead. The web and Android draw [a WGSL fragment shader](../../@main/contract/reference/docs/recipes/gpu-shader.md) from `@exact/shader`, and standalone iOS and macOS apps draw a still one. The web, macOS, Android, Linux, Windows and [standalone iOS builds](platforms/ios.md#build-a-standalone-simulator-app) also draw a canvas declared in `surfaces` in `app.json`. Windows requires that declaration. |
| `iframe` | Another page. Set `sandbox`. | Web. Android takes an HTTPS address or a `data:text/html` URL. macOS and [standalone iOS builds](platforms/ios.md#build-a-standalone-simulator-app) take a local HTML file or a `data:text/html` URL. Windows and [Linux](platforms/linux.md#show-a-page-in-an-iframe) take all three. |
| `remote-surface`, `widget-surface` | A place for content from a server or a widget. | Web, iOS, macOS, Android |

On Android and Linux and in standalone iOS and macOS apps, use `-exact-video-start="best"` to request the sharpest HLS rendition that fits the video’s box and `object-fit` at the start of a clip.

```text
video clip.url -exact-video-start="best" autoplay=true muted=true playsinline=true width="100%" height="100%" object-fit="contain"
```

The player can still switch down on a slow connection. Omit the attribute to let the player choose the start. `exact check web` and `exact check windows` refuse it. On the web, a browser that plays HLS itself chooses the rendition and gives a page no way to set it. Safari and Chrome play HLS, and Firefox does not.

On Android, use an HTTPS `.m3u8` master with up to eight renditions on the same server. Each needs a `RESOLUTION`. For example, with 180p, 360p and 540p versions of a landscape clip, a 640 × 360 pixel box starts at 360p. The player can switch above or below that size later. On a metered connection Android keeps the ordinary start. On an unmetered connection the app reads the master before playback. If the order changes, it serves the master once on loopback. The player still fetches the media from the original server.

On Linux, use an https `.m3u8` address. The player reads the master once and starts at the largest `RESOLUTION` that fits the box in screen pixels, or at the smallest if none fits. Separate audio groups, encrypted streams and media on other servers work too. The size of the box affects the first choice only, and a metered connection keeps the ordinary start. [Play a video](platforms/linux.md#play-a-stream) on Linux lists what the app needs.

In standalone iOS and macOS apps, the player also uses the inline picture size as a preferred limit during playback. Use this preference with a simple `.m3u8` playlist for an unencrypted recording. Before playback, the app reads the master and up to eight media playlists on the same server to check for encryption. That can add a round trip before the first frame. Files, live or protected streams, separate audio groups, and expensive or constrained connections keep the ordinary start. External playback uses the original URL.

On the web, jumping in a long `video` or `audio` needs a server that [sends parts of a file](../../@main/web/REFERENCE.md#deployment). From one that always sends the whole file, Chrome starts again at 0:00.

#### Let the page show through a video

The background of a video file can be transparent, and the page then shows through it. No file does this everywhere. Safari, iOS and macOS need HEVC with alpha, and Chrome, Edge and Firefox need VP9 with alpha. Android's player shows neither with a clear background, so an Android app takes an ordinary MP4 file whose frames hold the picture and its mask. Name the files in `source` elements:

```contract
component App:
  view:
    column background-color="#f4e8d0" padding=16:
      video autoplay=true loop=true muted=true playsinline=true width=240 height=320 aria-label="The mascot waves":
        source "assets/mascot.mov" type="video/quicktime; codecs=hvc1"
        source "assets/mascot.webm" type="video/webm; codecs=vp9"
        source "assets/mascot-stacked.mp4" type="video/mp4" alpha="stacked"
```

Keep this order, and copy the types whole. Safari also plays the second file, but without its transparency. If the first `type` names no codec, Firefox plays the HEVC file on a black background.

On a Mac, `avconvert --preset PresetHEVCHighestQualityWithAlpha --source mascot-master.mov --output mascot.mov` makes the first file from a movie with transparency, such as ProRes 4444. `ffmpeg -i mascot-master.mov -c:v libvpx-vp9 -pix_fmt yuva420p mascot.webm` makes the second.

`alpha="stacked"` says that each frame of a file is twice as high as the picture. The upper half holds the colours, not multiplied by the opacity, and the lower half the mask: white shows the picture, black shows the page, and grey mixes them. This makes such a file:

```sh
ffmpeg -i mascot-master.mov -filter_complex "[0:v]format=rgba,split[a][b];[b]alphaextract,format=rgba[m];[a][m]vstack,format=yuv420p" -c:v libx264 -movflags +faststart mascot-stacked.mp4
```

- Write each `source` directly in the `video` or `audio`, which then takes no `src`.
- When the path of a `source` changes, the browser chooses again.
- `error` runs with `src-not-supported` when the browser can play none of the files.
- A browser chooses while the page runs. An iOS or macOS app keeps the first file whose `type` is not WebM or Ogg, so it plays the HEVC file here. Without a `type`, the ending of the file decides.
- An Android app keeps the first stacked file, and without one the first that is no WebM, Ogg or QuickTime file. No other host takes a stacked file.
- Android draws a stacked video as part of the page, so other elements can lie below and above it. The page is drawn again for each of its frames, so keep such a video small. It has no `controls`: draw buttons that set `paused` and `muted`.
- Linux and Windows take no `source`, and a check that names one of them, such as `exact check linux`, refuses it (`lower-media-source`). Put the `video` in a component and [use another file on one platform](contract.md#use-another-file-on-one-platform), where it takes one `src`.

#### Line up text with a sound

`timeupdate` runs about four times a second. To mark the word that is being spoken, count on from the last one with a timer:

```contract
type Word = {
  id: number,
  text: string,
  at: number,
}

fn words() -> Word[] = [Word(id=1, text="Good", at=1), Word(id=2, text="morning", at=2), Word(id=3, text="everyone", at=3)]

component Reader:
  state paused = true
  state moving = false
  state heard = 0
  state heardAt = 0
  state now = 0
  derive current = words().filter(w => w.at <= now).length
  action toggle:
    paused = !paused
  action stopped:
    moving = false
  action finished:
    moving = false
    paused = true
  action hear(starts: bool, seconds: number):
    moving = moving || starts
    heard = seconds
    heardAt = performanceNow()
    now = seconds
  action step:
    now = heard + min(performanceNow() - heardAt, 500) / 1000
  task follow when moving:
    every(30, step)
  view:
    column padding=24 gap=12:
      audio "assets/talk.m4a" paused=paused playing=hear(true) timeupdate=hear(false) pause=stopped ended=finished
      button (paused ? "Play" : "Pause") press=toggle
      row gap=4:
        for w in words() key=w.id:
          text w.text background-color=(w.id == current ? "Highlight" : "transparent")
```

`playing` runs when the sound begins to run: after a start, a wait for data and a move. It carries the second from which the sound goes on, so the count starts there and not at the next `timeupdate`. Do not start the count at `play`, which can come while the sound still loads.

`min` limits the count to half a second after the last report. If you set `playbackRate`, multiply the counted time by it.

On the web and in a standalone iOS app, add `waiting=stopped` to stop the highlight as soon as the player waits for data. A slow start sends `play`, then `waiting`, then `playing`. Each later stall fires `waiting` once, and `playing` starts the count again.

An AAC encoder puts a short silence before the sound, often 2,112 samples, which is 176 ms at 12 kHz. A player skips it if the file has an edit list. Some encoders, such as `afconvert` on a Mac, only note the silence in a comment. iOS reads that comment. In Firefox, and in Chrome after a seek, such a sound comes late by the length of the silence. `ffmpeg` writes the edit list. The first command encodes a recording, and the second adds the list to an `.m4a` file without encoding it again:

```sh
ffmpeg -i talk.wav -c:a aac talk.m4a
ffmpeg -i old.m4a -c copy talk.m4a
```

An MP3 file has no edit list, so its times can also differ between players.

### SVG

| Tags | Hosts |
| --- | --- |
| `svg`, `g`, `path`, `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon` | All five |
| `linearGradient`, `radialGradient`, `stop` | Web, iOS. On iOS, omit `fx`, `fy` and `fr`, use only `"pad"` for `spreadMethod`, and write stops as literals. |
| `mask` | Web, iOS. On iOS, a mask takes only shapes with solid white fills and no strokes, and the masked drawing cannot have a stroke. |
| `clipPath` | Web, iOS. The web refuses a `clip-path="url(#id)"` reference to it, and iOS refuses a `clipPath` without one. For both hosts, use a `mask` of solid white shapes. |
| `defs` | Web, iOS. On iOS, it holds only `clipPath`, `mask` and gradient definitions that the same `svg` uses. |
| `text` in an `svg`, `tspan`, `use`, `symbol`, `pattern`, `marker`, `foreignObject` | Web |
| `filter`, `feBlend`, `feColorMatrix`, `feComponentTransfer`, `feComposite`, `feConvolveMatrix`, `feDiffuseLighting`, `feDisplacementMap`, `feDistantLight`, `feDropShadow`, `feFlood`, `feFuncA`, `feFuncB`, `feFuncG`, `feFuncR`, `feGaussianBlur`, `feMerge`, `feMergeNode`, `feMorphology`, `feOffset`, `fePointLight`, `feSpecularLighting`, `feSpotLight`, `feTile`, `feTurbulence` | Web |

State can change these values of a shape. A choice is one between literals, as in `stroke=(done ? "green" : "gray")`.

| Value | Web | iOS, macOS, Android, Linux, Windows |
| --- | --- | --- |
| `d`, `points`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry`, the `width` and `height` of a `rect`, the end points of a `line` | Yes | Yes |
| `fill`, `stroke`, `stroke-width`, `stroke-opacity`, `stroke-dasharray`, `stroke-dashoffset` | A choice | Yes |

Only the web takes a `viewBox` or a `preserveAspectRatio` that follows state. For a drawing that pans or zooms on the other hosts, write the `viewBox` as a literal and compute the points in its units:

```contract
component App:
  state x = 0
  action pan:
    x = x + 20
  view:
    column gap=8:
      svg width=200 height=100 viewBox="0 0 200 100" aria-label="Map":
        path d=`M${10 - x} 10L${100 - x} 90` stroke="#245c43" stroke-width=2 fill="none"
      button "Pan" press=pan
```

On iOS, macOS, Android, Linux and Windows, `pathLength` takes a literal above 0. On the web it can also follow state. [Animate a drawing](motion.md#animate-a-drawing) shows a ring and a line that fill up.

Outside the web, a shape whose `d` or dashes follow state gets at most 1,000 dashes and gaps. With `stroke-dasharray="6 4"` that is an outline 5,000 units long. A stroke that needs more is drawn solid, and the log says so. Use longer dashes, or leave out the part of the outline that is out of sight. `exact check` refuses such a list on a shape that never changes.

Where an `svg` takes an `if` or a `for` depends on the host. The web has none of the limits below.

- **`if` on iOS, macOS, Android, Linux and Windows:** an `svg` takes one `if` that follows state, with its `elif` and `else`. Put it directly in the `svg`, with only plain shapes and groups in it and beside it. Put the `svg` in a container such as a `column`.
- **Inside a `g` or a keyed `for` on iOS and macOS**, an `if` can show and hide shapes for each item. On iOS, a loop or branch can also define a static `clipPath`, `mask` or gradient. A reference uses the nearest enclosing branch or loop that defines the id, then the enclosing `svg`.
- **For a second `if` directly in the `svg`, or a nested condition on Android, Linux and Windows**, keep the shape and hide it with a value, such as `r=(on ? 10 : 0)` or `fill=(on ? "red" : "none")`.
- **`for` on iOS, macOS, Android, Linux and Windows:** it works directly in the `svg` or in a `g`. On iOS, `exact check` refuses it in a `clipPath`, `mask` or gradient.

Items that share one style can also be one shape, which is less for a host to draw. This drawing follows a list and a state without a `for` or an `if`:

```contract
fn bars(levels: number[]) -> string = levels.map((level, i) => `M${i * 8 + 4} 24v${0 - level}`).join("")

component App:
  state levels = [6, 14, 20]
  state live = true
  action toggle:
    live = !live
  view:
    column gap=8:
      svg viewBox="0 0 24 24" width=48 height=48 aria-label="Levels":
        path d=bars(levels) stroke="#127654" stroke-width=4 fill="none"
        circle cx=4 cy=4 r=(live ? 3 : 0) fill="#d92d20"
      button "Live" press=toggle
```

To fill or stroke a shape with a gradient on the web and iOS, define the gradient in the same `svg` and name its `id`:

```contract
component App:
  view:
    svg width=48 height=48 viewBox="0 0 48 48":
      defs:
        linearGradient id="mark" x1="0" y1="0" x2="0" y2="1":
          stop offset="0" stop-color="#0088FF"
          stop offset="1" stop-color="#6600FF"
      rect x=4 y=4 width=40 height=40 fill="url(#mark)"
```

On iOS, also follow these rules:

- Write the gradient's attributes and the painted shape's geometry as literals. For a gradient stroke, write `stroke-width` and `stroke-opacity` as literals too.
- Write `url(#id)` alone, without a fallback colour after it.
- In place of `spreadMethod="repeat"` or `"reflect"`, repeat the stops.

On macOS, Android, Linux and Windows, use an `image` with a PNG of the finished drawing.

### HTML names with another spelling

`div`, `a` (with content, attributes or children) and `img` compile as `view`, `link` and `image`. These names are refused, and the message gives the one to use:

| Name | Write |
| --- | --- |
| `span`, `b`, `i`, `small`, `code`, `pre`, `paragraph`, `subtitle` | `text`, styled with attributes |
| `heading` | `h1` to `h6` |
| `br` | A new `text`, or `\n` with `white-space="pre-line"` |
| `form` | Nothing. Enter in a field is its `submit`, and a `button` has `press`. |
| `hstack`, `vstack`, `stack`, `flex` | `row` or `column` |
| `container`, `card` | `view` (or `column`, `row`), styled with a `style` |
| `divider` | `hr` |
| `grid` | `view display="grid"` |
| `spacer` | `view flex=1` |
| `picture`, `icon` | `image` |
| `title`, `meta` | `head` |

The compiler also refuses unsupported SVG tags (`textPath`, `feImage`, `hatch`, `hatchpath`, `mesh`, `meshgradient`, `solidcolor`, `animate`, `animateTransform`, `animateMotion` and `set`) with targeted messages.

### Attributes

An attribute is a CSS property (`padding`, `font-size`), an HTML or ARIA attribute (`href`, `aria-label`), an [event](#events), or one of Exact's own. Exact's own names start with `-exact-`, use camel case (such as `testId`), or use hyphenated names (such as `estimated-item-height` and `reach-margin`).

- A length without a unit is in pixels: `padding=12`.
- `position` takes `"static"`, `"relative"`, `"absolute"`, `"sticky"` or, on the web and Linux, [`"fixed"`](styles.md#pin-a-header-or-button-to-the-window).
- `data-` attributes need an entry in the `data` list of [app.json](../../@main/contract/reference/APP-JSON.md).
- A few attributes belong to one platform and carry its name, such as `apple.allowsMagnification` on an `iframe`.

[Web elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) lists the CSS that the web host accepts, and [Style and lay out an app](styles.md) shows it on each host.

The size rows accept lengths, percentages and the [intrinsic sizing keywords](styles.md#size-a-box-to-its-content) on every host.

| Rows | Keywords |
| --- | --- |
| `width`, `height`, `min-width`, `min-height` | `auto`, `min-content`, `max-content`, `fit-content` |
| `max-width`, `max-height` | `none`, `min-content`, `max-content`, `fit-content` |

### Style parts and states

A part styles a piece that the host draws inside an element. A state styles an element while it is hovered, pressed, focused, disabled, checked or marked destructive. Write either as an indented block, in a `style` or under an element, before the children.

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

Linux refuses the `::slider-track` in this example. Android draws the track 6 px high. iOS and macOS accept the block and keep the look of their own sliders.

| Part | Element | Rows | Hosts |
| --- | --- | --- | --- |
| `::placeholder` | `input`, `textarea` | `color` | All five, Windows |
| `::selection` | A field, `text`, or a container | `color`, `background-color` | Web, iOS, macOS, Android (Android draws the selection of a `text` in the platform's color) |
| `::backdrop` | `dialog` | `background-color`, `backdrop-filter` | Web, iOS painted panels, macOS panel previews, Android, Windows and Linux (colour only on Linux) |
| `::slider-track` | A range `input` | `height`, `background-color` | Web, iOS, macOS, Android |
| `::slider-fill` | A range `input` | `background-color` | Web, iOS, macOS, Android |
| `::slider-thumb` | A range `input` | `width`, `background-color`, `box-shadow`, `transition` | Web, iOS, macOS, Android |
| `::color-swatch` | A colour `input` | `border-width`, `border-radius` | Web, iOS, macOS, Android |
| `::view-transition-new`, `::view-transition-old` | The element with a route's `navigationKey` | `animation` | Web, iOS and Android. macOS, Linux and Windows change the page at once |

Only the web draws `::selection` and `::color-swatch`. The slider parts are drawn on the web and Android, where Android leaves out the `box-shadow` and `transition` of the thumb. The other hosts in the table accept these parts without drawing them.

Slider part colours must be 6- or 8-digit hex literals (`#RRGGBB` or `#RRGGBBAA`), and `transition` on `::slider-thumb` accepts a single easing transition on `box-shadow`. `:hover::slider-thumb` and `:active::slider-thumb` set the shadow of the thumb in those states.

| State | Hosts |
| --- | --- |
| `:hover` | Web, iOS, macOS, Android and Linux. iOS and macOS draw `opacity`, `scale` and `background-color`, with [limits on colour roles](styles.md#states). Android and Linux draw every row but `box-shadow` and `outline`. |
| `:focus-visible` | Web, iOS, macOS and Linux. iOS and macOS draw `opacity`, `scale` and `background-color` on a keyboard stop. iOS also draws a [solid outline](styles.md#states). Linux draws every row but `box-shadow` and `outline`. The other hosts accept the block and show the resting style. |
| `:active` | Web, iOS, macOS, Android, Linux. The four native hosts take `background-color`, `opacity` and `scale` only (`color` and `cursor` are web-only). Windows refuses the block. |
| `#name:` in one of these three | Web. In `:hover` also Android and Linux. In `:focus-visible` also Linux. In `:active` also iOS, Android and Linux, with the rows of the line above; macOS accepts the same rows and shows the child's resting style, and Windows refuses the block. In `:hover` and `:focus-visible`, the other hosts accept it and show the resting style. |
| `:has(:active)` | Web and iOS. A literal `background-color` on the container while a descendant is pressed. |
| `:disabled`, `:checked`, `:destructive` | All five, Windows. `:destructive` reads a `button`'s [`destructive` flag](styles.md#states), and other elements refuse it. |

The table describes the default renderer. There, Windows accepts `:hover` and `:focus-visible` and shows the resting style. With the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer):

- **Windows** draws `background-color`, `color`, `border-color` and `opacity` in `:hover` and `:focus-visible`, on the element or a child that it names, and refuses `scale` there. In `:active` it draws `background-color` and refuses the other rows and `#name:`. See [state styles on Windows](platforms/windows.md#before-you-ship).
- **Linux** leaves out `scale` in `:hover`, `:focus-visible` and `:active`, also for a child that they name.
- **Android** leaves out `:hover`, also for a child that it names.

A native control draws its own states, so most state blocks need an element that you style yourself, such as a `button` with `appearance="none"` (`lower-state-target`). Native buttons and list rows still accept `:active`, list rows also accept `:has(:active)`, and native controls accept `:focus-visible` with `outline*` rows. `:hover`, `:focus-visible` and `:has(:active)` require literal rows (`lower-state-literal`), while `:active`, `:disabled`, `:checked` and `:destructive` accept expressions on an element (inside a plain `style`, all rows are literals).

An element's own `:hover`, `:focus-visible` or `:active` can hold blocks for the children it names: `#dot:` and rows, which are literals. The name is the `id` of an element inside it, written in the same component and outside any `for` between the two (`syntax-state`). A `style`, an `atom` and `@media` take no such blocks. [Styles](styles.md) has an example.

An element accepts `@media` with `min-width` or `max-width`. Put `prefers-reduced-motion: reduce` in a `style`.

### Popover position-area

`position-area` places a [popover](interactions.md#popovers) relative to its button. To open below the button and line up their starting edges, use `position-area="block-end span-inline-end"`. The left edges line up in a left-to-right document and the right edges line up in a right-to-left document.

Each physical side in the table has a logical spelling. Replace `top` with `block-start`, `bottom` with `block-end`, `left` with `inline-start` and `right` with `inline-end` throughout a value, including after `span-`. Keep `span-all` as written. In a right-to-left document, `inline-start` is right and `inline-end` is left. Physical sides stay fixed.

The web follows the document direction. Linux menus take a literal area and follow the root view’s direction. On iOS and macOS the first word gives an anchored panel its preferred side in the root view’s direction. The system centers the panel on that side and places menus itself. Omit the property or use `center` or `none` for the system default on Apple devices. Android places panels and menus in a literal area, in the root view’s direction, and centers those without a `position-area` or a `position-anchor` on the screen.

| Side | Values |
| --- | --- |
| Above | `top`, `top span-left`, `top span-right`, `top span-all` |
| Below | `bottom`, `bottom span-left`, `bottom span-right`, `bottom span-all` |
| Left | `left`, `left span-top`, `left span-bottom`, `left span-all` |
| Right | `right`, `right span-top`, `right span-bottom`, `right span-all` |
| Corners | `top left`, `top right`, `bottom left`, `bottom right` |
| Over the button | `center` |
| Not set | `none` |

On the web, iOS, macOS, Linux and Android, use [`anchor-name` and `position-anchor`](interactions.md#popovers) to choose another box in place of the button. `span-right` starts the popover at the anchor’s left edge and extends it to the right. The other `span-` values follow the same pattern.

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

The tables give the values in order. **Hosts** lists the hosts whose `exact check` accepts the event. See [Interactions across hosts](interactions.md) for which events each host sends.

### Controls

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `press` | A control or a hidden mark | | `MouseEvent` | Web, iOS, Android, macOS, Linux and Windows supply the [local point and click count](motion.md#locate-a-press). On iOS and Android, use an ordinary button. Native actions such as alert buttons have neither. |
| `input`, `change` | A text field, `textarea` or `select` | `value: string`, or `value: Id<T>` from a [`select` with an ID as its value](controls.md#choose-one-entity-by-its-id) | `InputEvent` | All five |
| `change` | A `select multiple` | `values: string[]` | `InputEvent` | Web, iOS search and macOS search |
| `input`, `change` | A range `input` | `value: number` | `InputEvent` | All five |
| `change`, `input` | A checkbox or switch | `checked: bool` | `InputEvent` | Web, iOS, macOS, Android, Linux, Windows. |
| `input`, `change` | A radio `input` | `value: string` | `InputEvent` | Windows |
| `change`, `input` | A file `input` | `files: Picked[]` | `InputEvent` | iOS, macOS, Android, Linux and Windows. The web needs [a module that picks files](../../@main/web/DATA.md) and refuses the `InputEvent` record. |
| `cancel` | A file `input` | | | The same as `change` on a file `input` |
| `submit` | A single-line `input` (not `textarea`) | | | All five |
| `beforeinput` | A plain text `input` or `textarea` | | `InputEvent` | Web |
| `compositionstart` | A plain text `input` or `textarea` | `value: string` (the whole field) | `CompositionEvent` | Web, iOS, macOS, Android, Windows |
| `compositionend` | A plain text `input` or `textarea` | `value: string` (the whole field) | `CompositionEvent` | Web, iOS, macOS, Android |
| `select` | A text field | | `InputEvent` | Web |
| `select` | A Markdown editor | `selection: MarkdownSelection` | | Web, Linux |
| `selectionchange` | A text field | | `InputEvent` | Web, iOS, macOS |
| `selectionchange` | A plain text `input` or `textarea` | | `TextRange`, in place of the `InputEvent` | Web, iOS, macOS |
| `press` | A button with `-exact-menu="selection"` or `"selection only"` | | `MouseEvent` or [`TextRange`](#replace-a-range-later) | iOS, macOS |
| `selectionchange` | A `text`. On iOS, macOS, Android and Linux it also needs `user-select="text"` | | `Selection` | Web, iOS, macOS, Android, Linux |
| `selectionchange` | A [preview column with `data-markdown-source`](../../@main/web/DATA.md#quote-across-a-markdown-preview) | | `Selection` | Web |
| `atompress` | [Text or a field with `atoms`](#press-a-pill) | | `AtomEvent` | [Web](../../@main/web/DATA.md#open-something-from-a-label-in-a-message), iOS, macOS, Android (`text`) |

`select` on a text field always passes its record, so its action must take it.

In a Markdown editor, `select` tells a toolbar which formats are active. It runs when the editor gets the focus and whenever the formats at the caret or across the selection change. The web also runs it for other moves of the selection. On Linux a `readonly` editor shows a preview and does not run it. `formats` holds the formats that the whole selection has, separated by spaces: `bold`, `italic`, `code`, `strike`, `link`, `heading1` to `heading6`, `bullet`, `ordered`, `task`, `quote` and `codeblock`. `mixed` is `true` when parts of the selection differ. `link` is the address of the link. `unavailable` names the `format` commands that cannot run there, as in a code block.

```contract
component App:
  state body = "Some **bold** text."
  state formats = ""
  action remember(s: MarkdownSelection):
    formats = s.formats
  action bold:
    format("draft", "bold")
  view:
    column:
      button "Bold" press=bold retainFocus=true aria-pressed=(` ${formats} `.includes(" bold "))
      textarea id="draft" aria-label="Draft" bind=body markup="markdown" select=remember
```

An input method, such as a Japanese keyboard, writes provisional text and confirms it later. `compositionstart` runs once as this begins, with the field as it was. Windows reports the start only and refuses `compositionstart` on password fields. On the web, iOS, macOS and Android, `compositionend` follows every start, also when the person cancels, the field loses the focus or the app disables it. So a flag that hides suggestions in the meantime is always cleared:

```contract
component App:
  state word = ""
  state composing = false
  action begin(value: string, e: CompositionEvent):
    composing = true
  action finish(value: string, e: CompositionEvent):
    composing = false
  action edit(value: string):
    word = value
  view:
    column(gap=8):
      input(value=word, input=edit, compositionstart=begin, compositionend=finish, aria-label="Word")
      if !composing && word != "":
        text(`Suggestions for ${word}`)
```

On the web, iOS, macOS, Android and Windows, `input` also runs for each change during composition, with `isComposing` true. Confirming the same text sends no second `input`. On Linux, `input` runs when the text is confirmed. Some Android keyboards compose every word, English ones too, so do not wait for the end to search as a person types.

If your action gives the field another `value` in between, such as the text in capitals, the field on the web, macOS and Android keeps the marked text and takes the new value when the composition ends. A press on a button ends it first, so a Send button finds the whole text and a Clear button empties the field. Leaving the field or the app ends it too.

`selectionStart` and `selectionEnd` of `input` are the selection after the edit on the web. They are too in a field on iOS and in a `textarea` on macOS that also has `selectionchange`. Everywhere else both are 0.

There is no `compositionupdate`. `compositionstart` carries only the old text, so on its own it leaves an `input` or `textarea` with `value` read-only. Add `input`, `change` or `compositionend`. To leave Enter or Escape to the input method, read `isComposing` of the `KeyboardEvent`.

`beforeinput` runs before the field changes. The record holds the value and the selection as they are, and `inputType` and `data` name the [edit that the browser proposes](https://www.w3.org/TR/input-events-2/#interface-InputEvent-Attributes). `preventDefault()` stops the edit where `cancelable` is true, which it is not while an input method composes. An app with an undo history of its own can answer the browser’s Undo this way:

```contract
component App:
  state words = "One"
  state undone = 0
  action edit(value: string):
    words = value
  action before(e: InputEvent):
    if e.inputType == "historyUndo":
      preventDefault()
      undone = undone + 1
  view:
    column gap=8:
      textarea value=words input=edit beforeinput=before aria-label="Page"
      text `Undone ${undone}`
```

A browser offers Undo only while the field has an edit of its own to undo. When the app writes the value, that history can be empty, and then no `beforeinput` comes from the menu.

### Focus

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `focus`, `blur` | The control itself | | `FocusEvent` | All five. On iOS, Android and Linux, only text fields send these events. |
| `focusin`, `focusout` | The control or an ancestor | | `FocusEvent` | All five. On iOS, Android and Linux, listen for focus on text fields. |
| `accessibilityfocuschange` | Any element | `within: bool` | | iOS. See [when it runs](accessibility.md#know-when-voiceover-is-in-a-group). |

On the web, iOS, macOS, Android and Linux, use `within` to close a popup only when focus leaves it. Moving from First to Last keeps this popup open. Moving to Outside closes it.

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
          input aria-label="First" placeholder="First"
          input aria-label="Last" placeholder="Last"
      input aria-label="Outside" placeholder="Outside"
```

On `focusout` and `blur`, the other element is where focus goes. On `focusin` and `focus`, it is where focus came from. Each listener gets `within = true` if that element is the listener itself or one of its descendants. This follows the document tree even for popovers and dialogs. No IDs are needed. If there is no other element, `within` is false. A move between two elements sends the loss first, and each of the two events names the other element.

On the web, only the nearest listener to the focused control hears `focusin` or `focusout`. The listeners around it hear the event too if a listener outside the nearest one reads `within`. To keep the event from them, call `stopPropagation()` in the action.

`target` is the focused control's ID, or `""` if it has none. `relatedTarget` is the other element's ID, or `none` if the element or its ID is missing. If you save a focus event in state, `within` keeps the answer from when the listener ran. Comparing two focus events with `==` or `!=` compares all three fields.

On Android and Linux, text fields send the focus events. On Linux, the other element can also be a button or another control that has the focus. On Android, it can be a `canvas` or `view` with `tabindex` and `keydown` or `keyup`, an `iframe` or a module’s view.

On Android, a press on a button leaves the focus in the field. [Tab also reaches the buttons](accessibility.md#focus) in an app that has a slider, a `canvas` or `view` that takes keys as above, or a text field with its own `keydown`, `keyup` or `keycapture` (or a `keycapture` around it). When Tab moves the focus between a field and a button or slider, `relatedTarget` is `none`. A tab of a tab bar that Android draws itself is the exception: `relatedTarget` then holds the ID of the tab, if it has one.

In a native app, a field that stays focused while its window is in the background sends no event. If the platform does take the focus from it, `relatedTarget` is `none`.

On iOS, text fields send the focus events. The other element can also be a `canvas` or `view` with `tabindex` and `keydown` or `keyup`. A press on a button leaves the focus in the field.

On macOS, text fields, toolbar search, buttons and views with `tabindex` can send these events. A control can be the other element even when it has no focus handler.

Windows refuses all four focus events.

### Keys

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `keydown` | A field, a `main` or a focusable element | `key: string` | `KeyboardEvent` | All five |
| `keyup` | The same | `key: string` | `KeyboardEvent` | All but Windows |
| `keycapture` | The same | `key: string` | `KeyboardEvent` | All but Windows |

Android sends them only from a focused text field, `canvas` or `view` with `tabindex`, and [needs an action on that element or a `keycapture` around the field](interactions.md#keyboard). Linux sends only `keydown`, [from the focused element out to the page or the open dialog](interactions.md#keyboard). In a Linux app with a `canvas` drawer, only a focused field sends it. `exact check linux` refuses `keydown` in an app with `worlds`. On Windows, a text field [keeps the keys that it uses](interactions.md#keyboard).

`keydown` goes from the focused element out to the root. `keycapture` goes the other way, before it. On Linux, a literal `tabindex=0` lets a `view` without `press` take the focus, as in `column tabindex=0 keydown=key`. `exact check linux` refuses any other `tabindex` value.

### Pointer

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `pointerdown`, `pointerup`, `pointermove` | Any element | | `PointerEvent` | Web, macOS. iOS on a [button, box, range or text](interactions.md#track-one-hold). Android: any element but a text field, an `iframe`, a native view and text inside other text. Windows: any element but a text field and text inside other text. [Linux](interactions.md#track-one-hold): as Android, and not inside a button or a link |
| `pointercancel` | Any element | | `PointerEvent` | Web, macOS. iOS on a button, box, range or text. Android, Windows and Linux: as `pointerdown` |
| `hover` | Any element | `hovered: bool` | [`HoverEvent`](interactions.md#place-a-card-beside-the-hovered-element) or `PointerEvent` | All five, Windows. The web, iOS, macOS, Android and Linux accept `PointerEvent`. The web, iOS, macOS and Linux accept `HoverEvent`, including on text inside other text. Windows takes just the boolean and sends `hover` on text inside other text. On Android, the canvas sends `hover` only to handlers that take the pointer. A module’s native view can send the boolean alone. Android refuses the pointer on a text field, an `iframe`, a native view or a `text` inside another `text`. |
| `contextmenu` | Any element | | `PointerEvent` | All five. Only the web, iOS, macOS and Android send the record. |
| `dblclick` | Any element | | `TapEvent` | All five. Every host except macOS needs a matching `gesture`. macOS refuses the record. |
| `longpress` | Any element | | | All five. The web, iOS, macOS and Android need a matching `gesture`. macOS sends it from a button, a box, a text or an image. Linux needs `gesture="long-press(…); pan; sequence(0, 1)"` on a container. |
| `swipeleft`, `swiperight` | Any element | | | All five, with a matching `gesture`. |
| `wheel` | Any element | | `WheelEvent` | Web, macOS |
| `pan` | Any element | `dx: number`, `dy: number` | | Web, iOS, macOS, Android. Android refuses it beside `gesture`, `reorderFor`, `heightDragFor` or `transformDragFor`. Web, iOS and macOS also take [`(off ? none : action)`](interactions.md#turn-a-pan-off). |
| `pancancel` | An element with `pan` | | | Web, iOS, macOS, Android |
| `panrelease` | Any element | `vx: number`, `vy: number` | [`PanEvent`](motion.md#tell-one-pan-from-another) | All five. iOS and macOS need `pan` or a matching `gesture`. Linux needs `gesture="long-press(…); pan; sequence(0, 1)"`, or `pan(x)` with `pan(y)`. The record needs a matching `gesture`. |
| `pinch`, `pinchrelease` | Any element | `scale: number`, `x: number`, `y: number` | | Web, Android, iOS, macOS, with a [`pinch(...)`](motion.md#pinch-a-grid-or-a-map) in the `gesture` |

On the web, iOS and macOS, `characterRange` says which character of a `text` the pointer is on:

```contract
component App:
  state start = -1
  action inspect(e: PointerEvent):
    start = e.characterRange?.start ?? -1
  view:
    column:
      text "🍵生の声を生かす" contextmenu=inspect
      text `${start}`
```

`start` and `end` are the offsets that `selectionchange` gives: UTF-16 units of the string, with `end` after the character. The first 生 is 2 to 3 and the second is 6 to 7. Both halves of a glyph give the same range, and 👨‍👩‍👧 is one character. The field is `none` when the pointer is not on a character, when the menu came from the keyboard, and when the element with the handler is not a `text`. iOS and macOS measure it for `contextmenu` and `hover`. The other hosts refuse it.

On a web page in iOS Safari, `-webkit-touch-callout="none"` suppresses the menu that opens when you hold a link or an image. A tap still works. The setting applies to descendants. Set `-webkit-touch-callout="default"` on a child to restore the menu. Native hosts and browsers without this WebKit property ignore it. It leaves app menus declared with `contextPopover` and drag gestures alone.

Give the element the matching `gesture`. Use `tap(taps=2)` for `dblclick`, `long-press(…)` for `longpress`, and `swipe(left)` or `swipe(right)` for the swipes. Linux requires [longer forms for double taps and holds](interactions.md#gestures-and-pointer-events).

On the web, Android and Linux, `exact check` refuses all four events on an element without a `gesture`. macOS refuses `longpress` and both swipes on that element. On iOS, a gesture, reorder or drag handle elsewhere in the app can let the check pass even when the element lacks its own gesture.

On macOS, `dblclick` is the exception and needs no `gesture`. It works on a button, a box, a text, an image or an SVG, and `exact check macos` refuses it on other elements. If the element has a `gesture` for another event, add the tap to it, as in `gesture="swipe(left); tap(taps=2)"`. For `longpress` on macOS, write `gesture="long-press"` to use the system's hold time, or set the time in seconds, as in `gesture="long-press(duration=0.6)"`.

macOS refuses a `TapEvent` in `dblclick`. To read where a double click was there, take a `MouseEvent` in `press`. Its `detail` is 2 on the second click. On the web, iOS, Android and Linux, take a `TapEvent` in the `dblclick` action to read where the tap ended, with a `tap(taps=2)` clause in the `gesture`. Linux accepts the tap as part of a [photo transform gesture](motion.md#gestures).

These events end a drag that resizes or moves an element:

| Event | Values | Hosts |
| --- | --- | --- |
| `heightrelease` | `height: number`, `velocity: number` | All five, with `heightDragFor` |
| `detentrelease` | `target: number`, `velocity: number` | All five. The web and iOS need a matching `gesture` (`detents(translate, …)`). Linux needs `gesture="detents(translate, …, scroll=handoff)"` on a container. |
| `transformgeometry` | `bw: number`, `bh: number`, `pw: number`, `ph: number` (the size of the box and its parent) | All five. Use it with `transformrelease`. The web and iOS need `transformDragFor`. On the web, omit `gesture` on the handle. |
| `transformrelease` | `x`, `y`, `scale`, `vx`, `vy`, `vscale`, all `number` | All five with `transformDragFor`. For release alone, the web, iOS and Android also accept `gesture="photo-transform(...)"`. |

`heightDragFor` needs a target whose `height` is a number in state on the web, and a `border-box` container with a numeric `height` on Linux.

### Scrolling and layout

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `scroll` | `scroll`, `list` | `scrollLeft: number`, `scrollTop: number` | `ScrollEvent` | All five. On an `iframe`, [iOS and macOS with a local document](#open-a-document-where-the-person-left-it), without the `ScrollEvent`. |
| `scrollend` | `scroll`, `list` | | | Web, iOS, macOS and Android. On Linux, [bind `scroll` too](interactions.md#scrolling), and do not rely on it to mark the end. |
| `scrolldragstart` | `scroll`, `list` | | | Standalone iOS, Android, macOS. `exact check web` warns and the web build omits the handler. |
| `scrolldragend` | `scroll`, `list` | | `ScrollDragEvent` | Standalone iOS, Android, macOS. `exact check web` warns and the web build omits the handler. See [when it runs](interactions.md#hold-new-rows-while-a-finger-drags-a-list). |
| `scrollsnapchange` | `scroll`, `list` | | `SnapEvent` | Web, standalone iOS, macOS, Android. See [when it runs](interactions.md#know-which-card-a-scroll-rests-on). |
| `reachstart`, `reachend` | A virtualized `list` with one `for` | | | All five, Windows |
| `refresh` | `scroll`, `list` | | | Web, iOS, macOS, Android. Linux accepts it without effect, so [use a button](interactions.md#pull-to-refresh) there. |
| `resize` | Any element | `width: number`, `height: number` | `DOMRectReadOnly` | Web, macOS, Linux, Android, and iOS without a `canvas` drawer, `surfaces` or `worlds`. The web reports the border box and refuses the record. The other hosts report the content box, without padding and border. For the start and end of a window drag on iPad and Mac, read [`windowResize()`](windows.md#window-size-and-relaunch). |
| `truncationchange` | `text`, `p` | `truncated: bool` | | Web, macOS, standalone iOS without a collection, a `canvas` drawer, `surfaces` or `worlds`, Android. See [when it runs](styles.md#offer-the-full-text-when-a-label-is-cut). |
| `intersect` | Any element | | `IntersectionObserverEntry` | Web, macOS, Linux, and iOS without a `canvas` drawer, `surfaces` or `worlds`. See [when it runs](interactions.md#know-when-an-element-comes-into-view). |
| `keyboardgeometrychange` | The root `main` | | `KeyboardGeometryEvent` | iOS, macOS, Android, Linux |

### Drag, drop and reorder

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `dragstart` | A `link` with `draggable` and `dataTransfer` | | | iOS, macOS, Android, Linux |
| `dragend` | A `link` with `draggable` and `dataTransfer` | | `DragEvent`, with only `types` and [`dropEffect`](interactions.md#drag-and-drop) filled in | iOS, macOS, Android, Linux. iOS, macOS and Linux send the record. |
| `dragenter`, `dragover`, `dragleave` | Any element | | `DragEvent` | iOS, macOS, Android. Linux needs a drag source in the same app. The web sends `dragenter` and `dragleave` for a drag that an element with `drop` takes, and refuses `dragover`. |
| `drop` | A drop target | | `DragEvent` | On iOS, omitting `dropAccept` takes any typed item from this session. For files use `dropAccept="x-exact/file"`. macOS and Android require `dropAccept`. Linux needs a drag source in the same app. On the web `dropAccept` is optional and [names files, text or links](interactions.md#drag-and-drop), and an action that takes the record needs a module that picks files, unless the element takes only text or links. |
| `reorderdrop` | A vertical virtualized `list` (omit `display="flex"` and `flex-direction="row"`) | `item: string`, `before: string?` | `ReorderEvent` | All five |
| `reorderdrop` | A virtualized `list` with `display="flex"` and `flex-direction="row"` | `item: string`, `before: string?` | `ReorderEvent` | Standalone iOS and macOS |
| `reorderdrop` | A vertical virtualized `list` whose `bind` selects [several rows](interactions.md#drag-and-drop) | `keys: string[]`, `before: string?` | `ReorderEvent` | iOS, macOS |
| `reorderdrop` | One keyed section in a `grouped` or `inset-grouped` list | `item: string`, `before: string?` | `ReorderEvent` | Web, iOS |
| `reorderdrop` | A [fully mounted grid of tiles](interactions.md#reorder-a-grid-of-tiles) | `item: string`, `before: string?` | `ReorderEvent` | Web, iOS, Android |
| `delete` | A `list` row, or a [card](interactions.md#let-people-swipe-a-card-to-delete-it) in a box that runs down the page (swipe to delete) | | `ListActionEvent` | iOS, macOS, Android. Android refuses the record. A card takes none. |

On iOS and macOS, a button’s `press` or a row’s `delete` in a list keyed by strings can call `action archive(e: ListActionEvent)`. Pass no arguments at the call site. The action receives the row key in `e.keys`.

On iOS and macOS the button can also stand in the [menu of a list](interactions.md#long-and-grouped-lists). Give the list `bind=selected contextPopover="actions"`, and write the button in a `column id="actions" role="menu" popover="auto"` outside the list. On iOS give the button `popovertarget="actions" popovertargetaction="hide"`. A long press on iOS or a context click on macOS captures all selected keys on a selected row and one key on any other row. On macOS, a button with `-exact-menu="edit"` or `aria-keyshortcuts` acts on the selection of the focused list. On iPad and macOS, use `aria-keyshortcuts="Meta+C"` for Copy or `aria-keyshortcuts="Meta+X"` for Cut. Leave off `-exact-menu` for these system commands.

On macOS and standalone iOS without Canvas, put `dropAccept="files"` and a `drop` action on a view to receive regular files from Finder or Files. Use [a list of extensions and MIME types](interactions.md#drag-and-drop) to restrict the selection. An app with an `origin` collection cannot receive them. During a drag, `event.types` contains `"Files"`. On drop, `event.files` has a [`Picked`](#records-and-lists) record for each file, in order. Its `path` names a temporary copy, such as `app:/tmp/picked/…/0`. A local module needs `fs.read app:/tmp` to read them, and the session removes the copies when it closes.

During a drag, macOS checks up to 200 items for folders and file types. An unknown type can show a preview. On release, every file must match before any copy starts. A file that is gone by then fails the copy, unless its name already shows a wrong type. Neither leaving the target nor dropping a file of the wrong type sends `error`.

A folder, symbolic link or unreadable file prevents the entire import. If copying fails, the preview ends with `dragleave`. Then the target’s `error` action receives `"copy-failed"` once, and `drop` never runs. Removing or replacing the row during the copy discards the result.

On iOS, omit the `error` action. If any file cannot be copied, the target receives `dragleave` and no `drop`. If the app calls no module that requires `fs.read` or `fs.write`, Exact deletes the copies after the drop action runs.

### Clipboard

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `copy` | A text field, or an element that takes the focus (`tabindex`) | | `ClipboardEvent` | Web |
| `cut` | An element that takes the focus (`tabindex`) | | `ClipboardEvent` | Web |
| `paste` | A `textarea` or text `input`. On the web also an element that takes the focus (`tabindex`). On iOS and macOS also a virtualized `list` with `bind`. | | `ClipboardEvent` | Web, iOS, macOS. On the web, an action that reads `files` needs [a module that picks files](../../@main/web/DATA.md). |

`paste` is sent before the text goes into the field, unless files from an earlier paste are still being copied. Copied files, or a picture with no text beside it, arrive in `files` instead, and the field stays as it was. A picture arrives as `image.png`, but on iOS it keeps its format, such as `image.jpeg`, and its name if it has one. Each entry is a `Picked` record with the file’s name, type and size. Use `e.files.map(f => f.path)` for the paths. On iOS and macOS `path` names a copy, such as `app:/tmp/picked/…/report.pdf`. A local module needs `fs.read app:/tmp` to read it. The session or the system removes these copies, so move the ones the app keeps. An iOS or macOS app with an `origin` collection cannot use `paste`. On the web each entry is the record that the app’s `pickFiles` returns. To keep pasted text out of the field on the web, call `preventDefault()` in the action. A `password`, `search` or `multiple` input refuses `paste`, and so does the text field of an alert on iOS.

A [bound list](interactions.md#long-and-grouped-lists) runs `paste` on Command-V while it has the focus, even without rows. It receives text, not files. `e.items` holds the `ClipboardItem` records that the same session last wrote with `writeItems`, or nothing once something else is on the clipboard. The web refuses `e.items`.

On the web, an element with `tabindex`, such as a `role="grid"` or a `canvas`, gets `copy`, `cut` and `paste` while it or an element inside it has the focus. The nearest element with the handler gets the event. A field inside keeps its own copy, cut and paste, except that a read-only field passes them on. While any text is selected, on the page, inside the element or in a field, the browser handles that text and no `copy` or `cut` action runs. Firefox does not tell a page what is selected in an `email` or `number` field, so there a `copy` action on such a field always runs. To copy what the app chose when nothing is selected, call `preventDefault()` and [`copyText`](#text-and-the-clipboard) in the `copy` action. A `cut` action does the same and then removes what it copied:

```contract
component Sheet:
  state cell = "42"
  action copied(e: ClipboardEvent):
    preventDefault()
    copyText(cell)
  action removed(e: ClipboardEvent):
    copied(e)
    cell = ""
  action pasted(e: ClipboardEvent):
    cell = e.text
  view:
    column role="grid" tabindex=0 aria-label="Budget" copy=copied cut=removed paste=pasted:
      text cell
```

To put text on the clipboard at another time, call `copyText` from any action.

### Dialogs, popovers and navigation

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `close`, `cancel` | `dialog` | | | All five |
| `close` | `iframe` | | | macOS, Windows and Linux with a local document, `sandbox="allow-scripts"` and a `message` handler. Windows and Linux also with `navigate` in place of `message`. |
| `toggle` | An element with `popover` | | `ToggleEvent` | Web, macOS |
| `toggle` | A `details` with `open` | | `ToggleEvent` | All five, Windows |
| `toggle` | An `input type="search"` in a [route's `header`](navigation.md#put-controls-beside-the-search-field) | | `ToggleEvent` | iOS |
| `toggle` | A row or card [with `delete`](interactions.md#know-when-a-row-shows-delete) | | `ToggleEvent` | iOS, Android, macOS |
| `toggle` | A `scroll` with `swipeLeading` or `swipeTrailing` actions | | `ToggleEvent` | iOS, macOS, the web. The web takes only `swipeTrailing`. |
| `cancel` | An `input type="search"` inline or in a [route's `header`](navigation.md#put-controls-beside-the-search-field) | | | Only iOS sends it. On a native inline field, `cancel=clear` shows Cancel while editing. Clear the bound query in `clear`. Cancel discards marked text and dismisses the keyboard. The × clears the query and keeps editing. Search keeps the query and dismisses the keyboard. |
| `navigate` | The root with `navigationKey` | `location: string` (optional; no call-site arguments) | | All five |
| `historyswipe` | The root with `navigationKey` | | `HistorySwipeEvent` | macOS |
| `beforeunload` | Any element | | | Web |
| `beforeunload` | One `column`, `row` or `box` that is [always at the root](windows.md#finish-work-before-a-window-closes) | | | Linux |

### Media

| Event | On | Values | Hosts |
| --- | --- | --- | --- |
| `load` | `image`, `iframe` | An optional `ImageLoadEvent` on an `image`. An `iframe` passes no record. | On an `image`, web, iOS, macOS, Android, Linux and Windows. On an `iframe`, Android, web previews, local iOS and macOS documents, Windows and Linux. Android, Windows and Linux send one event per successful main document. |
| `error` | `image`, `video`, `audio`, `canvas`, a file `input`, a Finder drop target | `message: string` | All five and Windows on an `image`. Web, Android and standalone iOS and macOS on a `video` or `audio`. Linux on a `video`. Web, iOS, macOS, Android, Linux and Windows on a `canvas` that the app's own Rust draws, listed under `surfaces` in `app.json`. Web on a `canvas` that shows a game listed under `web_worlds` in `app.json`. Android, iOS, Linux, macOS and Windows on a [file `input`](#records-and-lists), and the web on one with `webkitdirectory`. macOS on a [Finder drop target](#drag-drop-and-reorder). |
| `play`, `pause`, `ended` | `video`, `audio` | | Web, Android and standalone iOS and macOS. Linux on a `video`. |
| `waiting` | `video`, `audio` | | Web. Standalone iOS and macOS on an `audio`. |
| `playing` | `video`, `audio` | `currentTime: number` (optional), the second from which it runs | Web, Android and standalone iOS and macOS. Linux on a `video`. |
| `seeked` | `video`, `audio` | | Web. Standalone iOS and macOS on a `video` when a `fastSeek` or `currentTime` move finishes, even while paused. A newer seek or a change of `src` cancels the pending event. |
| `loadedmetadata`, `canplay`, `seeking`, `volumechange` | `video`, `audio` | | Web |
| `timeupdate` | `video`, `audio` | `currentTime: number`, about [four times a second](#line-up-text-with-a-sound) | Web, Android and standalone iOS and macOS. Linux on a `video`. |
| `durationchange` | `video`, `audio` | `duration: number` | Web, Android and standalone iOS and macOS. Linux on a `video`. |
| `ratechange` | `video`, `audio` | `playbackRate: number` (optional), the [new speed](https://developer.mozilla.org/en-US/docs/Web/API/HTMLMediaElement/ratechange_event) | Web. Standalone iOS and macOS on a `video`. |
| `fullscreenchange` | The element entering or leaving full screen | `fullscreen: bool` | Web |
| `enterpictureinpicture`, `leavepictureinpicture` | `video`, `image` | | Web, Android and standalone iOS and macOS on a `video` with a `src` |
| `pictureinpictureerror` | `video`, `image` | `message: string` | Web, Android and standalone iOS and macOS on a `video` with a `src` |
| `seekbackward`, `seekforward`, `seekto`, `previoustrack`, `nexttrack`, `stop` | `video` or `audio` with `metadata` | Record: `MediaSessionActionDetails` | None yet |
| `midimessage` | Any element | Record: `MIDIMessageEvent` | None yet |

### Frames and canvases

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `message` | `canvas`, `iframe` | `data: string` | | Web, iOS, macOS, Android, Linux and Windows raise it on a `canvas` that the app's own Rust draws, listed under `surfaces` in `app.json`. macOS and Android accept it on a bare `canvas`. Web, iOS and Linux accept it on a `canvas` with a drawing module or a game. A macOS, Windows or Linux `iframe` needs local HTML or `data:text/html` with `sandbox="allow-scripts"`. A web `iframe` needs `allow-scripts allow-same-origin` and a configured `web_previews` origin. An Android `iframe` needs [`messageOrigins`](#take-messages-from-a-web-page), and its action takes a `FrameMessage`. |
| `navigate` | `iframe` | | `FrameNavigation` | Android. Windows and Linux with a web page or a document of the app. iOS and macOS with `sandbox=""` or `sandbox="allow-scripts"` |
| `currententrychange`, `navigatesuccess` | `iframe` | | `FrameNavigation` | Android. Windows and Linux with a web page |
| `navigateerror` | `iframe` | | `FrameNavigation` | Android. Windows and Linux with a web page. macOS with `sandbox=""` |
| `newwindow` | `iframe` | | `FrameNewWindow` | Android, with a [`partition`](#open-a-link-in-a-new-tab) |
| `download` | `iframe` | | `FrameDownload` | None yet |
| `capture` | `canvas`, `iframe` | | `FrameCapture` | Android, iOS, macOS and Windows on a `canvas` ([Save a picture of a canvas](#save-a-picture-of-a-canvas)) |
| `userpromptopened` | `iframe` | | `FrameUserPrompt` | None yet |

On Android, use `iframe id="credits" src="https://example.com/" width=300 height=200 load=loaded`. Omit `sandbox` or set `sandbox=""` to keep scripts off. Set `sandbox="allow-scripts"` to run the page’s JavaScript. The page scrolls inside its box. A failed request shows Android’s error page and leaves `loaded` uncalled. Call `reload("credits")` to try again.

An HTML document in a `data:` URL loads nothing from the web in a [standalone iOS app](platforms/ios.md#build-a-standalone-simulator-app) or on macOS, Windows and Linux. On Android it can, as in a browser. A [content security policy](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CSP) in the document stops its pictures and requests there, but not WebRTC. The document can hold PNG, JPEG, WebP and GIF pictures as `data:` addresses. iOS and macOS show no SVG from such an address.

To show a whole message in a scrolling page, let the frame take the height of its document. This example keeps scripts off on Android, macOS, Linux, Windows and standalone iOS. Leave `height` unset. If the message is taller than `max-height`, it scrolls inside the frame.

```contract
component App
  state message = "data:text/html,<p>Hello</p><p>A long message.</p>"
  view
    scroll height="100%"
      text "From: someone"
      iframe src=message sandbox="" aria-label="Message" width="100%" frame-sizing="content-height" max-height=600
      text "Reply"
```

On macOS and in a standalone iOS app, use a bundled HTML file or a `data:text/html` URL. Both are local documents, so neither needs a `responsive-embedded-sizing` meta tag. WebKit measures the document when it loads and again when the width changes. With `frame-sizing="auto"` or no `frame-sizing`, the frame still fits the document when you omit `height`. Set `height` for a fixed frame.

On Android, `frame-sizing="content-height"` needs no permission from the document, whether it is a `data:text/html` page or an HTTPS page. The frame is 150 points tall until the document loads. It then follows changes to the document's width and content. Heights in the document that depend on the window, such as `100vh`, count as zero.

On Windows and Linux, the frame also fits a bundled HTML file or a `data:text/html` URL when you omit `height`, with or without `frame-sizing`. A web page needs a `height` there, and `frame-sizing="content-height"` on it is refused. On the web, `frame-sizing="content-height"` works with a `data:text/html` document, or with a [hosted page that permits it](https://developer.chrome.com/blog/responsive-iframes). For a bound document such as `message` above, set [`web_previews`](../../@main/contract/reference/APP-JSON.md) to `{"origin": "data:"}`.

On Android, Windows and Linux, an `iframe` can be the page of a browser tab. Give it an `id`, keep its `src` at the first address and move it with commands. A new `src` starts a new page with an empty history.

```contract
component App
  state address = "https://example.com/"
  state title = ""
  state back = false
  state problem = ""
  action moved(e: FrameNavigation)
    address = e.url
    title = e.title
    back = e.canGoBack
    problem = ""
  action failed(e: FrameNavigation)
    problem = e.message
  action typed(value: string)
    address = value
  action goBack
    traverseHistory("tab", -1)
  action go
    navigate("tab", address)
  view
    column
      button "Back" press=goBack disabled=(!back)
      input value=address input=typed aria-label="Address" submit=go
      text title
      text problem
      iframe id="tab" src="https://example.com/" sandbox="allow-scripts" height=400 currententrychange=moved navigateerror=failed
```

| Event | Runs |
| --- | --- |
| `currententrychange` | When the page shows another document, or its title or history changes. After a redirect, `e.url` is the final address. |
| `navigatesuccess` | When the document has loaded. |
| `navigateerror` | When a page fails to load. `e.error` is `NetworkError` for a failed request or an HTTP error status, `AbortError` after `stopLoading`, and on Linux also when a link of the page that is still there takes the place of the new one, `InvalidStateError` when `traverseHistory` finds no entry, `NotSupportedError` for an address that has no host or is not HTTP, HTTPS or `about:blank`, and `crashed` when the page’s process ends. `e.message` gives the reason. |
| `navigate` | When someone presses a link that opens in the page. `e.destination` is the link and `e.url` the page that holds it. A web page follows the link without waiting for the action. A message can stay, as below. |

Each event has the page’s `url`, `title`, `canGoBack` and `canGoForward`. `loading` is true from when a document is shown until it has loaded. It stays false while the page waits for a server to answer. The `url` of a `data:text/html` page is `about:blank`. On a document of the app, Windows and Linux report only `navigate`, and `exact check` refuses the other events. All three platforms leave the other fields empty.

To choose what the links of a message do, use a `data:text/html` source with `sandbox=""` and call `preventDefault()` before any branch in the `navigate=` action. The message then stays visible on Android, iOS, macOS, Windows and Linux, and the action can open a link in the browser.

```contract
component App
  action follow(e: FrameNavigation)
    preventDefault()
    if e.destination == "https://example.com/"
      openURL(e.destination)
  view
    iframe src="data:text/html,<a href='https://example.com/'>Read more</a>" sandbox="" height=200 navigate=follow
```

On Android, Windows and Linux, the message reports a pressed HTTP or HTTPS link once in `e.destination`, including a link with `target="_blank"`. A link to `#note` stays in the document. An empty link or a relative path has no public destination. The message blocks those links, automatic refreshes, forms and embedded frames, so none of them sends a request.

No external page loads in the frame, so there is no server redirect to report. Use `openURL` to leave the app or change `src` to show another message. On Android, a `navigate(id, url)` command fails with `NotSupportedError`.

Android reads the decision before it shows the message, so it refuses a conditional veto, and a message without a veto follows its links. On Windows and Linux, a message with `navigate=` stays with or without `preventDefault()`, and its source can also be an HTML file of the app. Without `navigate=`, its links open in the browser on Linux and do nothing on Windows.

On iOS, macOS, Windows and Linux, a chapter can run its own scripts and let the app open a link. Here **Turn** changes the page inside the frame. **Notes** opens the browser and leaves the chapter in place.

```contract
component App
  action follow(e: FrameNavigation)
    if e.destination == "https://example.com/"
      openURL(e.destination)
  view
    iframe src="data:text/html,<p id='page'>Page 1</p><button onclick='page.textContent=`Page 2`'>Turn</button> <a href='https://example.com/'>Notes</a>" sandbox="allow-scripts" height=200 navigate=follow
```

A script that clicks a link by itself gets no report. It can use a person’s press to click a different link, so check `e.destination` before opening it. On iOS and macOS, the first navigation within half a second of a tap or click in that frame can report a same-frame HTTP or HTTPS link. A later script cannot reuse the press. On Windows a new window or a change of `location` during a press can also produce a report.

Use `sandbox="allow-scripts"` only with scripts you trust. On iOS it requires `navigate=`. On macOS, Windows and Linux you can use `message=` instead or together with `navigate=`.

Android reports the links of a document with `sandbox="allow-scripts"` and follows them. `exact check android` refuses `preventDefault()` in the action of such a document, and every platform refuses it for a web page. On the web, the parent cannot observe a cross-origin frame’s redirects. `exact check web` refuses `navigate=` on an iframe.

#### Give a tab its own storage

On Android, `partition="persist:work"` gives an `iframe` cookies and storage of its own and keeps them across launches. Every `iframe` with the same name shares them. An `iframe` without a `partition` uses the cookies that the app’s other web pages use.

```contract
component App
  state problem = ""
  action failed(e: FrameNavigation)
    problem = e.message
  view
    column
      text problem
      iframe id="work" src="https://example.com/" partition="persist:work" height=300 navigateerror=failed
      iframe id="home" src="https://example.com/" partition="persist:home" height=300 navigateerror=failed
```

- A page with a `partition` behaves as a browser tab. It runs scripts and takes no `sandbox`. A link that asks for a new window opens in the same tab, unless the app [opens a new one](#open-a-link-in-a-new-tab).
- Write the name after `persist:`, with 1 to 64 of the characters `A-Z a-z 0-9 . _ -`. Android’s WebView has no storage that lasts only for the session, so `exact check android` refuses `partition="work"`.
- To keep the accounts of an app apart, compute the name: ``partition=`persist:${account}` ``. When it changes, the page of the old account leaves and `src` opens with the storage of the new one. A computed name that breaks the rule above loads nothing, and `navigateerror` reports `NotSupportedError`.
- `clearStorageData("work")` deletes the cookies and storage of the partition of the `iframe` with that `id`, and then loads its page again. Other partitions keep theirs.
- `src` is an HTTPS address.
- The device needs a WebView with [profiles](https://developer.android.com/reference/androidx/webkit/WebViewFeature#MULTI_PROFILE()). Without them the tab loads nothing and `navigateerror` reports `NotSupportedError`. It never uses the shared storage instead.

#### Open a link in a new tab

On Android, `newwindow=` on an `iframe` with a `partition` runs when someone presses a link with `target="_blank"` or a button that calls `window.open`. The page and its history stay as they are. Open the address with `navigate` in another `iframe`. With the same `partition`, the person stays signed in.

```contract
component App
  state opened = false
  action open(e: FrameNewWindow)
    opened = true
    navigate("second", e.url)
  action close
    opened = false
  view
    column
      iframe id="first" src="https://example.com/" partition="persist:work" height=300 newwindow=open
      if opened
        button "Close" press=close
        iframe id="second" src="https://example.com/" partition="persist:work" height=300
```

- `e.url` is an HTTP or HTTPS address. `e.disposition` is `new-window` when the page asks for a window with a size of its own, and otherwise `foreground-tab`.
- A script that opens a window without a press is ignored, and so is a form that posts to a new window.
- The new page has no `window.opener`, so a sign-in that sends its result to the page that opened it does not finish there.

#### Take messages from a web page

On Android, name the origins that you trust in `messageOrigins`, with a space between two. The action of `message=` then takes a `FrameMessage`, and `replyMessage(e.id, text)` answers it.

```contract
component App
  state asked = ""
  state from = ""
  state text = ""
  action ask(e: FrameMessage)
    asked = e.id
    from = e.origin
    text = e.data
  action approve
    replyMessage(asked, "approved")
    asked = ""
  view
    column
      if asked != ""
        text `${from} asks: ${text}`
        button "Approve" press=approve
      iframe id="shop" src="https://shop.example.com/" partition="persist:shop" height=500 messageOrigins="https://shop.example.com https://pay.example.com" message=ask
```

The page posts a string to `parent` and listens for `message`, as a [document of the app](platforms/windows.md#show-an-html-document) does:

```html
<script>
  addEventListener("message", ({ source, data }) => {
    if (source !== window) console.log(data); // "approved"
  });
  parent.postMessage("Pay 12 euros", "*");
</script>
```

- `e.origin` comes from Android, not from the page. If you name more than one origin, compare it before you act on `e.data`.
- An origin has a scheme and a host in lowercase, a port if it is not the usual one, and no path. HTTP works for `localhost` only.
- A page of another origin cannot send, and neither can a frame inside the page. A string that the page posts to its own window for another purpose reaches the app too.
- A message can have 65,536 UTF-16 units. A longer one is dropped.
- The answer goes to the document that asked. It does nothing once that document is gone, even if the next one has the same address, or after 64 later messages.
- Without a `partition`, the page also needs `sandbox="allow-scripts"`.
- The first build of an app that uses `partition` or `messageOrigins` downloads AndroidX WebKit, and needs [Gradle](https://gradle.org/install/) on `PATH`.

On iOS and macOS, use `sandbox=""` for a message that needs no scripts. When someone clicks or taps an HTTP or HTTPS link that targets the same frame, the action receives the link in `e.destination`. The frame blocks the navigation even without `preventDefault()`. The message stays visible and the committed URL in `e.url` stays `about:blank`. To open the link in the default browser, call `openURL` in the action.

```contract
component App
  action follow(e: FrameNavigation)
    openURL(e.destination)
  view
    iframe src="data:text/html,<a href='https://example.com/'>Read more</a>" sandbox="" navigate=follow
```

A link inside the document, such as `<a href="#note">`, scrolls to the element with that `id`, and `<a href="#">` goes to the top. This needs no `navigate=` and no scripts. The document does not load again, and no event runs. On iOS, give the frame a `height`: a frame as high as its document does not move the page around it.

On macOS, the system can end the process that shows a document. The frame is then empty. `navigateerror` tells the app once, with `e.error` as `crashed`, and `reload(id)` opens the document again. `load` runs when it is there.

```contract
component App
  state chapter = "data:text/html;charset=utf-8,%3Cp%3EHello%3C/p%3E"
  state plain = "Hello"
  state broken = false
  action shown
    broken = false
  action lost(e: FrameNavigation)
    broken = true
  action retry
    reload("chapter")
  view
    column
      iframe src=chapter id="chapter" sandbox="" width="100%" height=600 title="Chapter" load=shown navigateerror=lost
      if broken
        text plain
        button "Retry" press=retry
```

Another `src` opens without `reload`. A document that the app has replaced reports nothing. Without `navigateerror=`, the frame says that it cannot display the document. On iOS the document opens again by itself.

#### Search in a document

On iOS and macOS, `openFind(id)` opens the system's Find bar for a local document. The scripts of the document can stay off.

```contract
component App
  state chapter = "data:text/html,<p>The harbour</p><p>Back to the harbour</p>"
  action search
    openFind("chapter")
  view
    column
      button "Find" press=search
      iframe id="chapter" src=chapter sandbox="" title="Chapter" width="100%" height=480
```

Give the frame a `height`. The document scrolls to each match and stays there when the person closes the bar. On macOS the bar is in the frame, and on iOS it is at the keyboard. On macOS, with the focus in the document, <kbd>⌘F</kbd> opens the bar again, and <kbd>⌘G</kbd> and <kbd>⇧⌘G</kbd> go to the next and the previous match. If a command of the app has one of these keys, it runs instead. Another document closes the bar.

#### Save a picture of a canvas

`captureScreenshot` saves a PNG in the app's own files. The `capture` event says when the file is there.

On iOS and macOS, use a standalone app without a `collection`. On these hosts and Windows, name a mounted canvas that a Rust surface draws. For example, if `surfaces` in `app.json` lists `board` and the drawer takes a number called `marks`, use `canvas surface=board(marks=strokes) id="ink" capture=saved width=200 height=100` in place of the canvas and its children below. The PNG holds the surface's pixels after it receives the new value of `strokes`. Clear to `[0.0; 4]` to leave unpainted pixels transparent.

On Windows, the app creates the `app:/tmp` and `app:/cache` folders when it saves. To save in a subfolder, use one that already exists. If the canvas goes away before the write finishes, its replacement receives no event.

On Android, draw with elements inside the canvas.

```contract
component App
  state strokes = 0
  state picture = ""
  state problem = ""
  action sign
    let next = strokes + 1
    strokes = next
    captureScreenshot("ink", `app:/tmp/picture-${next}.png`)
  action saved(e: FrameCapture)
    picture = e.error == "" ? e.path : ""
    problem = e.message
  view
    column
      canvas id="ink" capture=saved width=200 height=100
        svg viewBox="0 0 200 100" width=200 height=100
          path d="M10 30 L190 30" stroke=(strokes > 0 ? "#ff0000" : "none") stroke-width=4 fill="none"
          path d="M10 70 L190 70" stroke=(strokes > 1 ? "#0000ff" : "none") stroke-width=4 fill="none"
      button "Sign and save" press=sign
      if picture != ""
        image picture alt="The signature" width=200 height=100
      text problem
```

Add `"fs.write app:/tmp"` to `grants` in `app.json`. The grant can name a single file or a folder. A path cannot contain `%` or `\`. `exact check` checks literal paths, including calls with a clip. The host checks computed paths before writing. Exact creates missing folders and replaces an earlier file. Give each picture a name of its own, as here, because an `image` on the page keeps showing the file as it first read it.

- The picture includes the line that `sign` draws in the same action. A child hidden behind another route stays hidden.
- On a screen with a scale of 2, a canvas of 200 by 100 gives a PNG of 400 by 200 pixels. `e.width` and `e.height` are in pixels.
- Where nothing is drawn, the PNG is transparent. The canvas’s own `background-color`, border and `opacity` affect only its appearance on the page. On Android, put a `view` with a colour inside the canvas to have a background.
- An `image` that is still loading is not in the picture. Wait for its `load` event.
- `clip=DOMRect(x=0, y=0, width=50, height=50)` saves a part of the canvas, in the units of its `width` and `height`.
- Two commands in one action save two files, and their events run in the same order. `e.path` says which file an event is about.

When there is no file, `e.error` is one of these and `e.message` gives the reason:

| `e.error` | Reason |
| --- | --- |
| `NotAllowedError` | No grant covers the path, or it does not name a file the app can write. |
| `InvalidStateError` | The canvas is unmounted or has no size. |
| `IndexSizeError` | The `clip` is not inside the canvas. |
| `NotSupportedError` | The canvas holds a text field, a video, an `iframe` or a native view. |
| `UnknownError` | The host could not read or write the picture. |

On Android, the picture holds only the elements inside the canvas. `exact check android` refuses `captureScreenshot` with the literal `id` of a canvas with `surface`. In an app that calls `captureScreenshot`, it also refuses `capture` on such a canvas. To save a picture, remove `surface` from that canvas and draw with `image`, `svg` and `text` inside it.

When the app computes the `id` and it names a canvas with `surface`, Android saves nothing and leaves an earlier file as it is. No action hears about it, because that canvas cannot have `capture`.

Linux and the web refuse the command. On the web, call [`toBlob`](https://developer.mozilla.org/en-US/docs/Web/API/HTMLCanvasElement/toBlob) on the canvas in the app's own browser module.

#### Open a document where the person left it

On iOS and macOS, `scrollTop` says where a local document opens, and `scroll` tells the app where the person has scrolled to. The scripts of the document can stay off.

```contract
component App
  state chapter = "one"
  state one = 0
  state two = 0
  derive place = chapter == "one" ? one : two
  derive page = chapter == "one" ? "data:text/html,<h1>One</h1><p style='height:2000px'>The harbour</p>" : "data:text/html,<h1>Two</h1><p style='height:2000px'>The sea</p>"
  action moved(left: number, top: number)
    if chapter == "one"
      one = top
    else
      two = top
  action turn
    chapter = chapter == "one" ? "two" : "one"
  view
    column
      button "Turn" press=turn
      iframe src=page sandbox="" title="Chapter" width="100%" height=480 scrollTop=place scroll=moved
```

Exact applies `scrollTop` once to each document, after its first layout. If the person has scrolled by then, they keep their place. A later value counts for the next document, so an action can store each place in the same state. A document that the app has replaced no longer reports.

The numbers are CSS pixels from the start of the document. The same number shows the same line only at the same width and text size. Give the frame a `height`: without one it is as high as its document and does not scroll. `scrollLeft` works the same way.

In a standalone iPhone or iPad app and on macOS, `scroll-padding-bottom` says how much of the frame a control over it covers, such as a playback bar. The document scrolls behind the control, and its last line scrolls clear of it.

```contract
component App
  state chapter = "data:text/html,<p style='height:2000px'>The harbour</p><p>The end</p>"
  state open = true
  action turn
    open = !open
  view
    view position="relative" height=480
      iframe src=chapter sandbox="" title="Chapter" width="100%" height="100%" scroll-padding-bottom=(open ? 80 : 34)
      button "Player" press=turn position="absolute" left=0 right=0 bottom=0 height=(open ? 80 : 34)
```

Measure from the edge of the frame and include the safe area. For an 80-point player over a 34-point safe area, use 80 when the player is open and 34 when it closes. Changing the padding keeps the document loaded. Use `scroll-padding-top`, `scroll-padding-left` or `scroll-padding-right` for another edge, or `scroll-padding` for all four.

On iPhone and iPad, the reader uses the larger of the safe area and the padding at each edge. With `viewport-fit=cover`, the document handles the safe area and the reader uses the padding alone. **iOS 26 and later** also keep fixed and sticky elements, anchor jumps and scripted scrolling such as `scrollIntoView()` clear of the bar. Earlier versions give you the extra room to scroll by hand.

On macOS, both `sandbox=""` and `sandbox="allow-scripts"` work. macOS 26 and later use the larger of the safe area and the padding. Earlier versions add the padding inside the document and leave safe-area adjustment to WebKit. Other hosts do not support scroll padding on an `iframe`.

### Event records

The fields of each record, in order, with each field's Contract type.

| Record | Fields |
| --- | --- |
| `MouseEvent` | `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `clientX: number`, `clientY: number`, `detail: number`, `offsetX: number`, `offsetY: number` |
| `PointerEvent` | `offsetX: number`, `offsetY: number`, `button: number`, `buttons: number`, `pressure: number`, `pointerType: string`, `pointerId: number`, `clientX: number`, `clientY: number`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `isPrimary: bool`, `characterRange: CharacterRange?` ([web, iOS and macOS](#pointer)) |
| `CharacterRange` | `start: number`, `end: number` |
| `HoverEvent` | `x: number`, `y: number`, `width: number`, `height: number`, `pointerType: string` (`"mouse"` or `"pen"`) |
| `ImageLoadEvent` | `naturalWidth: number` and `naturalHeight: number` give the upright size of the source in whole CSS pixels, before scaling to fit the box. When the source changes, the next `load` gives the new size. An SVG with neither a size nor a `viewBox` gives 300 by 150 on the web, iOS, macOS and Linux. With only a `viewBox`, Linux takes its size and a browser can give another. Android and Windows take raster files. Symbols use their layout size, which is one em square on Android and a square the size of body text on Linux. |
| `TapEvent` | `offsetX: number`, `offsetY: number` |
| `PanEvent` | `dx: number`, `dy: number`, `clause: number` |
| `WheelEvent` | `offsetX: number`, `offsetY: number`, `deltaX: number`, `deltaY: number`, `deltaMode: number` (0 pixels, 1 lines, 2 pages), `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `phase: string`, `momentum: bool` |
| `KeyboardEvent` | `key: string`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `code: string`, `repeat: bool`, `isComposing: bool` |
| `InputEvent` | `value: string`, `checked: bool`, `selectionStart: number`, `selectionEnd: number`, `selectionDirection: string` (`"forward"`, `"backward"` or `"none"`), `inputType: string`, `data: string?`, `cancelable: bool`, `isComposing: bool` |
| `FocusEvent` | `target: string`, `relatedTarget: string?`, `within: bool` ([every host but Windows](#focus)) |
| `CompositionEvent` | `data: string` (at the start, the selected text that the composition replaces; at the end, the committed text) |
| `Selection` | `text: string`, `start: number`, `end: number`, `rects: Geometry[]` |
| `TextRange` | `start: number`, `end: number` ([only from a field](#replace-a-range-later)) |
| `RangeResult` | `status: enum<"applied", "current", "stale", "composing", "readonly", "invalid">`, `range: TextRange?` |
| `Geometry` | `x: number`, `y: number`, `width: number`, `height: number`, `provisional: bool`, `unavailable: bool` |
| `MarkdownSelection` | `formats: string`, `mixed: bool`, `link: string`, `unavailable: string`, `atom: string` |
| `AtomEvent` | `kind: string`, `source: string`, `href: string`, `start: number`, `end: number`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool` |
| [`Picked`](#records-and-lists) | `path: string`, `name: string`, `type: string`, `size: number`, `width: number?`, `height: number?`, `duration: number?`, `relativePath: string` |
| `ScrollEvent` | `scrollLeft: number`, `scrollTop: number`, `scrollWidth: number`, `scrollHeight: number`, `clientWidth: number`, `clientHeight: number`, `firstVisibleKey: string?`, `firstVisibleOffset: number` |
| `ScrollDragEvent` | `velocityX: number`, `velocityY: number`, `targetLeft: number?`, `targetTop: number?`, `settling: bool` |
| `SnapEvent` | `snapTargetBlock: SnapTarget?`, `snapTargetInline: SnapTarget?` |
| `SnapTarget` | `id: string`, `key: string?` |
| `DOMRectReadOnly` | `x: number`, `y: number`, `width: number`, `height: number`, `top: number`, `right: number`, `bottom: number`, `left: number` |
| `IntersectionObserverEntry` | `isIntersecting: bool`, `intersectionRatio: number` |
| `KeyboardGeometryEvent` | `height: number` |
| `DragEvent` | `offsetX: number`, `offsetY: number`, `files: Picked[]` (on `drop` only), `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `clientX: number`, `clientY: number`, `types: string[]`, `items: DragDataItem[]`, `dropEffect: string` (`"none"`, `"copy"` or `"move"`) |
| `DragDataItem` | `index: number`, `type: string`, `data: string` |
| `ReorderEvent` | `from: string`, `to: string`, `dropEffect: string` (`"move"`, or `"copy"` on macOS when a person holds Option as they drop a [grip with `effectAllowed="copyMove"`](interactions.md#drag-and-drop)) |
| `ListActionEvent` | `keys: string[]` |
| `ClipboardEvent` | `text: string`, `files: Picked[]`, `items: ClipboardItem[]` (iOS and macOS, filled for a bound list), `html: string?` |
| `ToggleEvent` | `oldState: string`, `newState: string` |
| `HistorySwipeEvent` | `phase: string`, `direction: string`, `amount: number`, `clientX: number`, `clientY: number` |
| `MediaSessionActionDetails` | `action: string`, `seekOffset: number`, `seekTime: number`, `fastSeek: bool` |
| `MIDIMessageEvent` | `input: string`, `data: number[]`, `timeStamp: number`, `beat: number` |
| `FrameMessage` | `data: string`, `origin: string`, `id: string` |
| `FrameNavigation` | `url: string`, `destination: string`, `navigationId: number`, `navigationType: string`, `title: string`, `icons: string[]`, `canGoBack: bool`, `canGoForward: bool`, `loading: bool`, `partitioned: bool`, `controller: string`, `error: string`, `message: string`, `recovering: bool` |
| `FrameNewWindow` | `url: string`, `disposition: string` |
| `FrameDownload` | `url: string`, `suggestedFilename: string`, `state: string`, `path: string` |
| `FrameCapture` | `path: string`, `width: number`, `height: number`, `error: string`, `message: string` |
| `FrameUserPrompt` | `type: string`, `message: string`, `defaultValue: string` |

Three records have more fields. An app that reads none of them sends no more than before.

| Field | On | Meaning | Hosts |
| --- | --- | --- | --- |
| `target: string` | `KeyboardEvent` | The ID of the focused element, or `""` if it has no ID or nothing has focus. On macOS and iOS, `keyup` keeps the target of the press even if focus moves. | Web, macOS, iOS, Android, Linux |
| `target: string` | `MouseEvent`, `PointerEvent` | The ID of the innermost element under the pointer. If it has none, the ID of the nearest element around it that does, or `""`. For a press with a key, it starts at the pressed element, and during a hold that follows the pointer, at the element that is held. Before such a hold starts, a finger on the web and Linux keeps the target of its press. In an open popover on Linux, a mouse released outside the element that heard the press names that element. | `MouseEvent`: web, macOS, iOS, Android, Linux. `PointerEvent`: web, macOS, Linux, iOS (`hover` only) |
| `defaultPrevented: bool` | `KeyboardEvent`, `MouseEvent` | An action that heard this key before called `preventDefault()`. Only the nearest `press` action runs, so for a press it is true only if other code in the web page prevented the click. | Web, macOS, iOS, Android, Linux |
| `pointerType: string` | `MouseEvent` | `"mouse"`, `"touch"` or `"pen"`, and `""` for a key or an assistive tool. | Web, macOS, iOS, Android, Linux |
| `width: number`, `height: number` | `PointerEvent` | The size of the contact in CSS pixels. A mouse has 1. On Linux it is always 1 by 1, because GTK does not report the size of a finger or a pen. | Web, macOS, Linux, iOS (`hover` only) |
| `samples: PointerSample[]` | `PointerEvent` | [Points in time order](interactions.md#track-one-hold), each with `offsetX: number`, `offsetY: number` and `timeStamp: number` in milliseconds. All belong to the event's `pointerId`. | Web, iOS |
| `movementX: number`, `movementY: number` | `PointerEvent` | The change in position in CSS pixels. On macOS, `pointerdown`, `contextmenu` and the first move over an element with no button down give zero on both axes. A drag starts at the press point even without a `pointerdown` action. Each later move and release measures from the last point delivered. A native slider measures from its last drag action even without a `pointermove` handler. With no button down, an element gets no `pointermove` after the pointer leaves it. On Linux, a press and the first move over an element give zero, and each later event measures from the last one. | Web, macOS, Linux, iOS (`hover` only) |

On the web, iOS, macOS, Android and Linux, write `action over(inside: bool, e: PointerEvent)` for
`hover=over` to read the pointer on entry and exit. For example, `e.shiftKey`
tells whether Shift is down. On the web, iOS, macOS and Linux, `e.target` names
the element entered or left or its nearest ancestor with an ID. On those
hosts, `movementX` and `movementY` are zero on entry and exit. Use `pointermove=` for movement within the element.
The offsets start just inside its border. When a page is restored or a row
is removed and the host sends a leave without a pointer position, both
client coordinates and both offsets are zero. On the web, that leave has no
samples. On macOS, hover follows left, right and other mouse drags. `buttons`
reports the held buttons and `pressure` is zero with none held. While a button
is held, a device that supplies no pressure gives 0.5.

On iPadOS a mouse or trackpad gives `"mouse"`. A Pencil hovering above a
supported display gives `"pen"`. A crossing has no stroke samples. If UIKit
cancels the hover, the action gets a leave with zero coordinates.

On Android, a mouse or a hovering pen sends `"mouse"` or `"pen"` on entry and exit.
A finger on the screen does not hover. To identify the element, bind its name
in the handler, as in `hover=over("pad")`. Android does not send `target`,
contact size, movement or lock keys on a pointer event.
For a word inside a paragraph, put the handler on the outer `text`.

On Linux, `pointerType` on `hover` is always `"mouse"`. While a mouse button is
held, `hover` waits for its release, and an element that the pointer only passed
over hears nothing. When the pointer leaves the window, the coordinates are its
last place over the element.

For the element's size, take a `HoverEvent` instead. The width and height of a
`PointerEvent` measure the contact.

`e.getModifierState("CapsLock")` and `e.getModifierState("NumLock")` tell whether a lock key is on. They work on `KeyboardEvent` and `MouseEvent` on the web, macOS, iOS, Android and Linux, and on `PointerEvent` on the web, macOS and Linux and for `hover` on iOS. On macOS and iOS, `NumLock` is always false. A key on the numeric keypad does not turn a lock on. Write the name of the key as a literal. `"Shift"`, `"Control"`, `"Alt"` and `"Meta"` read `shiftKey`, `ctrlKey`, `altKey` and `metaKey` on every host.

`exact check` refuses a field on a host that does not send it, and names what works there. On Linux, a `contextmenu` action gets no `PointerEvent`. Not every element sends keys. On Android, a keyboard sends keys only to a focused text field, `canvas` or `view`. A `canvas` or `view` needs `tabindex` and its own `keydown` or `keyup`, and a field needs its own `keydown`, `keyup` or `keycapture`, or a `keycapture` around it. On Linux, a literal `tabindex=0` lets a `view` without `press` take the focus. [Keyboard](interactions.md#keyboard) describes each host.

On the web, Escape closes this popup unless an action inside it used the key:

```contract
component Picker:
  state open = true
  state where = ""
  action keys(key: string, e: KeyboardEvent):
    where = e.target
    if key == "Escape" && !e.defaultPrevented:
      open = false
  action clear(key: string, e: KeyboardEvent):
    if key == "Escape":
      preventDefault()
  view:
    column keydown=keys:
      if open:
        input id="search" keydown=clear aria-label="Search"
        input id="city" aria-label="City"
      text where
```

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

A host can accept a command and do nothing. For example, [`haptic`](interactions.md#haptics) requests feedback on the web, iOS, macOS and Android. [Where built-ins run](../../@main/modules/BUILTINS.md#where-built-ins-run) lists these cases.

### Focus and selection

| Command | Does | Hosts |
| --- | --- | --- |
| `focus(id)` | Focuses an element. | All five, Windows |
| `focus()` | Brings the app's window forward. | iOS, macOS, Android, Linux, Windows |
| `blur()`, `blur(id)` | Removes focus. | All five. Windows accepts `blur()` without an argument. |
| `selectText(id)` | Focuses a field and selects its text. | All five |
| `setSelectionRange(id, start, end[, direction])` | Selects a range. The direction is `"forward"`, `"backward"` or `"none"`. | Web, iOS, macOS, Android, Linux, Windows. iOS refuses the direction. On iOS, Android and Windows, call `focus(id)` first. Windows requires an `input` or `textarea` in the app and leaves marked text alone. In a Windows password field, a selection expands to whole bullets. A caret inside a bullet moves to its start. |
| `setSelectionRange(…, then=selected(ticket))` | Selects as above, then runs `action selected(ticket: number, outcome: string, start: number, end: number)` once. See [learn what a field selected](#learn-what-a-field-selected). | Web, iOS, macOS, Linux |
| `setRangeText(id, text[, start, end[, mode]])` | Replaces a range of a field. The mode is `"select"`, `"start"`, `"end"` or `"preserve"`. | Web, iOS, macOS, Linux |
| `removeAllRanges()` | Clears the text selected in the document. Fields keep theirs. On iOS, Canvas and Origin sessions do not support this command. | Web, iOS, macOS, Linux |

In a list, the field of every row can have the same `id`. On the web, iOS, macOS and Android, a command from an action of a row then takes the field in that row. On Linux and Windows, give each field its own `id`, for example ``id=`note-${note.id}` ``.

When the app changes the value of a focused field, the caret stays beside the text it was next to on the web, iOS and macOS, without `setSelectionRange`. On iOS and macOS, the call does nothing while the field holds typing that the app has not received yet, because its offsets are for an older text.

#### Merge another person's edit

Do not assign the merged text to a field while a person types in it. `input` brings the whole text of the field. On iOS and macOS, a letter typed before the merged text reaches the field brings the text without the other person's edit, and saving it removes that edit. A `setSelectionRange` after the merge can move the caret back by a letter that was typed in between, and the next letters land in the wrong place. Replace only the characters that changed, with the mode `"preserve"`:

```contract
component App:
  state note = "Milk\nBread"
  state typing = false
  action edit(value: string):
    note = value
  action focused(on: bool):
    typing = on
  action merge(start: number, end: number, replacement: string):
    if typing:
      setRangeText("note", replacement, start, end, "preserve")
    else:
      note = note.slice(0, start) + replacement + note.slice(end)
  view:
    column:
      textarea id="note" value=note input=edit focus=focused(true) blur=focused(false) aria-label="Note"
      button "Add eggs" press=merge(0, 0, "Eggs\n")
```

The field keeps the caret and what the person typed, and `input` then brings the new text, so do not assign it as well. `setRangeText` gives the field the focus, so assign the value while the field does not have it. Android and Windows refuse `setRangeText`, so assign the merged text there. `start` and `end` count UTF-16 units in the text that the field holds when the command runs. If another edit is still on its way to the app, compare the next `input` with the text you expected before you send it on.

#### Learn what a field selected

`selectionchange` runs only when a selection changes. To learn what became of one `setSelectionRange`, also when the field already had that range, name an action with `then=`:

```contract
component App:
  state draft = "A猫B"
  state request = 0
  state ready = false
  action selected(ticket: number, outcome: string, start: number, end: number):
    if ticket == request:
      ready = outcome == "selected" && start == 1 && end == 2
  action selectWord:
    let next = request + 1
    request = next
    ready = false
    focus("draft")
    setSelectionRange("draft", 1, 2, then=selected(next))
  view:
    column:
      textarea id="draft" bind=draft aria-label="Draft"
      button "Select word" press=selectWord
      button "Next" disabled=!ready
```

The action runs once for each call. Pass values of your own first, as in `then=selected(next)`, and it gets them back as they were at the call. Then come the outcome and the range:

| `outcome` | Meaning | `start`, `end` |
| --- | --- | --- |
| `"selected"` | The field has this range selected now. | UTF-16 offsets. They can differ from the ones you asked for, because an offset past the text moves to its end. |
| `"composing"` | An input method has marked text in the field, and that text stays. Ask again in the field's `compositionend`. | -1 and -1 |
| `"unavailable"` | The field is missing, hidden, disabled or behind a dialog, or its text or selection changed before the action could run. On iOS the field also needs the focus. | -1 and -1 |

An edit after the answer arrives as `input`, so set `ready` to false there if the text matters. On the web, an action cannot name itself with `then=`. Android and Windows accept `setSelectionRange` only without `then=`.

On Linux an offset inside an emoji is no place in the text, and the answer is `"unavailable"`. It is `"unavailable"` too while an input method has marked text in another field. A Linux window that shows a `collection` refuses `then=`.

#### Replace a range later

`setRangeText` replaces whatever the field holds when the command runs. A transcript or a translation arrives later, when the person can have changed the text. On the web, iOS and macOS, take the selection as a `TextRange` and send it back with the answer:

```contract
component App:
  state note = ""
  state saved: TextRange? = none
  state kept = ""
  mutation result as shape RangeResult then finish
  action remember(range: TextRange):
    saved = some(range)
  action insert(transcript: string):
    kept = transcript
    match saved:
      some(range):
        send result = commitTextRange(range=range, replacement=some(transcript))
      none:
        note = note + transcript
  action finish:
    if result?.status == some("applied"):
      kept = ""
  view:
    column:
      textarea(id="note", bind=note, selectionchange=remember, aria-label="Note")
      button("Insert", press=insert("Buy milk"))
      text(kept)
```

To replace the word around a selection, pass both `start` and `end` as absolute UTF-16 offsets. For example, the last 日 in `今日と今日` occupies `[4, 5)`. Save that range as `saved` while the dictionary looks up 今日. The visible selection can stay where it is. When the reading arrives, `send result = commitTextRange(range=saved, start=3, end=5, replacement=some("きょう"))` checks the saved range and changes the text to `今日ときょう` in one step. The inserted range is `[3, 6)`.

The requested range must contain the entire saved range. Omit both offsets to use the saved range itself. With `replacement=none`, a successful check returns the requested range without moving the selection.

| `status` | Meaning | `range` |
| --- | --- | --- |
| `applied` | The text replaced the range, as one step of the system's Undo. | The inserted text. `none` if the app's own `input` handler has already changed it. |
| `current` | `replacement=none` asked only for a check, and the range is unchanged. | The checked range |
| `stale` | The range has ended. Nothing changed. | `none` |
| `composing` | An input method has marked text in the field, or in the field with the focus where the insertion would take the focus from it. Nothing changed. | `none` |
| `readonly` | The field is read-only, disabled or inert. On the web also when it is hidden or behind a modal dialog. Nothing changed. | `none` |
| `invalid` | The range excludes part of the saved selection, or an offset is fractional, outside the text or inside a surrogate pair. Nothing changed. | `none` |

A range ends with any edit, with a composition, with Undo, with a write by the app that changes the text and when the field is removed. An edit that puts the same text back ends it too. Losing the focus, moving the selection and changing other state leave it valid.

A field cannot see that another record with the same text took its place. Draw the field in a keyed row, also when there is only one: `for card in [current] key=card.id:`. The other record then has a field of its own, and the range ends.

The field’s `maxlength` limits the person, not this text. An insertion leaves the focus where it is, with one exception: a single-line field on macOS takes it, because AppKit gives the field an editor and its Undo only while it has the focus. On the web the field has the focus for the moment of the insertion, so its `focus` and `blur` run. A password field gives no range.

### Text and the clipboard

| Command | Does | Hosts |
| --- | --- | --- |
| `copyText(text)` | Copies text. It needs the `clipboard.write` grant. The action gets no result. On the web the browser can refuse, for example on a page served over plain HTTP, and the reason is in its console. In a `copy` or `cut` action it writes to the event, which also works over plain HTTP. | All five, Windows. All but Android and Windows [refuse it in some apps](../../@main/modules/BUILTINS.md#copy-text). |
| `copyImage("#id")` | Copies a [picture of a mounted element](../../@main/modules/BUILTINS.md#copy-a-picture). Write the ID as a literal, as in `copyImage("#chart")`. It needs the `clipboard.write` grant. iOS and macOS apps with a `collection` refuse it, as do iOS apps with `surfaces`, `worlds` or a `canvas` drawer. On the other hosts, and in an iOS app with a `collection`, copy a description with `copyText`. | iOS, macOS |
| `format(id, command[, value])` | Formats the selection in a Markdown editor. `"moveBlockUp"` and `"moveBlockDown"` move the block at the selection. | Web, iOS, macOS, Android, Linux |

### Events in progress

| Command | Does | Hosts |
| --- | --- | --- |
| `preventDefault()` | Prevents the event's default action where the host supports it. | All five on `press`, `keydown`, `keyup`, `keycapture`, `contextmenu` and a dialog's `cancel`. On Windows it has an effect on `press`, `keydown` and a dialog's `cancel`. On iOS it also keeps the query in the `cancel` handler of a [route's `header`](navigation.md#put-controls-beside-the-search-field) search field. Web and macOS also accept it on pointer events and `wheel`. On macOS, call it before any branch in a `wheel` handler and in the `contextmenu` handler of selectable `text`. The web also accepts it on `beforeinput`, `beforeunload`, `copy`, `cut`, `paste` and `dragenter`, and Linux on `beforeunload`. On `drop`, `dragleave`, `scroll`, `hover`, `close`, `toggle` and focus events, the web accepts it without effect. |
| `stopPropagation()` | Keeps the event from the elements around this one. | Web, iOS, macOS and Android on `keydown`, `keyup` and `keycapture`. Linux and Windows on `keydown`. Web and Windows also on `press`. Web also on `contextmenu` and pointer events, and on `focusin` and `focusout`, where it matters when an element around this one [reads `within`](#focus). On `copy`, `cut`, `paste`, `scroll`, `hover`, `close`, `toggle`, `focus` and `blur`, the web accepts it without effect. |

### Scrolling

| Command | Does | Hosts |
| --- | --- | --- |
| `scrollIntoView(id[, block=, inline=, behavior=])` | Scrolls an element into view. `block` and `inline` are `"start"`, `"center"`, `"end"` or `"nearest"`. `behavior` is `"auto"`, `"instant"` or `"smooth"`. | All five, Windows |
| `scrollIntoView(list, key[, block=, inline=, behavior=, row=, offset=])` | Scrolls a virtualized list to the row with this key. `list` is the list's `id`, written out or computed. | All five. The web refuses `row=`. |
| `scrollIntoView(…, then=finished(ticket))` | Scrolls as above, then runs `action finished(ticket: number, outcome: string)` once. See [how a reveal ended](interactions.md#how-a-reveal-ended). | Web, iOS, macOS, Android |
| `scrollBy(id, x, y)` | Scrolls by a distance in pixels. | All five, Windows |
| `scrollBy(x, y)` | Scrolls the page by a distance in pixels. In a native app the page is the `scroll document` of the open screen. | Web, iOS without Canvas, Android, macOS, Linux, Windows |
| `flashScrollIndicators(id)` | Flashes the [scroll indicators](interactions.md#scrolling) of a scroller whose content does not fit, without moving it. It does nothing when those indicators are hidden. | Standalone iOS, macOS |

### Dialogs, popovers and windows

| Command | Does | Hosts |
| --- | --- | --- |
| `showModal(id)`, `close(id)` | Opens and closes a `dialog`. On iOS, `close(id)` also [ends the search](navigation.md#put-controls-beside-the-search-field) of a route's `header`. For a search field outside a `header`, or on any other host, use `blur()`. | All five, Windows |
| `showPopover(id[, source=])`, `hidePopover(id)` | Opens and closes a popover. `source` is the ID of the element it opens beside. | Web, iOS, macOS |
| `togglePopover(id[, source=])` | Opens a closed popover, or closes an open one. | Web, iOS, macOS |
| `showPopover(id, source=, sourceRect=)`, `togglePopover(id, source=, sourceRect=)` | Points at a [rectangle in the source](interactions.md#popovers). Pass a `DOMRect` in points from the view's top left. | iOS, iPadOS, macOS |
| `showPopover(id, source=, selectionStart=, selectionEnd=)` | Points at [words in a plain text field](interactions.md#popovers). Pass UTF-16 offsets. | iOS, iPadOS, macOS |
| `openWindow(location[, reuse=])` | Opens a route in a window. It needs `routes`. | All five |
| `close()` | Closes the window [that calls it](windows.md#what-each-host-does). | iOS, macOS, Android, Linux, Windows |
| `showPane(route)`, `hidePane(route)` | Shows and [hides the list](navigation.md#hide-the-list) of a route with `split`. `route` is the literal name of that route, as in `hidePane("library")`. With three columns, only the first can hide. | Standalone iOS, macOS |
| `hideWindow()` | Hides the window. The app needs `keepRunning` or a status item. On Linux it needs a [status item](platforms/linux.md#put-an-icon-in-the-panel). | macOS, Linux, Windows |
| `setWindowOpacity(value[, durationMs])` | Sets opacity from 0 to 1. A fade starts at the current opacity and replaces any earlier fade. Reduce Motion skips the fade. | macOS |
| `setWindowAlwaysOnTop(flag)` | Switches this window between floating and normal levels in its Space. | macOS |
| `setWindowIgnoreMouseEvents(flag)` | Passes clicks through this window while true. Use a key or menu to turn it off. | macOS |
| `requestFullscreen()` | Shows the web page or the window [full screen](windows.md#show-the-window-full-screen). On the web, call it from a press. | Web, macOS, Linux, Windows |
| `exitFullscreen()` | Leaves full screen for the page or the app's element on the web, or for the window on macOS, Linux and Windows. | Web, macOS, Linux, Windows |

### Links, sharing and files

On iOS, macOS and the web, declare `mutation outcome as shape string` and use
`send outcome = share(url=link)` inside an action. Leave out `preview=` when using `send`.
Disable the button with `disabled=pending(outcome)` while the sheet is open.

On iOS and macOS, resume the task when the activity or service reports `"completed"`.
Dismissing the picker or cancelling the composer gives `"cancelled"`. Both values run
the mutation’s `then` action. Check the value there to keep the link available after
cancellation. A refused URL or a service error sets `failed(outcome)`.
[On the web](../../@main/web/DATA.md#read-how-a-share-ended), a successful share gives
`"handoff"` because the browser cannot confirm completion.

To resume an action when a reader closes a web page, use
[`openBrowser(url=link)`](../../@main/modules/PACKAGES.md#exactin-app-browser)
from `@exact/in-app-browser`. It opens Safari on iOS, a Custom Tab on Android
or a new tab on the web. On macOS it hands the link to the default browser
and returns immediately.

To open the picker of another control, call `showPicker` with its `id` in a
`press` action. `showPicker("day")` opens `input type="date" id="day"`. On iOS,
one press opens one picker:

- An input can have `display="none"`. A date input with `multiple` is inline and
  does not open.
- A `select` must be visible and cannot be a wheel.

On Android, only a file input opens while it has `display="none"`.

| Command | Does | Hosts |
| --- | --- | --- |
| `openURL(url)` | Opens an address in the browser or another app. | Web, iOS, macOS, Android, Windows, Linux [in most apps](platforms/linux.md#show-a-page-in-an-iframe) |
| `canOpenURL(url, id)` | Checks a scheme in `open_url.schemes` without opening the URL. The named element’s `change` receives `"available"` or `"unavailable"`. | Standalone iOS and macOS |
| `openURL(url, id)` | Opens the URL. The named element’s `change` receives `"opened"` if the system accepted the handoff or `"failed"` otherwise. | Standalone iOS and macOS |
| `share(title=, text=, html=, url=, files=, preview=)` | Opens the share sheet. It needs `text`, `url` or `files`. `html` is a formatted version of `text` and needs it. `preview="#id"` shows that element in the sheet and does not send it, on iOS and macOS only. | Web, iOS, macOS, Android. The web and Android share `text` without `html`. In `files`, iOS, macOS and Android accept `"#id"` pictures of visible elements. Standalone iOS and macOS apps also accept [app files with a read grant](../../@main/modules/BUILTINS.md#open-a-link-and-share). The web accepts [files that the app holds](../../@main/web/DATA.md#share-a-file). |
| `showFile(path, title=)` | Shows a file of the app in Quick Look, another app, a new tab or a download. The path starts with `app:/`. [Show a file](../../@main/modules/BUILTINS.md#show-a-file) explains the grant and the types. | Standalone iOS and macOS (without a collection, `surfaces`, `worlds` or, on iOS, a Canvas drawer), standalone Android, Windows from a press, and web with `shareFiles` in `app.ts` |
| `saveFile(id, text=, suggestedName=)` | Saves text to a file that the person picks. It needs the `fs.write doc:/` grant. | macOS, Windows |
| `saveFile(id, path, name)` | Saves a copy of a file that the app holds. | Web, in an app whose `app.ts` or [web module](../../@main/web/DATA.md) exports `saveFile` |
| `showPicker(id)` | Opens the named picker. A file input can have `display="none"`. | iOS, Android and Linux for file, date, time and select. iOS and Android for datetime-local. iOS and Linux for color. macOS for files. Web for files with a module that picks them. |
| `showOpenFilePicker(id[, multiple])`, `showDirectoryPicker(id)`, `showSaveFilePicker(id, name)` | Asks for a file, a folder or a place to save. | None yet. On Android, [install the documents module](../../@main/modules/AUTHORING.md#edit-documents-in-place-on-android). |
| `requestPermission(id, path, mode)` | Asks to read (`"read"`) or change (`"readwrite"`) a picked file. | None yet |

### Appearance and feedback

| Command | Does | Hosts |
| --- | --- | --- |
| `haptic(kind)` | Plays a haptic: `"selection"`, `"impact"`, `"impact-light"`, `"impact-medium"`, `"impact-heavy"`, `"impact-soft"`, `"impact-rigid"`, `"success"`, `"warning"` or `"error"`. | All five |
| `motion(transition="none")` | Shows the changes of this action [without their transitions](motion.md#skip-the-transitions-of-one-update). | Web, iOS, macOS, Android |
| `motion(id, then=action)` | Runs `action` once the element [has finished the motion](motion.md#run-an-action-when-a-motion-ends) that this action starts. | Web, Android, Linux, and standalone iOS and macOS without a `collection` or, on iOS, a `canvas` drawer |
| `setScheme(scheme)` | Uses `"light"`, `"dark"` or `"system"` colours. | All five, Windows |
| `setRootFontSize(size)` | Sets the size that `rem` follows: a number of pixels, a percentage such as `"125%"`, or `"medium"` for the host's own. | All five |
| `setMode(axis, value)` | Sets a mode that `app.forma` declares. | All five, Windows. A native app changes [colours only](forma.md#app-modes). |
| `setDial(name, value)` | Sets a [dial that `app.forma` declares with `runtime`](forma.md#let-a-person-change-a-dial). `dial(name)` reads it in any expression. The name is a string literal. | Web, iOS, macOS, Linux, Android, Windows |
| `setPageZoom(factor)` | Zooms the window's content. | macOS |
| `setLocale(tag)` | Chooses a language for `t`. A native app that can save [`persist` state](data.md#save-a-small-value) opens in that language from then on, and a web page does when browser storage is available. Browser tabs that are already open keep their own language. Pass `""` to follow the system or browser language again. Requires string tables. | All six. On the web, live standalone pages. |

### Frames, canvases and games

| Command | Does | Hosts |
| --- | --- | --- |
| `postMessage(text, target)` | Sends text to a `canvas` by surface name or an `iframe` by element `id`. | Android and macOS accept a `canvas`. macOS, Windows and Linux accept an `iframe` with a local HTML file or `data:text/html`, `sandbox="allow-scripts"` and a `message` handler. On Windows and Linux, a `navigate` handler can take the place of `message`. An `iframe` on macOS shows only the app's own documents, so there is no origin to check. iOS refuses `postMessage` to an `iframe` even with `allow-scripts`. Web, iOS and Linux accept a game surface declared in `worlds`. Web, iOS, Linux and Windows also accept a canvas declared in [`surfaces`](../../@main/contract/reference/docs/recipes/gpu-module.md). |
| `sendGameMessage(surface, topic, payload[, reply])` | Sends a message to a game (`surface` and nonempty `topic` are string literals). | Web, in an app that [mounts a game](../../@main/web/GAME-INPUT.md) |
| `send answer = requestPermission("accelerometer", surface)` | Asks whether a game may [read a shake of the phone](../../@main/game/guide/WEB.md#ask-from-an-app-written-in-contract). Declare `mutation answer as shape string`, which takes `"granted"`, `"denied"` or `"unavailable"`. | Web, in an app that mounts a game |
| `reload(id[, ignoreCache=])` | Loads an `iframe` again. | Windows and Linux. iOS and macOS with a local HTML file or `data:text/html`. Android takes `reload(id)` only. |
| `replyMessage(id, text)` | Answers a [`FrameMessage`](#take-messages-from-a-web-page) by its `id`. | Android |
| `navigate(id, url)`, `traverseHistory(id, delta)`, `stopLoading(id)` | Moves an `iframe` to a page, moves through its history (`-1` is back), or stops it loading. Does nothing when no `iframe` has that `id`. Windows and Linux move only an `iframe` whose `src` is a web page. | Android, Windows, Linux |
| `clearStorageData(id)` | Deletes the cookies and storage of the [`partition`](#give-a-tab-its-own-storage) of an `iframe`, and then loads its page again. | Android |
| `openFind(id)` | Opens the system's [Find bar](#search-in-a-document) over the document of an `iframe`. | iOS and macOS, with a local HTML file or `data:text/html` |
| `captureScreenshot(id, path[, clip=])` | [Saves a picture of a `canvas`](#save-a-picture-of-a-canvas) or an `iframe` in the app's own files. | Android, iOS, macOS and Windows for a `canvas` |
| `openDevTools(id)` | Opens the inspector of an `iframe`. | None yet |

### Media and MIDI

| Command | Does | Hosts |
| --- | --- | --- |
| `load(id)` | Loads a `video` or `audio` again. | None yet |
| `fastSeek(id, seconds)` | Moves a `video` or `audio` to a time, each time it runs. A paused one stays paused. | Web, Android and standalone iOS and macOS. Linux on a `video`. |
| `requestFullscreen(id)` | Asks the browser to show an element full screen. Call it from a press. To [keep custom video controls visible](migrate.md#keep-custom-video-controls-in-full-screen-on-the-web), pass the container's ID. | Web |
| `requestPictureInPicture(id[, presentation=, title=, width=, height=])`, `exitPictureInPicture()` | Opens and closes a floating picture. For an `image`, the grammar accepts `presentation="window"` or `"panel"`. The other options require `presentation=`. | Web, Android and standalone iOS and macOS on a [`video`](../../@main/web/INTERACTIONS.md#float-a-video) with a `src`, without options |
| `playSound(src[, at=, gain=, group=, playbackRate=, pan=, loop=, session=])`, `playSounds(hits)` | Plays one or more declared WAV files. `loop=true` repeats one until it is stopped or its page is left. On the web they need a user gesture first. `at` is in milliseconds on the `performanceNow()` clock. | Web, iOS, macOS and Android, [with limits](#theme-font-sound-and-other-resources) |
| `setSounds(group=, gain=, playbackRate=, pan=, ramp=)`, `stopSounds([group=])` | Glides to a new gain, playback rate or pan over `ramp` milliseconds (default 20), or stops playing and waiting voices. Omit `group` for all voices. | Web, iOS, macOS and Android, [with limits](#theme-font-sound-and-other-resources) |
| `requestMIDIAccess()`, `sendMIDI(output, bytes[, at=])` | Asks for MIDI devices, and sends to one. For notes from a keyboard, [install the MIDI module](../../@main/modules/AUTHORING.md#read-notes-from-a-midi-keyboard). | None yet |

### The app and its updates

| Command | Does | Hosts |
| --- | --- | --- |
| `reload()` | Starts the app again. | iOS, macOS, Android, Linux |
| `relaunch()` | Quits the app and opens it again. | None yet |
| `deliveryActivate()` | Starts the update that the app has downloaded. | Linux (refused when reading `exactDelivery()` without live updates). iOS, macOS and Android accept it without effect. |
| `deliveryCheck()` | Looks for an update. | iOS (with a signed `delivery.json`) and Linux (with live updates in `app.json`). Refused without an [update channel](../../@main/modules/BUILTINS.md), and on the web, macOS and Android. |
| `observe(name[, attributes[, severity]])`, `observeAttributes(attributes)`, `observeError(message[, type])` | Records an event (`attributes` is an inline record; `severity` defaults to `"info"`), attributes or an error for monitoring. | None yet |
| `startTrace_EXPERIMENTAL()`, `stopTrace_EXPERIMENTAL([maxBytes])` | Records how frames are drawn, and copies the result. | None yet |
