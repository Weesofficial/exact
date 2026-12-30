<!--
`contract vocab <name>` answers each concept below with its whole idiom (LLP 1116.004 D5.1):
what a builder looked up a recipe or the grammar for, answered in one lookup. A section is
`## <name>: <what it does>`, then `names: …`, the other names it answers to, then the answer:
a sentence or two, the minimal complete code, and the recipe for depth. A name that is also a
tag, attribute or function prints its entry first, then the concept. Every `contract` block
compiles (`contract/cli/tests/it/vocab.rs`).
-->

## scroll: scrolling to the top, or to an item
names: scrollTo, scrollToTop, scroll-to-top, scrollToIndex, scrollIntoView, scrollTop, scrollToEnd, scrollToBottom, scroll-to-bottom

From an action, `scrollIntoView(id)` scrolls every scroller above the element with that `id`
until it shows, as the web's `Element.scrollIntoView()` does: `block="start"` by default
(`"center"`, `"end"`, `"nearest"`), `behavior="smooth"` to animate. The top is the first
element's `id`; an item is its own.

```contract
component App
  state rows = ["Apples", "Bread", "Milk", "Tea", "Eggs"]
  action toTop
    scrollIntoView("top", behavior="smooth")
  action toItem(r: string)
    scrollIntoView(`row-${r}`, block="center")
  view
    column height="100%" display="flex" flex-direction="column"
      row gap=8 padding=8
        button press=toTop testId="to-top"
          text "Top"
        button press=toItem("Tea") testId="to-tea"
          text "Tea"
      scroll flex=1 min-height=0
        text "Groceries" id="top" role="heading" aria-level=2 padding=16
        for r in rows key=r
          text r id=`row-${r}` padding=16
```

- Every scroller above the element moves, so a horizontal strip inside a sheet or a form
  scrolls the form too. `block="nearest"` leaves a scroller that already shows the element
  where it is, and `inline` (`"start"`, `"center"`, `"end"`, default `"nearest"`) places it
  across a horizontal strip: ``scrollIntoView(`icon-${i}`, block="nearest", inline="start")``.
- A virtualized `list` (rows not built yet) scrolls to a row by its key:
  `scrollIntoView("list-id", key, block="center")`. The list's id is any string, so a component
  can take it as a prop. A chat opens at its newest row with
  `scroll-start="end"` on a `list virtualized=true`, and `scrollFollowEnd=true` keeps it
  there as messages arrive, while the reader is at the end (`chat-thread`).
  With `listStyle="inset-grouped"`, `"grouped"` or `"plain"`, repeat one `section` per key.
  The list mounts whole sections. Use the section key to scroll and give
  `estimated-item-height` the height of a section.
  To restore after remount, save `ScrollEvent.firstVisibleKey` and
  `firstVisibleOffset` in the app, then call `scrollIntoView("list-id", key, offset=within)`.
  The optional key is text; the offset is signed CSS pixels into the row on the list's axis.
- On the web, iOS, macOS and Android, `then=finished(ticket)` runs `action finished(ticket:
  number, outcome: string)` once when the scroll is over. The outcome is `"arrived"`,
  `"unchanged"`, `"interrupted"`, `"superseded"` or `"removed"`.
- `scrollTop=y` on a scroller moves it only when `y` changes, so a second "top" does
  nothing; `scroll=moved` reports the offset (`action moved(x: number, y: number)`),
  also when `scrollIntoView` or a new layout moved it. A person scrolling sends
  `scrolldragstart` (iOS, Android, macOS).
- To rest on a card or a page, use `scroll-snap-type` and `scroll-snap-align`
  (`contract vocab snap`).

More: docs/site/pages/contract-grammar.md#host-commands (`scrollIntoView`)

## snap: a scroller that comes to rest on a card or a page
names: snapping, scroll-snap, paging, pager, carousel

Put `scroll-snap-type` on the `scroll` and `scroll-snap-align` on each element it can rest on.

```contract
component App
  view
    scroll display="flex" flex-direction="row" gap=12 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" aria-label="Cards"
      for name in ["Monday", "Tuesday", "Wednesday"] key=name
        column width="80%" height=160 flex-shrink=0 padding=16 background-color="-exact-fill" scroll-snap-align="center"
          text name
```

- `"x mandatory"`, `"y mandatory"` and `"both mandatory"` always rest on an element. `"x"`,
  `"y"` and `"both"` do so only near one.
- `scroll-snap-align` is `"start"`, `"center"` or `"end"`. `scroll-padding` moves the edges.
  In standalone iOS apps and on macOS, `scroll-padding-bottom=80` keeps the end of an
  `iframe` document clear of a bar over it. Use `sandbox=""` on iOS. macOS also supports
  `sandbox="allow-scripts"`.
- `scroll-snap-stop="always"` stops a flick at the next element on the web, iOS, macOS and Android.
  `exact check` refuses it for Linux and Windows, which take the other two.
- `scrollsnapchange=settled` tells an action which element the scroll came to rest on:
  `action settled(e: SnapEvent)` reads `e.snapTargetInline?.id`. Web, standalone iOS apps, macOS and Android.

## rich-text: a highlighted or pressable word in a paragraph
names: runs, highlight, attributed-string, inline-link

Put `text` inside a `text`. Each inner one keeps its own font, colour and action, and the
words wrap as one paragraph. A `button` or `link` cannot go there.

```contract
component App
  state shown = false
  action show
    shown = !shown
  view
    column padding=16 gap=12
      text
        text "Read the "
        text "rules" role="link" color="LinkText" press=show
        text " and fill in the "
        text "marked" background-color="light-dark(#ffe58f, #5c4a00)"
        text " fields."
      if shown
        text "No shoes on the mats."
```

- `press` needs a `role`. With `role="link"` it works on the web, iOS, Android and macOS; macOS
  ignores a click on a word with `role="button"`. For a location, write `href` in its place.
- On Linux and Windows a word in a paragraph takes no press. Put a `button` beside the text.
- macOS and the Linux desktop do not draw a word's `background-color`. Set its `color` or
  `font-weight` too.

## loading: what shows before the data, and while it loads
names: spinner, skeleton, baked, bake, first-frame

A resource's `else` is its value until the first answer: `else empty()` is its shape's zero
(`false`, `""`, `0`, `[]`), so a `loaded: bool` the source always answers `true` tells the
first frame from an empty answer. `pending(r)` is true while a request is out, `failed(r)`
once one failed with no answer, and `current(r)` once what it shows answers its current
arguments: "loading" is `not current(r)`, so a refresh (`pending`, still current) keeps the
rows. `progress` with no `value` is the system spinner.

```contract
type Feed = {
  loaded: bool,
  error: string,
  titles: string[],
}

component App
  resource feed = loadFeed() as shape Feed else empty()
  action reload
    refresh feed
  view
    column padding=16 gap=8
      if failed(feed) || feed.error != ""
        text "Couldn’t load the feed." testId="feed-error"
        button press=reload testId="retry"
          text "Try Again"
      elif !feed.loaded
        progress aria-label="Loading" testId="feed-loading"
      elif feed.titles.length == 0
        text "Nothing here yet." color="-exact-secondary-label" testId="feed-empty"
      else
        for t in feed.titles key=t
          text t
```

- Declare HTTP reads as top-level `source` / `api` declarations (or local synced data as a
  Contract collection) when no custom JS logic is needed; when TypeScript data code is needed,
  export one named function per source from `app.ts` (or drop to Rust for compute-heavy work).
  Until a resource's first answer arrives, its `else` placeholder shows (`!feed.loaded` above).
- A refresh keeps the last answer on screen (`pending(feed)` is true meanwhile): show the
  spinner only while nothing is loaded.

More: `contract vocab fetch-loading-error` (typed HTTP reads, retained rows and retry)

## plural: a count with its noun ("1 card", "2 cards")
names: plurals, pluralize, count-noun

Choose the noun by the number: `` `${n} cards` `` reads "1 cards". A `fn` keeps the choice in
one place; `formatNumber(n, "decimal")` groups thousands.

```contract
fn cardsText(n: number) -> string = n == 0 ? "No cards" : n == 1 ? "1 card" : `${formatNumber(n, "decimal")} cards`

component App
  state due = 1
  state spots = 1
  view
    column padding=16 gap=8
      text cardsText(due) testId="due"
      text `${spots} ${spots == 1 ? "spot" : "spots"} left` testId="spots"
```

With translated text, write each language's forms in its catalog and call `t("due", count=due)`.
`strings/en.json` has CLDR's categories (`one`, `few`, …) or whole numbers, and `*` for the rest:

```json
{ "due": ".input {$count :number} .match $count one {{1 card due}} * {{{count} cards due}}" }
```

## choice: one value from two to five (a preset, units, a period)
names: segment, segments, radiogroup, radio, segmented, segmented-control, segmentedcontrol, UISegmentedControl, checklist, multi-select, multiselect

Use a `radiogroup` to choose a value and a `tablist` to switch panels. Put one
`button role="radio"` per value in the row. Each press chooses its value and
`aria-checked` marks the current choice. On iOS each button keeps its own action
and test identifier. UIKit shows selection using the button’s style. On macOS,
a plain row of adjacent text choices with one selection can become a segmented
control. On the web the radio group has one Tab stop and arrow keys move the choice.

```contract
component App
  state tip = 18
  action pick(p: number)
    tip = p
  view
    column padding=16 gap=8
      row role="radiogroup" aria-label="Tip"
        for p in [15, 18, 20, 25] key=p
          button role="radio" aria-checked=(tip == p) press=pick(p) testId=`tip-${p}` flex=1
            text `${p}%`
      text `Tip: ${tip}%` testId="tip"
```

- Each option is one short `text` (or a symbol `image` with an `aria-label`); leave its
  look unsaid. A radio that paints itself (its own `background-color`, `border` or
  `border-radius`, LLP 1104 D2) makes the group your drawn control on every host, keys
  and all; `appearance="none"` on the `radiogroup` says so whatever the radios write. Six or more options, or labels that do not fit side by side at the largest text size (verify reads it): a `select` (`contract vocab select`). A setting on or off: `input
  type="checkbox" switch`.
- An item checked off (a to-do, a shopping list) is a `button role="checkbox"` that draws its
  own circle, as below, never a switch. For a plain `input type="checkbox"` every host draws
  its own checkbox. Several of a fixed set (a recipe's tags) is a list row each, a `button role="checkbox" aria-checked=…` that ends, when
  chosen, in `image "symbol:checkmark"` under an `if`: UIKit's checkmark. A state is the
  control's, never its label's (`✓ Dinner`).
- `state tip = 18 persist` keeps the choice across launches.

A checklist every host accepts:

```contract
component App
  state items = ["Milk", "Bread"]
  state done: string[] = []
  action toggle(item: string)
    done = done.includes(item) ? done.filter(d => d != item) : done.concat([item])
  view
    column padding=16 gap=8
      for item in items key=item
        button role="checkbox" aria-checked=done.includes(item) press=toggle(item) aria-label=item appearance="none" display="flex" align-items="center" gap=12 min-height=44 testId=item
          if done.includes(item)
            image "symbol:select-fill" width=24 height=24
          else
            image "symbol:circle" width=24 height=24
          text item
```

More: `contract vocab persisted-setting`

## select: one value from six or more, or from long labels (a picker)
names: picker, Picker, combobox, pop-up button, UIPickerView, NSPopUpButton

A `select` holds its `option "Label" value="x"` children, written out or from a `for`. Its
`value` is the chosen option's `value`; `change` hands the action that string. iOS draws a
pop-up button whose menu lists the options, the Mac a pop-up button, the web the browser's
select; in a grouped row after a `text` it is the row's accessory.

```contract
component App
  state course = ""
  action pick(v: string)
    course = v
  view
    list listStyle="inset-grouped" height="100%"
      section
        row
          text "Course"
          select value=course change=pick aria-label="Course" testId="course"
            option "None" value=""
            for c in ["Breakfast", "Lunch", "Dinner", "Snack", "Dessert", "Drinks"] key=c
              option c value=c
        footer
          text (course == "" ? "Choose a course." : `${course} it is.`) testId="picked"
```

```contract-test
test "a course is picked"
  type "course" "Dinner"
  expect text "picked" == "Dinner it is."
```

- In a test or a drive, `type` picks an option by its `value`; a tap does not open the menu.
- An option whose `value` is `""` stands for none chosen ("None", "Choose…"). Two to five
  short options are a `choice` (a segmented control).
- `optgroup label="Installed"` around some of the options puts them under a heading in the
  menu, and its `disabled` disables them all. A second `text` in an option stands under its
  title in the menu (on Windows, beside it), and the option then needs a `value`.
- A `select` is no wider than what holds it (an implied `max-width: 100%`), however long its
  options. Beside a label in a row it keeps its width until the row is full: let the row
  wrap (`flex-wrap="wrap"`), or give the select `min-width=0` to shrink with the row.

## screen: a second screen, a list and its detail, and Back
names: navigate, navigation, navigationBack, back, detail, route, routes, router, list-detail, master-detail, deep-link, deep link, protocol_handlers, openURL, url-scheme, back button, back-button, back title, backButtonDisplayMode, headerBackTitle, backButtonTitle, backBarButtonItem, navigationBackTitle, large title, large-title, largeTitle, prefersLargeTitles, navigation bar, navigation-bar, navbar, UINavigationBar, phase, stage, anchor, hashchange, location.hash

A second screen is a route. `routes` gives each screen a path, the root draws `stack(nav)`, a
row `push`es its detail and `back` returns. That gives the web its Back (the browser's Back
pops the stack; Forward comes through `navigate`), a reload that keeps the place and a link to
every screen (`/recipe/Ramen` opens on that recipe, the list under it), and iOS its navigation
bar, Back button and edge swipe. Screens swapped by `if showingDetail` get none of these
(`lower-screen-by-state`).

```contract
routes nav
  recipes "/"
    recipe "/recipe/:name"

component App
  action open(name: string)
    nav = push(nav, path("recipe", name))
  action back
    nav = back(nav)
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "recipes"
          column navigationKey=`${e.id}` navigationScroll="list" position="absolute" inset=0 display="flex" flex-direction="column"
            header padding="8px 16px"
              text "Recipes" role="heading" aria-level=1
            list id="list" listStyle="inset-grouped" flex=1 min-height=0
              section
                for n in ["Pancakes", "Ramen", "Tacos"] key=n
                  button press=open(n) testId=`recipe-${n}`
                    text n
                    image "symbol:forward-chevron"
        if e.name == "recipe"
          column navigationKey=`${e.id}` position="absolute" inset=0
            header display="flex" align-items="center" gap=8 padding="8px 16px"
              button id="back" press=back aria-label="Back"
                image "symbol:back"
              text e.params.name role="heading" aria-level=2 flex=1
            text "Two eggs, a cup of flour, a cup of milk." padding=16 testId="recipe-body"
```

- A window 900 px wide or more on the web shows the list beside its detail, as a split view
  does, with nothing to write: the first route's rows push (a `link`, or a `press` that writes the
  router) and draw the `forward-chevron`; a chevron on a row that only selects is decoration. A
  phone pushes. A row pressed while a detail shows pushes another; to swap the detail instead,
  `open` replaces when one shows: `nav = top(nav).name == "recipe" ? replace(nav,
  path("recipe", name)) : push(nav, path("recipe", name))`.
- The chevron is the row's last child with no colour or size of yours: UIKit's grey
  disclosure. A row that wraps (`flex-wrap`) at large text sizes wraps its parts in a `row
  flex=1 min-width=0 flex-wrap="wrap"` and leaves the chevron after it, at the trailing edge.
- Each route keeps its own scroll: a pushed screen opens at its top, and Back returns to the
  list where it was left. What an `if` swaps inside one route's scroll keeps that scroll's
  place, as a web page's does, so the stages a person moves through (a quiz's start, its
  questions, its results) are routes too; swapped by a state, the next stage opens where the
  last was scrolled to, part way down and under the bar. Build locations with
  `path("recipe", name)`; a route's parameters are strings (`e.params.name`). In tests, `clock settle` after each push and back. A form
  over the screen is a sheet (`contract vocab modal`).
- A fragment names a place on a screen, never another screen: `path("recipe", name) +
  "#steps"`, a `link href="#steps"` on the screen shown, or a deep link's `#steps` is the
  same visit with `fragment(e) == "steps"`. A web session that reads `fragment(e)` looks
  for `id="steps"` as content arrives. If the target is missing, a jump on the same visit
  leaves the web page in place. Native hosts fall back to the top and log a missing id.
  Back restores the reading position. A test opens there with `at "/recipe/Ramen#steps"`.
- A welcome shown at first launch only is not a second route: the main screen is the root
  route and shows the welcome while a `persist` flag is unset (`contract vocab first-launch`).
  A stack's first visit keeps its root route: `replace` to another route is refused there.
- A route's first child, a `header` holding one heading, is iOS's navigation bar: an
  `aria-level=1` heading is its large title, a lower level the inline title. A pushed route
  has the platform's Back button and edge swipe with nothing written; a control whose `id`
  is the root's `navigationBack` runs your action and titles the button. Android, Linux and
  the web add no Back button and draw that control in the `header`, so write one there:
  `button id="back" press=back aria-label="Back"` with `image "symbol:back"`.
  They draw the `header` as an ordinary box: `display="flex" align-items="center"` on it and
  `flex=1` on the heading, or on a `column` around the heading and its subtitle, put its
  parts in one row.
- The Back button's title: exact3 leaves UIKit's default back button, which on iOS 26 and
  later is a bare chevron. For "‹ Settings", put a
  `button id="back" press=back` with `text "Settings"` (no `‹`: iOS draws it) in the pushed
  route's `header`, with `navigationBack="back"` on the root.
- A deep link (`protocol_handlers` in app.json, `contract vocab app-json`) arrives at `navigate`.
  In a session, open or deliver one directly (e.g. `exact open ios /p/sample%3A%2F%2Fp%2Fabc`, or
  `type <root> sample://p/abc` against the `navigate=` root node in an authored test; a path such
  as `/recipe/Ramen` works on every host).

More: `contract vocab navigation-stack` (a list, its detail, a create sheet, a delete alert)

## notfound: a location no route matches (404, an unknown page)
names: not-found, 404, unknown-route, unknown-url, missing-page

A location no route matches (a mistyped link, a stale bookmark) keeps its URL and shows "Page not
found" with a Go Home link: with no `notfound` line in `routes`, the compiler writes it and that
screen into your `for e in stack(nav)`. An `outlet` shows that screen with a `notfound` line (last,
no path); `notfound MyNotFound` shows your own component. In a `for`, a `notfound` line lets you
draw your own, a route like any other. A detail whose id names nothing (`/recipe/999`) matches its
route: say "No such recipe" there, with a way back (`pattern list-detail`).

```contract
routes nav
  recipes "/"
  notfound

component App
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          if e.name == "notfound"
            text `Nothing at ${e.url}` testId="missing"
```

## modal: a form over the screen, with Save and Cancel
names: dialog, sheet, closedby, popup, grabber, sheet-grabber, prefersGrabberVisible, sheetCornerRadius, preferredCornerRadius

A form you lay out (fields, Save, Cancel) is a route presented as a sheet:
`navigationPresentation="modal"` on its root, its Cancel the control whose `id` the root's
`navigationBack` names, so the iOS swipe down and the web's Escape press it, and the screen
under it is inert. A question with buttons only is a `dialog role="alertdialog"`
(`contract vocab confirm`). A `dialog` you lay out yourself is a smaller thing: the web's and
macOS's modal `dialog`, and on iOS a sheet as tall as its content, with no bar. One whose own
`background-color` or `background-image` you write is your box, not the platform's: on iOS it is
HTML's top layer, over any sheet, centred, its own `animation` its entrance and, when an `if`
removes it, its `-exact-exit-animation` its exit.
`role="dialog"` on a `column` gets no Escape, focus or sheet anywhere. A `dialog` opens with
`showModal(id)` or `commandfor=id command="show-modal"` and takes no `open`: in HTML `open` alone
shows a dialog non-modally, and a dialog that state holds open is not available yet.

```contract
routes nav
  home "/"
    rename "/rename"

component App
  state name = "One"
  state draft = ""
  action open
    draft = name
    nav = push(nav, "/rename")
  action back
    nav = back(nav)
  action edit(v: string)
    draft = v
  action save
    name = draft.trim()
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 padding=16 gap=8
            text name testId="name"
            button press=open testId="rename"
              text "Rename"
        if e.name == "rename"
          column navigationKey=`${e.id}` navigationPresentation="modal" position="absolute" inset=0
            header display="flex" align-items="center" justify-content="space-between" padding="8px 16px"
              button id="back" press=back aria-label="Cancel" testId="cancel"
                image "symbol:close"
              text "Rename" role="heading"
              button press=save buttonStyle="bordered-prominent" aria-label="Save"
                disabled=(draft.trim() == "") testId="save"
                image "symbol:checkmark"
            input value=draft input=edit aria-label="Name" autofocus=true margin=16 testId="field"
```

- In tests, `clock settle` after the push and after Save. A sheet's height:
  `navigationDetent="medium"` (or `"fit-content"`, or `"45%"` of the sheet's maximum).
- A sheet's grabber is the platform's: iOS shows one on a sheet with several detents.
  `navigationGrabber="visible"` or `"hidden"` on the route says otherwise; draw none.
- A sheet's corners are the platform's: on iOS 26 and later a large sheet is rounded like
  the display and floats inset from the bottom edge, as UIKit's own does. A `border-radius`
  on the route is its corner radius (UIKit's `preferredCornerRadius`), which also runs a large sheet to the
  bottom edge.

More: `contract vocab navigation-stack` (a list, its detail, a create sheet, a delete alert)

## confirm: ask before what can't be undone (delete, close, cancel)
names: confirmation, alert, alertdialog, delete-confirmation, Alert, showModal, prompt, rename, action sheet, action-sheet, actionSheet, ActionSheetIOS, showActionSheetWithOptions, UIAlertController, NSAlert.icon, dialogIcon

A `dialog role="alertdialog"`: its `aria-label` the question, a `text` the message, each action
a `button` with `press` that also closes it, and one Cancel (a closing button with no
`press`). It is iOS's alert, the web's modal `dialog`, macOS's alert, where one `image` in it
replaces the app's icon. Open it from an action
with `showModal(id)` (an action that asks first), or from a button with
`commandfor=id command="show-modal"`. It takes no `open`: in HTML `open` alone shows a dialog
non-modally, and a dialog that state holds open is not available yet.

```contract
component App
  state items = ["Milk", "Eggs"]
  state aimed = ""
  action ask(item: string)
    aimed = item
    showModal("remove")
  action remove
    items = items.filter(i => i != aimed)
  view
    column padding=16 gap=8
      for i in items key=i
        button press=ask(i) destructive=true testId=`delete-${i}`
          text `Delete ${i}`
      dialog id="remove" role="alertdialog" aria-label=`Delete ${aimed}?`
        text "This can’t be undone."
        button press=remove destructive=true commandfor="remove" command="close" testId="remove-confirm"
          text "Delete"
        button commandfor="remove" command="close" testId="remove-cancel"
          text "Cancel"
```

- Ask first for what can't be undone: a detail screen's Delete, Close Poll, Cancel Event, a bulk
  clear. A routine or recoverable step asks nothing: a row's swipe (`contract vocab swipe`), a
  row removed from a form being edited.
- Its rows are only text, actions and one Cancel; a form is a sheet (`contract vocab modal`).
  In tests, `clock settle` after it opens, then `tap "remove-confirm"`.
- A prompt (rename, a name for a new list) is the same alert with an `input` row:
  `input value=draft input=editDraft placeholder="Name"` among its rows. iOS's alert shows it
  as its own text field, macOS's `NSAlert` beneath its message; each keystroke is the input's
  `input`, so the action's `press` reads `draft`. Return presses the first action that is not
  destructive (nothing while it is disabled), unless the field has a `submit`, which then has
  Return alone. `disabled=(draft == "")` on Save dims it while the field is empty.
- An alert that only tells ("Couldn't save.") is a `text` and one closing button, no action:
  the platform's one-button alert. Set the message in state, then `showModal(id)`
  (`contract vocab error-alert`). Leave `closedby` unwritten: iOS has no dismissible form of it.
- Escape and Back cancel an alert. A tap beside it does nothing. On the Mac, a lone
  Cancel button also takes Return. Leave `closedby` unwritten. Use `closedby="any"`
  for an action sheet on an iPhone or a dialog a click outside closes on the web.
- A closing button without `press` is Cancel. To run an action on cancellation, give
  that button a name and add `press=abandon -exact-button-role="cancel"`. Have
  `abandon` take no parameter. Clicking the button, Escape or Back runs it once.
  Save and programmatic close skip it. Use the dialog's `close=` for every close.
- Several actions and no `text` make an action sheet (an "Open in…" chooser). An iPhone
  opens it at its button, or from the bottom before iOS 26. A tap outside closes it. If you
  write no Cancel, iOS and the Mac add one in the person's language; it runs `cancel`,
  then `close`, like a tap outside on the web.

More: `contract vocab navigation-stack error-alert`

## date: the date, the time and the day
names: day, today, clock, time, Date, exactTime

With `resource time = exactTime()`, read `time.epochAtZero + performanceNow()` when
writing an entry. A display clock can be a minute behind at midnight. `time.utcOffset`
is the offset now. For a stored or imported time, pass `time.timeZone` in its place, so a
time in July reads the same in December: `formatTime(at, time.timeZone, "short")`,
`formatDay(at, shown, time.timeZone, "day")`, and `formatDate(at, time.timeZone, "iso")` for
a day key such as `"2026-03-14"`. An unknown zone or invalid instant prints `""`.

```contract
component App
  state now = 0
  state days = []
  resource time = exactTime()
  derive shown = time.epochAtZero + now
  derive today = formatDate(shown, time.utcOffset, "iso")
  task tick mount
    every(60000, step)
  action step
    now = performanceNow()
  action log
    let at = time.epochAtZero + performanceNow()
    now = performanceNow()
    days = days.concat([formatDate(at, time.utcOffset, "iso")])
  view
    column padding=16 gap=4
      text formatDate(shown, time.utcOffset, "medium") testId="date"
      text formatTime(shown, time.utcOffset, "short") testId="time"
      text today color="-exact-secondary-label" testId="day"
      button press=log testId="log"
        text "Log"
```

- Store `at`. The timer reads milliseconds since launch, which restart at zero and, on
  Linux and in most browsers, leave out the time that the device sleeps. `at` counts it.
  Tick every minute for a date, every second for a clock. The current `utcOffset`
  follows daylight saving and zone changes.
- In tests, pin `epoch "2026-03-15T06:30:00Z"` and `time-zone "America/Los_Angeles"`.
  Advance an hour with `clock +3600000`.
- Without a `strings/<locale>.json` table, dates, times and numbers are as in American English
  on every device. `{}` in `strings/en.json` and `strings/en-GB.json` gives British devices theirs.

More: `contract vocab dates-and-days timers`

## persist: keep a setting across launches
names: persisted, remember, localStorage, AsyncStorage, UserDefaults

A root `state` that ends in `persist` is read before the first frame and saved after every
change (the page's `localStorage`, `UserDefaults` on Apple).

```contract
component App
  state goal = 2000 persist
  state units = "ml" persist
  action setGoal(g: number)
    goal = g
  view
    column padding=16 gap=8
      text `Goal: ${goal} ${units}` testId="goal"
      button press=setGoal(2500) testId="goal-2500"
        text "Set 2,500"
```

- A number, string, bool or record of these, or an option or list of one. Changing a kept
  record's fields starts it from its declared value. JSON over 256 KiB (web: 64 KiB) is not
  saved (the log says so). Keep data that must survive in a source
  (`contract vocab files-and-grants`). Only the root persists. A `reload` keeps
  it; so does a drive with `--storage s1` (web: `--keep-storage` too).
- `forget units` in an action clears it.
- `state open = false restore` keeps it with its window or tab; `forget` works there.

More: `contract vocab persisted-setting`

## form: keep what a person typed, and only for that person
names: forms, draft, drafts, unsaved, wizard

A form is a route, and its component holds the text. On the web a reload, Back and Forward
bring the text back. Another item or the next person starts empty, because each visit has its
own state. State in the root does the opposite: a reload loses it and a sign-out leaves it.

```contract
routes nav
  notes "/" Notes
    note "/new" NewNote

component App
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%"
      outlet

component Notes
  view
    link "New note" href=path("note") testId="new"

component NewNote
  state body = ""
  view
    column gap=8 padding=16
      h1 "New note"
      textarea bind=body aria-label="Note" testId="body"
```

- Give each step of a form its own route, so the browser's Back shows the step before.
- In an app with a sign-in, guard the form's route and `reset` on sign-out (`contract vocab guard`).
- To keep a form after the app closes, `persist` one record in the root that holds the owner:
  `derive draft = kept.by == me ? kept : Draft(by=me, body="")`. Clear it on sign-out too.
- On the web, a password field anywhere in the app turns the kept text off for every screen
  (`web.kept-values-disabled`). Use the record there.

More: docs/site/pages/forms.md

## guard: a screen only for signed-in people
names: sign-in, signin, login, log-in, sign-out, signout, logout, auth, protected route, route guard

The sign-in is a route. `when … else redirect …` under another route opens it instead
while nobody is signed in. The guarded screen draws nothing and makes no request.

```contract
routes nav
  home "/" Home
    when signedIn else redirect login
  login "/login" Login

component App
  state me = "" persist
  derive signedIn = me != ""
  provide
    signIn
    signOut
  action signIn(name: string)
    me = name
    nav = reset(nav, path("home"))
  action signOut
    me = ""
    nav = reset(nav, path("login"))
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      outlet

component Login
  inject
    signIn: action(string)
  view
    button press=signIn("Kit") testId="sign-in"
      text "Sign in as Kit"

component Home
  inject
    signOut: action()
  view
    button press=signOut testId="sign-out"
      text "Sign out"
```

- A guard also covers the routes indented under its route.
- `reset` ends every visit, so the browser's Back opens none of the last person's screens.

More: docs/site/pages/sign-in.md

## swipe: a list row's swipe actions
names: delete, swipe-actions, swipeActions, swipe-to-delete, swipeleft, swipeContent, swipeLeading, swipeTrailing, swipe actions

`delete=action` adds a red Delete button beside a list row. On iOS a full
swipe on a grouped row runs the action. Set `disabled=true` beside `delete=`
to disable deletion while keeping the row available. If the action needs
confirmation, open an alert in the handler (`contract vocab confirm`).
On a `list` with `bind=selected`, `delete=ask` runs the action for the
selected rows: on macOS Edit > Delete and the two Delete keys send it.
In tests, `tap "item-Milk-delete"` presses the generated button. Its test
identifier is the row's `testId` followed by `-delete`.

```contract
component App
  state items = ["Milk", "Eggs"]
  action remove(item: string)
    items = items.filter(i => i != item)
  view
    list listStyle="inset-grouped" flex=1
      section
        for i in items key=i
          row delete=remove(i) testId=`item-${i}`
            text i
```

- Put `delete=` on a row in a list that runs down the page, including a grouped list's
  `section`, or on a card in a `column` or `scroll` (warning `lower-delete-row` in a `row`
  or a grid). Use `listStyle` to choose their style
  (`"inset-grouped"`, `"grouped"`, or `"plain"`), as in the example; `listStyle="none"` keeps
  rows of your own drawing, which are no cells. On iOS and macOS `"sidebar"` is the list that a
  split's first page names in `navigationScroll`.
- `swipeleft=action` and `swiperight=action` are not swipe actions: the node follows the
  finger and the one action runs when it lifts past 64 points, with no button revealed
  (a message's swipe to reply; `contract vocab swipeleft`). A row that shows Delete is
  `delete=`.

On iOS and macOS, name the actions on each edge of a horizontal snap
scroll. Give the content and each button a distinct literal `id` inside
the row. You can reuse those names in the next row. Each group lists
the outermost button first. The edges follow the row's writing direction.

```contract
component App:
  state result = "Word"
  action choose(name: string):
    result = name
  view:
    list listStyle="inset-grouped" flex=1:
      section:
        scroll swipeContent="row"
          swipeLeading=SwipeActions(ids=["pin"], allowsFullSwipe=true)
          swipeTrailing=SwipeActions(ids=["reset", "delete"], allowsFullSwipe=false)
          row id="row" width="100%" flex-shrink=0 scroll-snap-align="start":
            text result
          button "Pin" id="pin" press=choose("Pinned") flex-shrink=0
          button "Reset" id="reset" press=choose("Reset") flex-shrink=0
          button "Delete" id="delete" press=choose("Deleted") flex-shrink=0
```

A full swipe on the leading edge presses Pin. A swipe on the trailing
edge reveals both buttons and waits for a choice. Omitting `allowsFullSwipe`
also waits for a choice. A string such as `swipeTrailing="reset delete"`
keeps its reveal-only behavior. VoiceOver offers each enabled button as a
custom action on the content.

On iOS, Android and macOS, `toggle=` on a row with `delete=` says when Delete opens
and closes: `toggle=swiped(item)` with `action swiped(item: string, event: ToggleEvent)`,
where `event.newState` is `"open"` or `"closed"`. On iOS, macOS and
the web it also works on a `scroll` with `SwipeActions`. The other hosts refuse it on both.

The web takes `swipeTrailing=SwipeActions(ids=[…])` and shows its buttons. It refuses
`swipeLeading`, `allowsFullSwipe=true` and `delete=`.

More: `contract vocab list-rows` (search, filter, the long-press menu)

## task: a timer, once or repeating (every, after)
names: every, after, timer, interval, setInterval, setTimeout, debounce, autosave

`every(ms, action)` repeats, `after(ms, action)` fires once and `every(frame, action)`
ticks each frame. The action takes no parameters. A computed `ms` is read when the
task arms or its `key=` changes. `mount` starts at launch, `when cond` runs while
`cond` holds and `key=x` restarts the task when `x` changes.

```contract
component App
  state seconds = 0
  task t mount
    every(1000, tick)
  action tick
    seconds = floor(performanceNow() / 1000)
  view
    text `${seconds}s` testId="n"
```

- Store `performanceNow()` in state. A derive ignores passing time.
  Missed ticks fire once on resume. In tests, advance time with `clock +N`.
- A new key in `Card() key=x` restarts state and timers. A keyed row keeps them
  as it moves. A child hidden by `if` or `match` stops its timer, not its state.
- A screen with state can own a timer. `when visitVisible()` pauses it while
  another page covers the screen.

More: `contract vocab timers timer-in-a-component`

## mutation: send a write and observe its reply
names: send, mutate, post, put, patch, request

`then` calls an action, which can take the reply (`r: Reply`). A failed request calls
`on failed(e):` instead. Both rerun the reads in `refreshes`. `added` keeps its last
reply (`none` at first) until the next one, so test `pending(added)` before you read it.
A new send replaces the pending request. `queue` sends one at a time. `parallel` gives
each reply to `then`, in arrival order.

```contract
type Reply = {
  ok: bool,
}

source addItem(name: string) -> Reply:
  url "https://items.example/items"
  method "POST"
  body json

component App:
  state note = ""
  mutation added as shape Reply
    then landed
    on failed(e):
      note = "Could not confirm."
  action landed:
    note = match added { case some(r) => r.ok ? "Saved" : "Refused", case none => "" }
  action add:
    send added = addItem("Milk")
  view:
    column:
      button "Add" press=add disabled=pending(added) testId="add"
      text note testId="note"
```

Send once per path unless queued or parallel.

More: `contract vocab after-a-write`

## resource: a read from the data module
names: sources, fetch, load, useEffect, useQuery, query, transient, no-store, volatile, ephemeral

`resource name = source(args) as shape T else empty()` reads a declared Contract `source` or
collection, a named export in `app.ts`, or a Rust source; arguments are state, so a change asks
again. Until answered it is `else empty()`. `pending(name)`: in flight; `failed(name)`: no answer;
`current(name)`: matches current args. `when cond` skips while false. Root only. It never retries
or polls: use `refresh name`, a mutation's `refreshes name` or a `live` source.

```contract
component App
  state q = ""
  resource hits = search(q) as shape string[] else empty()
  action edit(v: string)
    q = v
  view
    column gap=8
      input value=q input=edit aria-label="Search" testId="q"
      text `${hits.length} found` testId="n"
```

- Ladder (`Contract → .ts → Rust`): prefer declared `source`/collections; export one named function
  per source in `app.ts` for JS logic; Rust only when necessary. Answers match the shape
  strictly. `transient` skips launch caching.

More: `contract vocab fetch-loading-error`

## source: one HTTP request declared in Contract (a GET, a GraphQL query), with no data module
names: declared, http, get, rest, endpoint, url, api, graphql, json, pointer, refusal, live, timeout

`source name(param: type) -> T` (or inside an `api` block) at the top of `app.contract` declares
an HTTP read or write directly in Contract: `url` (required; `{param}` puts the argument in,
encoded), `method` (`GET` unless named), `header "Name" "value"` (`{param}`, or `{secret:name}`
for a held secret), `body json` (the parameters as one JSON object) or `graphql "…"` (a `POST` of
the operation and its variables), and `pointer "/data/items"` (a JSON Pointer to the answer). The
engine makes the request, so an app whose sources are declared in Contract (or backed by a
declared collection) needs no `app.ts` and links no JavaScript runtime (`P9`). The URL's origin is
its grant. The answer reads the shape's fields by name and ignores the rest; an absent `option`
field is `none`.

```contract
type Current = {
  temperature_2m: number,
}

source weather(latitude: number, longitude: number) -> Current
  url "https://api.open-meteo.com/v1/forecast?latitude={latitude}&longitude={longitude}&current=temperature_2m"
  pointer "/current"

component App
  resource now = weather(52.52, 13.41) as shape Current
  view
    text `${now.temperature_2m}°` testId="temp"
```

- For a status outside 200–299, a nonempty top-level string `reason` supplies both
  `code` and `reason`. Add `refusal "error"` to try `error` second, or a JSON Pointer such as
  `refusal "/error/code"` for a nested member. An `api` sets a default that a source can
  override or clear with `refusal none`. Without a matching string, `code` is `"error"` and
  `reason` is `""`.
- `live`, alone on a line, keeps a resource's answer up to date: Exact asks again about once a
  second, unseen unless the answer differs, and after each `send` over a declared source. Another
  `send` (a module's function, `app.ts`) asks only for what its mutation `refreshes`. A server that
  sends an `ETag` and honors `Prefer: wait=7` answers when the answer changes instead. The source
  only reads, and its resource has no `for` or `pages`.
- `timeout 20000` fails a request with `timeout` after that many milliseconds. A source clears
  its `api`'s with `timeout none`.
- For a GraphQL error in a 2xx reply, check the first error's `extensions.code`,
  then `extensions.errorCode`. The first nonempty string supplies both `code` and
  `reason`. The same defaults apply if neither qualifies.
- `failure(now)` can also report `offline`, `timeout`, `refused` or `shape` for an
  answer outside the shape.
  Custom transforms, token refresh, pagination, and offline queues use named
  exports in `app.ts`, or Rust when TypeScript cannot express the work well.
- A `send` may use one with `method "POST"` and `body json`; rename a field in a `derive`.

More: `contract vocab declared-source`

## match: take an option apart (some, none)
names: case, option, optional, null, undefined, nullable

There is no `null` and no truthiness: a value that may be missing is an `option<T>`, `some(x)` or
`none`, and `match` takes it apart with both arms, each once: as an expression, as a statement
in an action (`match o`, then indented `case some(v)` and `case none`), or as a view node. A
mutation's reply, `first(xs)` and `parseNumber(s)` are options.

```contract
component App
  state picked = none
  derive label = match picked { case some(p) => `Picked ${p}`, case none => "Nothing yet" }
  action pick
    picked = some("tea")
  view
    button press=pick testId="pick"
      text label testId="label"
```

- `if x` needs a bool, never an option: take it apart with `match`, or compare it.

## for: one node per item
names: each, forEach, v-for, list-render, index

`for item in items key=item.id` repeats its nodes once per item. The key, a string, number or bool,
unique and stable, is the row's identity: its state, focus and animation follow the item. A second
name binds the index: `for s, i in items key=s`. An action has no loops: reshape a list with `map`
and `filter` in a `derive`, or in the data source.

```contract
component App
  state items = ["Milk", "Eggs"]
  view
    column gap=4
      for s, i in items key=s
        text `${i + 1}. ${s}` testId=`row-${i}`
```

- A key that is the index (`key=i`) gives a row that moves or is deleted the wrong state: key by an id.

## if: show nodes only under a condition (else, else if)
names: when, else, conditional, v-if, ternary

`if cond` over indented nodes shows them while `cond` is true; `else if cond` and `else` follow
at its indent. The condition is a bool, with no truthiness (`xs.length > 0`, not `xs`).
A view and an action choose with `if`, an expression with `cond ? a : b`; `when` is a task's gate.

```contract
component App
  state n = 0
  action more
    n = n + 1
  view
    column gap=8
      if n == 0
        text "Nothing yet"
      elif n < 3
        text `${n} so far`
      else
        text "Plenty"
      button press=more testId="more"
        text "More"
```

- A component's view root is an element: wrap an `if` in a `column`.

## let: a name inside an action
names: local, const, variable

An action reads the state it started with, and its writes commit together, so `doubled = count * 2`
after `count = count + 1` uses the old `count`. `let next = count + 1` binds a local, read after
its declaration, in its block, never reassigned, and not a name already in scope.

```contract
component App
  state count = 0
  state doubled = 0
  action advance
    let next = count + 1
    count = next
    doubled = next * 2
  view
    button press=advance testId="advance"
      text `${count}/${doubled}` testId="result"
```

- A `let` reassigned (`type-let-reassign`) is a `state`, or choose the value where it is bound.

## fn: a function you write
names: function, functions, helper, util

`fn name(a: T, b: U): V = expr` at the top of a file is an effect-free, nonrecursive expression, called
positionally from a view, a `derive` or an action. It reads no state: pass what it needs. A call
of an action gives no value, so a value computed in more than one place is a `fn`.

```contract
fn tax(price: number, pct: number) -> number = price * pct / 100

component App
  state price = 40
  derive total = price + tax(price, 8)
  view
    text `${total}` testId="total"
```

- No loops: a list is reshaped with `map`, `filter`, `concat` and `slice`.

## shape: a record type, and the type of a data answer
names: record, struct, interface, typedef, model

`type Item = { field: type, ... }` declares a record; a type is `number`, `string`, `bool`,
`T?`, `T[]` or another shape. Build a record with named arguments, `Item(id="1", ...)`,
and update it with postfix `item with { done: true }`. A resource's `as shape T` and a data
source's answer are this type.

```contract
type Item = {
  id: string,
  title: string,
  done: bool,
}

component App
  state item = Item(id="1", title="Milk", done=false)
  action toggle
    item = item with { done: !item.done }
  view
    button press=toggle testId="item"
      text `${item.title}: ${item.done ? "done" : "to buy"}`
```

- A constructor, JSON data file or source answer can omit a field with a literal default such as `done: bool = false`.
  Use a matching boolean, finite number, string or enum member, `[]` for a list or `none` for `T?`. A supplied `null` requires `T?` and stays `none`.
- A settled record has every field. Use `T?` for a field whose value can be absent.

## props: a component's inputs, and its children
names: prop, children, slot, component

A child `component` declares `props` as indented `name: type` lines (a type `action` takes a
handler, optional with `= noop`) and takes named arguments, as `Tag` does. The root is the
file's first component. A `slot` line after `props`, with `children` in the view, places the
nodes the caller indents under the use. Props are read-only.

`inject` shares values with those nodes. In `Card(id=x) key=x`, the suffix is the child's key,
a string, finite number or Boolean. A new key, unlike a new prop, gives the child and its
descendants fresh state.

```contract
component App
  state chosen = ""
  action choose(t: string)
    chosen = t
  view
    column
      Card(title="Drinks")
        Tag(label="Tea", pick=choose("Tea"))
      text chosen

component Card
  props
    title: string
  slot
  view
    column
      text title
      children

component Tag
  props
    label: string
    pick: action
  view
    button press=pick
      text label
```

- Pass results of root tasks, mutations and resources as props.

## inject: values and actions a component shares with the components inside it
names: provide

A component's `provide:` answers the `inject:` of every component its own view uses. To reach
the items its caller writes in the default slot, it lists the bindings in a `slot:` block. Give
an action its parameter types in the group and in the `inject:`.

```contract
component App
  view
    Group()
      Item(label="Tea")
      Item(label="Milk")

component Group
  state current = "Tea"
  action select(t: string)
    current = t
  slot
    groupValue = current
    groupSelect = select
  view
    row
      children

component Item
  props
    label: string
  inject
    groupValue: string
    groupSelect: action(string)
  view
    button aria-pressed=(groupValue == label) press=groupSelect(label)
      text label
```

- A plain `slot` keeps only the caller's providers. A slot cannot replace a provider or a
  different component's slot binding. Nested uses of the same group read the nearest group.

## derive: a value computed from state
names: computed, memo, useMemo, selector, getter

`derive name = expr` is recomputed when what it reads changes. It is read-only, never assigned in an
action, and not state: whatever can be calculated from state is a derive, not a second `state`
kept in step. Cycles are refused.

```contract
component App
  state nums = [1, 5, 9]
  state min = 4
  derive big = nums.filter(n => n >= min)
  view
    text `${big.length} of ${nums.length}` testId="n"
```

- A derive is no timer: one that reads `performanceNow()` shows the time of its last recompute.

## action: what a press, an input or a key does
names: state, useState, handler, onClick, onPress, onChange, setState, reducer

`action name(params)` over indented statements: `x = expr` on its own state, `let`, `send`, `refresh`,
`if`/`else`, `match`, a host command, or a call of another action. No loops, awaits or returns; the
writes commit together. An event passes the arguments the handler captured, then its payload:
`press=add(1)`, `input=edit` (the new text), `change=toggle(i.id)` (the new bool).

```contract
component App
  state n = 0
  action add(by: number)
    n = n + by
  view
    row gap=8
      button press=add(1) testId="inc"
        text "+1"
      button press=add(-1) testId="dec"
        text "-1"
      text `${n}` testId="n"
```

- `state name = value` is what actions write; `persist` keeps it across launches.
- An action reads the state it started with: bind a value with `let` to read it after writing it.

## stepper: an editable count with plus and minus buttons
names: quantity, spin-button, increment, counter

On iOS and macOS, `input type="number"` is an editable field without a stepper.
Their own is a control beside it: `contract vocab native-stepper`.
Width, `min`, `max` and `step` do not add buttons.
On the web, browsers may show spin buttons that change the value by `step`
(default 1). Use `appearance="textfield"` to hide them.

For steps of 5 on every host, add buttons. Enable them only for multiples
of 5 and stop at 5 and 30.

```contract
component App:
  state qty = "10"
  derive n = match parseNumber(qty) { case some(v) => v, case none => 0 }
  derive valid = n >= 5 && n <= 30 && n % 5 == 0
  action adjust(by: number):
    qty = `${n + by}`
  view:
    row gap=8:
      button press=adjust(-5) disabled=(!valid || n == 5) aria-label="Decrease" testId="less":
        text "−"
      input bind=qty inputmode="numeric" aria-label="Quantity" testId="qty" flex=1 min-width=0
      button press=adjust(5) disabled=(!valid || n == 30) aria-label="Increase" testId="more":
        text "+"
```

## native-stepper: the platform's plus and minus buttons on iOS and macOS
names: UIStepper, NSStepper, -exact-stepper

`appearance="-exact-stepper"` draws an `input type="range"` as `UIStepper` or
`NSStepper`. Its value is a number from `min` to `max`. A press moves it by `step`,
and holding a button repeats until the last step. `input` runs for each step and
`change` once, when the button is let go. VoiceOver reads the name and the value,
and adjusts it. The control shows no number, so show it beside:

```contract
component App:
  state perDay = 10
  view:
    list listStyle="inset-grouped":
      section:
        row:
          text `New cards per day: ${perDay}`
          input type="range" appearance="-exact-stepper" min=5 max=30 step=5 bind=perDay aria-label="New cards per day" testId="perDay"
```

The web, Android, Linux and Windows refuse this `appearance`. Remove it there for a slider.

## color-picker: the platform's own picker for a color
names: color-well, colour-picker, UIColorWell, UIColorPickerViewController, NSColorWell, NSColorPanel

`input type="color"` opens the picker of the browser, iOS, macOS or Linux. Its value is
`#rrggbb` text by default. On iOS and macOS, add `alpha=true` to edit opacity
and receive `#rrggbbaa`, such as `"#ffff0099"` for yellow at 60% opacity.
`input` runs for each color a person tries and
`change` once, when the picker closes on another color:

```contract
component App:
  state tint = "#336699"
  state saved = "#336699"
  action preview(value: string):
    tint = value
  action save(value: string):
    saved = value
  view:
    column gap=12 padding=16 align-items="flex-start":
      input type="color" value=tint input=preview change=save aria-label="Highlight color" testId="tint"
      text "Highlighted text" background-color=tint
```

On Linux it opens GTK's color dialog, which gives one color when the person
presses Select, so `input` and `change` run once each. Android and Windows refuse
it. Offer the colors as buttons or in a `select` there.

## gradients: CSS backgrounds and masks
names: background-image, mask-image, repeating-linear-gradient

`background-image` takes `none` or up to four layers of `linear-gradient()`,
`radial-gradient()`, `conic-gradient()` and `repeating-linear-gradient()`.
`mask-image` takes one gradient. Each takes at most 64 colour stops.
A radial gradient is sized by an extent keyword or by radii: one px length
for a circle, two px or % lengths for an ellipse (`radial-gradient(120% 90% at 8% 0%, …)`).
Linear/radial stops take percentages, px lengths, or unitless zero, with two
positions allowed per colour. Omitted and mixed-unit stops are fixed up as
CSS specifies once the box size is known. Conic stops take percentages or angles.
Percentages outside 0–100%, negative radial lengths, other length units,
`calc()`, colour hints, repeating radial/conic gradients, `url()`, `image-set()`
and `cross-fade()` remain refused.

On a view, iOS and macOS paint all four kinds of gradient. Pixel stops must be
within 16,777,216 px of the start. Android paints linear and radial gradients
with percentage stops. On these three hosts, use fixed or `light-dark()` colours
and at most 16 stops per layer after expansion.

```contract
component Hatch
  view
    view width=320 height=200 background-color="#fcfcfc" background-image="repeating-linear-gradient(-45deg, transparent 0 4.243px, #e6e6e6 4.243px 5.657px)"
```

The period is the distance between the first and last fixed-up stops, measured
along the gradient line. `background-attachment` takes `scroll` or `fixed`;
`local` remains deferred. Each row paints its own background, so a repeated
hatch on separate rows does not establish one pattern across the list.

## menu: a pull-down menu of actions, and a long-press one
names: menus, popover, dropdown, pulldown, pull-down, popupmenu, menu at the click, popup at point, contextPopover, UIMenu, context menu, context-menu, contextMenu, UIContextMenuInteraction, menuitemradio, menuitemcheckbox, checkmark, menuOrder, preferredMenuElementOrder, menu order, reversed menu, menu section, section title, displayInline, sectionHeader

A menu is HTML's: a `column popover="auto" role="menu"` of `button`s, opened by a button's
`popovertarget` (on iOS a `UIMenu`; in a `header`, the bar item's pull-down). A long-press
menu is the same column, named by `contextPopover` on what is pressed, with
`contextmenu=` an action that notes which item it was. Each button closes it with
`popovertarget="<menu id>" popovertargetaction="hide"`. A button that asks first has
`commandfor="<dialog id>" command="show-modal"` instead: the menu closes and the dialog opens.

```contract
component App
  state picked = ""
  state aimed = ""
  action sort(by: string)
    picked = by
  action aim(id: string)
    aimed = id
  action remove
    picked = `removed ${aimed}`
  view
    column
      button popovertarget="sort-menu" aria-label="Sort" testId="sort"
        image "symbol:more"
      column id="sort-menu" popover="auto" role="menu"
        button press=sort("name") popovertarget="sort-menu" popovertargetaction="hide" testId="by-name"
          text "Name"
        button press=sort("date") popovertarget="sort-menu" popovertargetaction="hide"
          text "Date"
      text "Row 1" contextmenu=aim("1") contextPopover="row-menu" testId="row-1"
      column id="row-menu" popover="auto" role="menu"
        button press=remove destructive=true popovertarget="row-menu" popovertargetaction="hide"
          text "Remove"
      text picked testId="picked"
```

- The menu's title is the popover column's `aria-label` (iOS: `UIMenu(title:)`). A submenu's
  title is the name of the button that opens it.
- A checkmark: `role="menuitemradio" aria-checked=(sortKey == "name")` on the row (a toggle:
  `role="menuitemcheckbox"`).
- A row's second `text`, under the first (a block `button`, or `flex-direction="column"`), is
  its grey subtitle on iOS and macOS 14.4 or later. For example, write `text "Name"` then
  `text "A to Z"`. Side by side or on older macOS versions they stay one title.
- On iOS and macOS, put a symbol before the text. Give it an alternative such as
  `image "symbol:sf/folder" alt="Folder"` when it distinguishes the destination. The menu
  includes the alternative in the accessible name unless the button has its own label.
  From version 27 both systems also get a request to keep that symbol visible. Omit `alt`
  or write `alt=""` for decoration to leave visibility to the system.
- An `hr` between rows starts a section; `destructive=true` paints a row red.
- A titled section is a `column role="group" aria-label="Your presets"` holding its rows, as
  WAI-ARIA groups a menu's items: iOS shows the title over the section
  (`UIMenu(title:options: .displayInline)`), the Mac a section header, Android, Linux and
  Windows a title row. The web draws the group as written, so to show the title there too,
  write it inside as `text "Your presets" id="mine"` and name it with `aria-labelledby="mine"`
  in place of `aria-label`: the native menus take that text as the title, not as a row.
- A button that acts on a tap and shows a menu on a hold keeps its `press` and names the menu
  in `contextPopover`, without `contextmenu`. iOS takes it in a `header` and in the page, and
  Android anywhere.
- iOS puts the first row nearest the finger, so a menu opening upward from near the bottom
  of the screen shows its rows last first. `menuOrder="fixed"` on the trigger keeps them as
  written; `"priority"` always puts the first row nearest the finger.
- On all six hosts, `e.offsetX` and `e.offsetY` give the point inside the button
  from its padding edge, even over a child. A key or assistive press gives zero for both
  offsets and for `e.detail`, the click count.
- To open a menu at the viewport point, the button's `press` action takes
  `e: MouseEvent`, keeps `e.clientX`, `e.clientY` (both 0 from a key; then leave the insets
  `auto`), and calls `showPopover("menu", source="button")`; the popover writes them as `left`
  and `top` with `margin=0` and no `position-area`. iOS keeps the menu on its invoker (LLP 1021 D2).

A test opens one with `tap "sort"`, a long-press one with `tap "row-1" contextmenu`, then
taps the item. A row whose `popovertarget` names another menu is its submenu.

## search: the bar's search field, filtering a list or querying a server, and a search tab
names: searchable, searchbar, search-bar, UISearchBar, UISearchController, search bar, search field, hidesSearchBarWhenScrolling, hideWhenScrolling, hidesNavigationBarDuringPresentation, sticky search, search tab, UISearchTab, Tab(role: .search), automaticallyActivatesSearch, searchTabSelection

An `input type="search"` in a route's `header` is the bar's search field: on iOS UIKit's
search controller (a magnifier, a clear button, Cancel), on the web a field under the title.
Each keystroke is its `input`, and the list filters on the query, so there is no Search
button. No match is an `EmptyState` in the list's place (`pattern list-detail`).

```contract
routes nav
  home "/"

component App
  state query = ""
  state notes: string[3] = ["Groceries", "Ideas", "Recipes"]
  derive shown = notes.filter(n => n.toLowerCase().includes(query.trim().toLowerCase()))
  action search(v: string)
    query = v
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` navigationScroll="notes" position="absolute" inset=0
          header display="flex" flex-wrap="wrap" align-items="center" gap=8 padding="8px 16px"
            text "Notes" role="heading" aria-level=1 flex=1
            input type="search" value=query input=search placeholder="Search" aria-label="Search Notes"
              testId="search" width="100%"
          list id="notes" listStyle="inset-grouped" flex=1 min-height=0
            section
              for n in shown key=n
                row
                  text n
```

- When iOS places search below the title, the empty field scrolls away with the list.
  Add `position="sticky" top=0` to the `input` to keep it visible. UIKit ignores this
  setting when it integrates search into a bar.
- `flex-wrap` and `width="100%"` give the field its own line on the web; iOS places it
  itself. A field in the content with a Search button beside it is a web form's, a tell.
- To keep the title, Back and bar buttons such as Save visible during search on iOS,
  put `hidesNavigationBar=false` on the `input type="search"` directly inside the `header`.
  This leaves the field where iOS puts it. A change during a search applies to the next
  search. Omit it for the system default. Other hosts already keep the bar visible.
- A test types the query: `type "search" "gro"`, and `type "search" ""` to clear it.

The same field queries a server when a `resource` takes the query as its argument: each
change asks again (`contract vocab resource`), and the list shows the answer. To ask only on
the keyboard's Search key (Return on the web and the Mac), as for a slow or costly server,
the field's `submit` copies the query into the state the resource reads. `blur()` then closes
the keyboard, so that it does not cover the answer:

```contract
routes nav
  home "/"

type Book = {
  id: string,
  title: string,
}

component App
  state query = ""
  state asked = ""
  resource found = searchBooks(asked) as shape Book[] else empty()
  action search(v: string)
    query = v
  action ask
    asked = query.trim()
    blur()
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` navigationScroll="books" position="absolute" inset=0
          header display="flex" flex-wrap="wrap" align-items="center" gap=8 padding="8px 16px"
            text "Books" role="heading" aria-level=1 flex=1
            input type="search" value=query input=search submit=ask placeholder="Search"
              aria-label="Search Books" testId="search" width="100%"
          list id="books" listStyle="inset-grouped" flex=1 min-height=0
            section
              for b in found key=b.id
                row
                  text b.title
```

- Live, as you type: `resource found = searchBooks(query)`, with no `submit`. A test types
  the query, then `clock data` before it reads the answer; on the Search key, `type "search"
  key "Enter"`.

More: `contract vocab list-rows`

**A search tab.** Add `rel="search"` to the last root tab and keep `role="tab"`. On iOS 18
and later, UIKit shows a `UISearchTab` with the tab's own symbol and label.

With no search field, iOS 26.5 sets the tab apart at the trailing end of the bar.
iOS 27 and later group it with the other tabs by default. Write `tabPlacement="separate"`
on the search tab to set it apart without requesting focus. Only iOS takes that word.
The Mac's sidebar and Android keep the
tab where it is written. The web, Linux and Windows refuse `rel` on a tab; leave it out
in an app for them.

To add a search field, put `input type="search"` in the `header` of the tab's root route.
On iOS, `autofocus` only requests focus when the field appears. In the example below,
tapping Speakers on iOS 27.0 opens the field and the tab stays grouped.

```contract
routes nav
  tab home "/"
  tab find "/find"

component App
  state query = ""
  action pick(name: string)
    nav = select(nav, name)
  action follow(url: string)
    nav = go(nav, url)
  action edit(v: string)
    query = v
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%"
      display="flex" flex-direction="column"
      column flex=1 min-height=0 position="relative"
        for t in nav.tabs key=t.name
          column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0
            for e in t.stack key=e.id
              column navigationKey=`${e.id}` position="absolute" inset=0 display="flex" flex-direction="column"
                header
                  text (e.name == "home" ? "Home" : "Speakers") role="heading" aria-level=1
                  if e.name == "find"
                    input type="search" autofocus value=query input=edit placeholder="Search speakers"
                      aria-label="Search speakers" testId="speaker-search"
                scroll flex=1 min-height=0
                  text query
      row role="tablist"
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home")
          testId="tab-home" flex=1
          image "symbol:home"
          text "Home"
        button role="tab" rel="search" aria-controls="panel-find" aria-selected=(nav.tab == "find")
          press=pick("find") testId="tab-find" flex=1
          image "symbol:people"
          text "Speakers"
```

- For Cancel to return to the tab the search was opened from, keep `nav.tab` in the action
  that opens Search and give the field a `cancel` action that selects it again. Only iOS
  sends `cancel`. The tabs recipe has the whole app.
- A field on a list's own screen filters that list (`contract vocab search`); a search tab
  searches the app. Never push a route for the bar's search.
- A tablist accepts only tabs, so `role="search"` on a tab is an error. A second
  `rel="search"`, or one before the last tab, triggers a warning.
- A test taps the tab and types its field: `tap "tab-find"`, `type "speaker-search" "One"`.

More: `contract vocab tabs`

## keyboard: close the keyboard after a submit, or keep it open
names: dismiss keyboard, hide keyboard, close keyboard, keyboard dismiss, Keyboard.dismiss, resignFirstResponder, endEditing, hideSoftInputFromWindow, blurOnSubmit, submitBehavior

A field keeps the focus after its `submit`, as in a browser, so the keyboard stays open for
the next message or guest. After a search or the last field of a form, call `blur()` in that
action to close it. On iOS, Return also closes the keyboard of a field without a `submit`.

```contract
component App
  state query = ""
  state asked = ""
  state draft = ""
  state sent = ""
  action ask
    asked = query.trim()
    blur()
  action post
    sent = draft
    draft = ""
  view
    column padding=16 gap=12
      input type="search" bind=query submit=ask aria-label="Search" testId="search"
      text `Results for ${asked}`
      input bind=draft submit=post aria-label="Message" testId="message"
      text sent
```

More: `contract vocab keyboard-and-focus chat-thread`

## menubar: adding commands to the Mac and iPad menu bars
names: -exact-menu, -exact-menu-remove, -exact-menu-keys, Option menu item, alternate menu item, isAlternate, menu command without a button, menu bar language

Use `-exact-menu` on a button to place a command in the menu bar on macOS and
iPadOS 26 or later. The front window supplies the button and its state.
Choose `app`, `about`, `file`, `edit`, `view`, `go`, `window` or `help`. Use
`none` to keep a shortcut without a menu item. A custom menu takes its literal
title from `-exact-menu="menu(Move To…)"`. Custom menus appear before Window
in order of first use. Items follow document order. A button with
`-exact-menu="separator menu(Message)"` starts a new group in Message.
The first item never gets a leading separator. Use standard ids for standard
menus and keep parentheses and surrounding whitespace out of custom titles.

For one command shared by two panes, give each pane a stable ID. On macOS
and web, `column focusin=enter(paneId) focusout=leave(paneId):` observes
focus on its rows with `tabindex=0` and on its controls. Set `active` on
entry and clear it on exit only if it still names that pane. A move between
children sends both events. In the window, declare one
`button "Duplicate" -exact-menu="edit" aria-keyshortcuts="Meta+D" disabled=(!canDuplicate) press=duplicate(active)`.
Derive `canDuplicate` from the active selection alone. A read-only note
disables Duplicate even when a writable folder remains selected. On hosts
without row focus events, select the pane explicitly with `press`. On iOS,
Android and Linux a listener on a group that contains both fields and
buttons receives events from its fields only. Put a listener on each
pane for a separate check of its targets. Windows rejects both events.

The button's accessible label or text names its item. A shortcut is optional.
The first available `aria-keyshortcuts` chord appears beside the item. On Mac,
a text editor keeps ordinary typing and undo or redo. A disabled or inert button
cannot run.
A true `aria-selected`, `aria-pressed` or `aria-checked` checks the item.
On iPad, `button "Grade" -exact-menu="menu(Study)" disabled=(!revealed) press=grade`
keeps Grade dimmed in Study until Reveal enables it. Add
`aria-keyshortcuts="Meta+Shift+K"` for ⇧⌘K. Additional available chords work from the
keyboard without adding menu items. The system keeps its shortcuts.
When Find Next owns ⌘G, Grade with `aria-keyshortcuts="Meta+G"` has no key
equivalent. Earlier UIKit, iPhone and web keep the ordinary button and any
supported shortcut.

On Mac, `alternate` is for a second command that Option reveals in the place of the first.
Write it directly after the first command, in the same menu, with the same shortcut plus Alt. Write
`button "Copy Link" -exact-menu="edit" aria-keyshortcuts="Meta+Shift+C" press=copyLink`, then
`button "Copy Clean Link" -exact-menu="edit alternate" aria-keyshortcuts="Meta+Alt+Shift+C" press=copyClean`.
Both shortcuts work with the menu closed. Disabling one command leaves the other available.
If an editor or a standard item takes one shortcut, the menu hides both shortcut labels
to keep one row. The other shortcut still works. Other menu bars list both commands.

On Mac, `only` gives the button's place to its menu item, as in
`button "Increase Text Size" -exact-menu="view only" aria-keyshortcuts="Meta+Plus" press=grow disabled=(size == 36)`.
The window has no button, no gap and no Tab stop for it. The item runs by click and by
shortcut and follows `disabled`, and a Contract test taps the button by its `testId`. To
remove the command, put the button inside `if`. A button that `display="none"` hides
without `only` leaves a disabled item. iOS, Android and the web draw the button
and ignore the word. Linux and Windows refuse it. For a button on the Mac alone, write it
inside `if page.platform == "macos":`.

On Mac, an app with several strings tables lists its languages in System Settings.
At launch the standard menus use the language of the app's text. A later `setLocale`
changes the menus at the next launch. With one table or none, set `lang` in `app.json`.
Languages without titles in `host/macos/src/menu_titles.rs` use English menu titles.

The placement also accepts `icon` beside a menu id or alone, for the menu of the app's
icon (`icon-menu` below). A `status` hint must stand alone (`lower-menu-status`,
LLP 1133.025), and iPad ignores it. On Windows `status` puts the button in the
notification area, and any menu adds it to the window's menu bar, with `app` in File
and `about` in Help (LLP 1271.005 D7, D8). Write `Mod` in the shortcut there, because
Windows keeps `Meta`.
The agent taps the button. On Mac a root
`-exact-menu-remove="show-tab-bar autofill close-all"` removes selected
standard items and their menu equivalents. The fixed ids are `close-all`, `autofill`, `show-tab-bar`, `show-all-tabs`, `enter-full-screen`,
`minimize`, `zoom`, `bring-all-to-front`, `show-previous-tab`, `show-next-tab`,
`move-tab-to-new-window`, `merge-all-windows`, `back` (Go ▸ Back), `forward` (Go ▸ Forward), `develop` (the
Develop menu; its chords stay), `paste-and-match-style`, `find`,
`spelling-and-grammar`, `substitutions`, `transformations`, `app-help` (Help ▸
*App* Help), `actual-size`, `zoom-in`, `zoom-out`, and `status-quit` (the
host's Quit ending a status item's menu, on Windows its Exit).
The whitespace-separated list must be literal; unknown ids and nested use fail
with `lower-menu-remove`, naming the set. Empty removes nothing; duplicates
are harmless. The view’s root is a node, not a conditional. Root replacement and
window switching restore the appropriate menu. App buttons and other standard
items remain. Other hosts ignore removal (LLP 1021 §5.3).
A root `-exact-menu-keys="close-window=none"` keeps File ▸ Close Window with no
chord, so ⌘W reaches the page; declare `-exact-menu-remove="close-all"` with it,
or AppKit's Close All ⌥⌘W shows as a row of its own. `close-window=Meta+Shift+W`
gives it ⇧⌘W. `close-window` is the one id; the chord is one `aria-keyshortcuts`
chord with `Meta` that is not the host's or the system's own (⌘Q, ⌘W, ⌘H, ⌘M,
⌘-comma and the like). Another id, an id named twice, a chord without `Meta`, a
standard chord and nested use fail with `lower-menu-keys`. An app command with
the chord still takes it; without the declaration Close Window has ⌘W (LLP 1021
§5.3.3).

```contract
component App
  state message = ""
  action checkUpdates
    message = "Checking…"
  view
    column -exact-menu-remove="show-tab-bar autofill close-all"
      button "Check for Updates…" -exact-menu="app" press=checkUpdates testId="updates"
      text message
```

## icon-menu: actions in the menu of the app's icon
names: quick action, quick actions, Home Screen quick actions, UIApplicationShortcutItem, shortcutItems, performActionFor, 3D Touch, long press on the app icon, app shortcuts, Dock menu, applicationDockMenu, jump list

`-exact-menu="icon"` lists a button or a link of the page in the menu of the app's icon: a long
press on the Home Screen on iOS and iPadOS, and the menu of the Dock on macOS. `dock` is another
spelling of `icon`. Linux lists the row in the application menu, where an app with collections can
have only buttons. Windows, Android and the web show only the control in the page.

```contract
routes nav
  home "/"
  review "/review"

component App
  state decks = 0
  derive due = 12 - decks
  action follow(url: string)
    nav = go(nav, url)
  action addDeck
    decks = decks + 1
  view
    main navigationKey=`${top(nav).id}` navigate=follow
      if top(nav).name == "home"
        link href="/review" -exact-menu="icon"
          image "symbol:sf/clock"
          text "Review"
          text `${due} due`
        button -exact-menu="icon" press=addDeck
          text "New Deck"
      text `Decks: ${decks}`
```

The first text is the row's title, unless the control has an `aria-label`, and on iOS the second
text is its subtitle and an `image "symbol:sf/…"` its icon. The rows follow the page. iOS shows the
first four, in document order, leaves out a `disabled` control and keeps the rows when the app
ends. The Dock dims a `disabled` one.

On iOS a link opens its `href`, as a URL would. A button runs its `press`. When its page is covered
or the app has to start, the app opens the page first and presses the button once it is there. The
title finds the button again, so put a count that changes in the second text. The press waits for a
button that is not there yet until the app leaves the foreground. `exact check ios` refuses `icon`
in an app with collections. Write `dock` there to list the row on the Mac.

`host.ios.infoPlist` in app.json can list `UIApplicationShortcutItems`, which are there before the
first launch. They come first, and one opens the path in its `UIApplicationShortcutItemUserInfo`
under `url`.

## selection-menu: an app action beside Copy
names: selection menu, edit menu, text selection menu, UIEditMenuInteraction, editMenuForTextIn, keyboard shortcuts bar, inputAssistantItem, Scan Text, capture-text-from-camera

On iOS and macOS, `-exact-menu="selection"` adds a button to the menu that the system shows for
selected text. Write the button directly after its `input` or `textarea`, give the field a literal
`id`, and name it with `aria-controls`. Several actions can follow one field. They come after the
system's commands and Markdown's Format, in document order. The button also stays in the page, where
the keyboard and assistive technology reach it.

`-exact-menu="selection only"` shows the action in that menu alone. The page has no button and no
gap for it, and Tab and VoiceOver do not find one there. VoiceOver reads the action in the menu.
Give the button `aria-keyshortcuts` when a person with a hardware keyboard needs the action often.
Set `disabled` to dim the action in the menu. To leave it out while the selection does not suit it,
write a condition: `display=(last <= 2 ? "flex" : "none")`, with `last` from the field's
`selectionchange`. Its shortcut does nothing then, and the field stays as it is. An `if` around the
button alone is refused. A Contract test taps the button by its `testId`. Without `only`, a button
that `display="none"` hides is not in the menu either.

The menu offers the action while the field has one unbroken selection and no input method is
composing. Choosing it runs `press` if the field still has the same text and selection. The handler
can take the selection as a `TextRange`. A press in the page gives the field's current selection,
which can be empty.

On iOS, put `button "Add reading" aria-controls="word" toolbarPlacement="keyboard" press=add`
directly after the field with `id="word"`. The button stays in the page. On iPad it also appears
beside the typing suggestions while the field has focus and accepts edits. An `action add(r: TextRange)` receives
the selection at the press, including an empty selection at the caret.

For Scan Text on iOS, put `button "Scan Text" commandfor="sentence" command="capture-text-from-camera"`
after a plain `input` or `textarea` with `id="sentence"`. Leave off `press`. The button is disabled
when UIKit cannot scan. Accepted text replaces the selection or goes at the caret through the
field’s usual `input` event. Cancel leaves the draft alone.

A prompt can stay open while the text changes. `commitTextRange` with `replacement=none` answers
`current` while the range still belongs to the same text, and `text-range` lists what ends one. The
app's own annotations can change too, so count those. Here a newer reading or an edit wins over the
prompt:

```contract
component App
  state word = "生と生"
  state reading = ""
  state readings = 0
  state asked: TextRange? = none
  state seen = 0
  state draft = ""
  mutation check as shape RangeResult then save
  action ask(range: TextRange)
    asked = some(range)
    seen = readings
  action submit(value: string)
    draft = value
    match asked
      some(range)
        send check = commitTextRange(range=range, replacement=none)
      none
        draft = ""
  action save
    match check
      some(answer)
        if answer.status == "current" && seen == readings
          reading = draft
          readings = readings + 1
      none
        draft = ""
    asked = none
  view
    column
      input id="word" bind=word aria-label="Word"
      button "Edit Reading" aria-controls="word" -exact-menu="selection only" press=ask
      match asked
        some(range)
          input submit=submit aria-label=`Reading of ${range.start}–${range.end}`
        none
          text reading
```

Other hosts refuse the value with `lower-menu-placement`. A search field, a password field, a
field with `multiple` and a field whose `type` is not a literal take no action. Put an ordinary button beside the field there.

## text-range: replace the text that a late answer belongs to, and learn what a field selected
names: TextRange, commitTextRange, RangeResult, dictation, transcript, stale selection, setSelectionRange then, selection result, same selection, marked text

On the web, iOS and macOS a `TextRange` is a selection that belongs to one text in one field. It has
`start` and `end`, in UTF-16 offsets. Only the host makes one: `selectionchange=act` on a plain
field, or the `press` of a `selection-menu` action, calls `action act(range: TextRange)`.

`commitTextRange(range=saved, replacement=some(text))` replaces the range if it still belongs to the
field's text, as one step of the system's Undo. The answer is a `RangeResult` with a `status` and
the `range` of the inserted text. `replacement=none` changes nothing and only checks the range.

To include the surrounding word, give both `start=` and `end=` in UTF-16 units from the start of
the field. For the last 日 in `今日と今日`, `commitTextRange(range=saved, start=3, end=5, replacement=some("きょう"))`
checks the saved selection at `[4, 5)` and gives `今日ときょう`. A check alone returns the wider range.

```contract
component App
  state note = ""
  state saved: TextRange? = none
  state kept = ""
  mutation result as shape RangeResult then finish
  action remember(range: TextRange)
    saved = some(range)
  action insert(transcript: string)
    kept = transcript
    match saved
      some(range)
        send result = commitTextRange(range=range, replacement=some(transcript))
      none
        note = note + transcript
  action finish
    if result?.status == some("applied")
      kept = ""
  view
    column
      textarea id="note" bind=note selectionchange=remember aria-label="Note"
      button "Insert" press=insert("Buy milk")
      text kept
```

- `applied`: the text is in the field. `current`: a check found the range unchanged.
- `stale`: the range has ended, and nothing changed. `composing`: an input method has marked text in
  the field. `readonly`: the field refuses the edit. `invalid`: the range misses part of the saved selection or an offset
  is fractional, outside the text or inside a surrogate pair.
- A range ends with any edit, also one that puts the same text back, with a composition, Undo, a
  write by the app that changes the text, and when the field is removed. Losing the focus, moving
  the selection and changing other state leave it valid.
- Two records with the same text look alike to the field. Give each record a field of its own, so
  that the other record ends the range: `for card in [current] key=card.id`, with the field in it.
- A password field gives no range. Other hosts refuse the type with `lower-text-range`.

`selectionchange` runs only when a selection changes. On the web, iOS, macOS and Linux, `then=` on
`setSelectionRange` runs an action once for each call, also when the field already had the range.
The action takes the values you pass, then `outcome: string, start: number, end: number`.

```contract
component App
  state draft = "A猫B"
  state request = 0
  state ready = false
  action selected(ticket: number, outcome: string, start: number, end: number)
    if ticket == request
      ready = outcome == "selected" && start == 1 && end == 2
  action selectWord
    let next = request + 1
    request = next
    ready = false
    focus("draft")
    setSelectionRange("draft", 1, 2, then=selected(next))
  view
    column
      textarea id="draft" bind=draft aria-label="Draft"
      button "Select word" press=selectWord
      button "Next" disabled=!ready
```

- `selected`: the field has the range from `start` to `end`, in UTF-16 offsets. An offset past the
  text moves to its end, so compare them with the ones you asked for.
- `composing`: an input method has marked text, and that text stays. Ask again in `compositionend`.
- `unavailable`: the field is missing, hidden, disabled or behind a dialog, has no focus on iOS, or
  its text or selection changed first. The offsets of a refusal are -1.
- On the web, an action cannot name itself with `then=`.

## ::placeholder: a text field's placeholder colour
names: placeholder, placeholder-color, -exact-placeholder-color, placeholderTextColor, ::before, ::after

CSS's `::placeholder { color }` is a block: `::placeholder` on its own line under an `input` or a
`textarea` (before its children; there a value may compute) or in a `style`, then `color=…`
indented beneath it. It admits `color` alone, with its own alpha; the field's own block wins over its
class's; without one each platform keeps its own placeholder colour (UIKit's, AppKit's, the
browser's).

```contract
style Field
  ::placeholder
    color="#6b7280"

component App
  state dark = false
  view
    column
      input placeholder="Search" aria-label="Search" class=Field
      textarea placeholder="Notes" aria-label="Notes"
        ::placeholder
          color=(dark ? "#9ca3af" : "#6b7280")
```

- Another property in the block (`font-style`, `opacity`) is refused; so is the block on any other
  element, which has no placeholder.
- `::before` and `::after` are refused: Contract has no generated box. Write what they would show as
  a child (a `text`, an `image`).

## glass: Liquid Glass, a material or a blur behind a box
names: Liquid Glass, liquid-glass, liquidGlass, material, materials, vibrancy, blur, frosted, UIVisualEffectView, UIGlassEffect, BlurView, GlassView, tintColor, glass tint, tinted glass, isInteractive, UIBlurEffect, dark blur, blur tint, blur intensity, intensity, progressive blur, variable blur, fading blur

Bars, tab bars, sheets and menus are the platform's, glass included: leave them unsaid. A
surface of your own takes `backgroundMaterial`: `"glass"` or `"glass-clear"` is
`UIGlassEffect` on iOS 26 and `NSGlassEffectView` on macOS 26; `"ultra-thin"`, `"thin"`,
`"material"`, `"thick"` and `"chrome"` (each with `-light` and `-dark`) are UIKit's materials,
`"dark"`, `"light"`, `"extra-light"`, `"regular"` and `"prominent"` its plain blurs (`UIBlurEffect`
`.dark` and so on: no material's grey wash, as 's `tint="dark"`), and `"sidebar"`,
`"menu"`, `"popover"`, `"hud-window"` the Mac's. On macOS, `"sidebar"` blends with the
content behind the window. Put the material on the box around a text, image, canvas or video so its content paints above the material.
The web and Linux draw a blur that approximates each. A glass button is `buttonStyle="glass"` or
`"prominent-glass"`, and `glassGroup=<points>` on a box merges the glass inside it as
`GlassEffectContainer` does. On iOS a glass a tap adds to a group grows out of the
nearest glass within that spacing, and one it removes is drawn back into it.

```contract
component App
  view
    column height="100%" background-color="-exact-system-teal"
      row backgroundMaterial="glass" border-radius=24 margin=16 padding=12 gap=8
        button buttonStyle="glass" aria-label="Play" testId="play"
          image "symbol:play"
        text "Now playing"
```

- CSS's `backdrop-filter="blur(12px) saturate(1.8)"` blurs what is behind on the web, macOS
  and Linux; iOS draws a fixed light material for it, so a surface meant for iPhone says
  `backgroundMaterial`, which wins when both are written.
- `filter="blur(8px)"` blurs what the element itself draws. For a photo, put it on the `image`:
  the web, iOS and Android draw it there. Android takes `filter` nowhere else, and there it takes
  one `blur()` of at most 64px.
- A material's strength is the platform's: UIKit's blurs take no radius or intensity, so there
  is no "dark at 40%" ('s `intensity` holds a paused animation part way). To darken
  the blurred result, put the content in one child that fills the box and paints the colour,
  as each host draws a material under the box's children:
  `column backgroundMaterial="dark" border-radius=16` holding
  `column flex=1 border-radius=16 padding=12 background-color="rgba(14,16,21,0.5)"`. The
  box's own `background-color` is no way to do it, as each host differs: iOS paints it under
  the blur, so it colours what is blurred; the Mac's material covers it; the web and Linux
  paint it in place of the material's tint.
- `backgroundMaterial="progressive-blur"` blurs what is behind the box most at its top edge and
  not at all at its bottom, with no tint: a header that floats over a scrolling list.
  `progressiveBlurRadius` is the blur at the top, a length as in `blur(16px)`, from 0 (none) to
  100, and 16 when unset. iOS, Android 12 and later, and the web draw it; macOS and Linux refuse it, so choose a
  uniform material there. System glass behind the box shows through it as a flat tint on iOS.
  On the web the radius is a number or a choice between numbers, and the material goes on a box
  around a control or image, not on the element itself. iOS and the web refuse it on a box that
  scrolls: put it on a box around that one or over it.
- A navigation bar's buttons share one glass capsule on iOS 26; `buttonStyle="glass"` on
  each gives it a capsule of its own (`contract vocab bar-buttons`).
- `-exact-glass-tint="rgba(10,12,16,0.55)"` tints the glass itself (`UIGlassEffect.tintColor`);
  a `background-color` is painted behind it. Glass reacts to a finger on a box with a `press`;
  `glassInteractive=false` keeps it still, `true` makes it react without one.

## bar-buttons: the navigation bar's buttons, grouped or each in its own capsule
names: bar button, bar-button, barbuttons, UIBarButtonItem, sharesBackground, headerRight, headerLeft, toolbarItem, ToolbarItem, ToolbarItemGroup

The buttons of a route's `header` are its bar's items: those before the heading lead, those
after it trail. iOS 26 puts adjacent ungrouped buttons on one shared glass capsule.
`buttonStyle="glass"` on a bar button gives it a capsule of its own (`sharesBackground =
false`), and a `row role="group"` around some keeps those on one capsule, set apart from the
next group. Leave their size, colour and padding unsaid. A button whose face is drawn as
written (a status dot beside its label, or a label in a `font-family` of yours) keeps its
left and right padding as room inside its capsule.

On iOS 27.1 or later, give a header or bottom toolbar button `-exact-bar-axis="horizontal-only"` to hide it when no horizontal bar is available, or `"vertical-preferred"` to favor the side bar. `"automatic"` restores the default.

```contract
routes nav
  home "/"

component App
  state n = 0
  action add
    n = n + 1
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          header
            text "Patterns" role="heading" aria-level=1
            button popovertarget="sort-menu" buttonStyle="glass" aria-label="Sort" testId="sort"
              image "symbol:sf/arrow.up.arrow.down"
            button press=add buttonStyle="glass" aria-label="New" testId="new"
              image "symbol:add"
          column id="sort-menu" popover="auto" role="menu"
            button press=add popovertarget="sort-menu" popovertargetaction="hide"
              text "Date Added"
          text `${n}` testId="n"
```

- A `popovertarget` button is the bar item's pull-down menu (`contract vocab menu`). Write the
  menu beside the header; one written in it is still its button's menu, never more bar buttons.

More: docs/site/pages/navigation.md

## haptics: a tap the hand feels
names: haptic, vibrate, vibration, Haptics, impactAsync, selectionAsync, notificationAsync, UIImpactFeedbackGenerator, UISelectionFeedbackGenerator, UINotificationFeedbackGenerator, sensoryFeedback,

On the web, `-exact-press-haptic` requests vibration when the primary pointer goes down
on a control. Use `"selection"`, `"impact-light"`, `"impact-medium"`, `"impact-heavy"`,
`"impact-soft"` or `"impact-rigid"`. The browser decides whether to vibrate. The button
runs its action on release.

```contract
component App:
  state n = 0
  action add:
    n = n + 1
  view:
    button press=add -exact-press-haptic="impact-light" testId="add":
      text `${n}`
```

On the web, iOS, macOS and Android, call `haptic(kind)` to request feedback after the action commits.
An action can also report an outcome with `"success"`, `"warning"` or `"error"`.
Use `exact check web`, `exact check ios` or `exact check android` to check the app for its host.

## status-bar: the phone's status bar icons, and hiding the system bars
names: status bar, statusbar, setStatusBarStyle, UIStatusBarStyle, preferredStatusBarStyle, system-bars-hidden, statusBarHidden, prefersStatusBarHidden, prefersHomeIndicatorAutoHidden, autoHideHomeIndicator, immersive

`status-bar-style="light-content"` requests light text on a dark surface.
Use `"dark-content"` on a light surface or `"auto"` to follow the local
colour scheme. Bind the value to state to change it with a header.

On Android 11 and later, the last styled box painted at the status bar
wins. On a page inside the safe area, the first row of content decides.
The icons keep their contrast during predictive Back. Navigation icons
follow the system theme, as do both bars on Android 10.

On iOS, the top page controls the icons. A fullscreen presentation
takes over from the stack. A medium sheet leaves the presenter in
control. Two more options apply only on iOS (LLP 1105).
`status-bar-animation="fade"` fades a change. `system-bars-hidden=true`
requests status bar hiding and home indicator auto-hiding. A descendant’s
`false` requests visibility.


## toast: a message that shows for a moment
names: Toast, snackbar, Snackbar, burnt

No host has a toast control, iOS included. A brief message is an overlay: a root child after
the page (after the `tablist` in a tab app) shown while state holds the message, and a
`task … when` that clears it with `after(ms, action)`.

```contract
component App
  state toast = ""
  action save
    toast = "Saved"
  action hide
    toast = ""
  task dismiss when toast != "" key=toast
    after(2000, hide)
  view
    column height="100%"
      button press=save testId="save"
        text "Save"
      if toast != ""
        box position="absolute" bottom=32 left=16 right=16 padding=12 border-radius=12
          backgroundMaterial="thin" box-shadow="0 4px 16px rgba(0, 0, 0, 0.2)" pointer-events="none"
          aria-live="polite" testId="toast"
          text toast text-align="center"
```

- A material takes the colour of what is behind it, so over a page of its own colour (a thin
  material on a white page) only its shadow sets it apart; the shadow reads in both schemes.

- In a tab app it stands above the tab bar: `bottom="calc(6rem + env(safe-area-inset-bottom))"`
  clears the bar on every host at every text size (the web's bar is 3.5rem tall and grows
  with the text; iOS 26's floating bar ends about 84 points above the screen's bottom).
- `pointer-events="none"` lets taps through to what it lies over while it shows. verify
  takes such an announcement (out of flow, `aria-live`, letting taps through) as lying over
  the page by design, so a test may end while it shows.
- The action the task runs clears the message whatever it reads: a gated task is armed at
  commits, not by the clock.

## titlebar: a row beside the Mac's traffic lights
names: titlebar-area, titlebar-area-x, titlebar-area-y, titlebar-area-width, titlebar-area-height, title-bar, traffic-lights, trafficLightPosition, window-controls-overlay, hiddenInset, drag-window, drag-region, isMovableByWindowBackground, windowBackgroundDragBehavior

Window Controls Overlay's `env(titlebar-area-x|y|width|height)` is the part of the title
bar the page may draw in, beside the window's controls. On the Mac, under
`viewport-fit="cover"`, it is AppKit's title bar less the traffic lights: in a 900-point
window `78 0 822×32` with a left-to-right title bar, `0 0 822×32` with a right-to-left one.
It is all zero in full screen and while the session's toolbar fills the title bar.
Once navigation history retains a toolbar, it stays (LLP 1115.000, retention as built).
In a single-location app, a root header can bring a toolbar before history retains
one; it goes away when that header hides or its route says `navigationBar="none"`.
With no stack, or before any route has shown a bar while all mounted routes say
`navigationBar="none"`, navigation brings no toolbar. An authored toolbar or sidebar
can still supply one.
Elsewhere the area is undefined: in a browser tab, on iOS, Linux and Windows, and on a
Mac window that does not cover its title bar. Give each a fallback.
`"display_override": ["window-controls-overlay"]` in `app.json` gives a Mac window the
platform's tall title row (an empty unified toolbar, about 52 points) while it shows no
toolbar of its own, whatever `viewport-fit` says, and the area is that row beside the
traffic lights; `exactViewport().displayMode` is then `window-controls-overlay`.

```contract
component App
  view
    main viewport-fit="cover" display="flex" flex-direction="column" width="100%" height="100%"
      row margin-left="env(titlebar-area-x, 0px)" width="env(titlebar-area-width, 100%)" height="env(titlebar-area-height, 0px)" align-items="center"
        text "Drafts" role="heading" aria-level=1
      scroll flex=1 min-height=0 padding=16
        text "Body"
```

- Nothing moves the traffic lights or sets the row's height: the title bar is AppKit's.
- `app-region="drag"` on a box below the title bar moves the Mac window by the box's empty
  space. Its controls and selectable text keep their own drag.
- More: docs/site/pages/contract-grammar.md (lengths).

## showFile: show a file in the viewer of the platform
names: show-file, open-file, openFile, preview-file, previewFile, view-file, open-pdf, pdf, pdf-viewer, quicklook, quick-look, QLPreviewController, ACTION_VIEW, file-viewer

`showFile("app:/data/plan.pdf", title="Plan.pdf")` shows one file of the app over the page,
on iOS, macOS, Android, Windows and the web. The viewer gets a copy, and the app hears nothing when it closes.
`title=` is optional.

```contract
component App
  action open
    showFile("app:/data/plan.pdf", title="Plan.pdf")
  view
    button "Open the plan" press=open
```

On Android, add `"fs.read app:/data"` to `grants` in `app.json`. The file can have up to 16 MiB
and opens in the app that the person has for its type.

On the web, enable `app-sources` and export `shareFiles(paths)` from `app.ts`, which returns a
`File` for each path. A PDF, plain text, a picture, audio or video opens in a new tab. HTML, SVG,
XML and other types are saved as a download.

On macOS, add the same grant. Quick Look passes arrows to the focused control. Call `showFile`
again with the new selection to update the same window. Space and Escape close it.

On iOS, the same grant lets Quick Look show a private copy over the page or sheet.
Use a standalone Apple app without a Rust world or surface. Windows needs a press
and a granted file under `app:/data/`. It can open PDF, plain text, raster pictures,
audio and video. The limit on iOS and Windows is 16 MiB.

## share: share text, a link, a file or a picture of an element
names: share-sheet, sharesheet, UIActivityViewController, NSSharingServicePicker, navigator.share, Share.share, Sharing.shareAsync, shareAsync, share-card, share-image, share-png

`share(title=, text=, html=, url=, files=, preview=)` opens the system share sheet. Pass
`text=` for a message or `url=` for a link. On iOS, macOS and Android, each
`"#id"` in `files=` shares a picture of that element as it appears on
screen. iOS and macOS can also draw a column that only arranges its
children. The web rejects a picture outside
`if page.canSharePictures`, where `page` is an `exactPage()` resource.
On the web, `files=` takes the `app:/` paths of files that the app holds:
enable `app-sources` in `app.json` and export `shareFiles(paths)` from
`app.ts`, which returns a `File` for each path. Its `name` is what the
receiver sees. Share files only where `page.canShareFiles` is true.
`html=` beside `text=` is a formatted version of the same text, for
receivers such as Mail and Notes. The web and Android share `text=` only.
On iOS and macOS, `preview="#id"` shows another element of the screen in the
share sheet, such as the chart of a tall report. The receiver gets only what the
other arguments name. The web and Android refuse it: put that call inside
`if page.platform == "ios"` or `"macos"`.

```contract
component App:
  action shareCard:
    share(title="Sample", files=["#card"])
  action shareLink:
    share(url="https://example.com/sample")
  view:
    column padding=16 gap=12:
      column id="card" padding=16 background-color="-exact-secondary-grouped-background":
        text "Sample"
      button "Share Card" press=shareCard
      button "Share Link" press=shareLink
```

In a standalone iOS or macOS app, use a `template` to share a report
without displaying it. Put the report component inside the template and style
the component itself.

```contract
component Results:
  state count = 12
  action send:
    share(title="Today", files=["#report"])
  view:
    column width=240:
      template id="report" width=360 scale=2:
        Report(count=count)
      button "Share" press=send

component Report(count: number):
  view:
    column background-color="white":
      text `${count} completed` height=30 color="black"
      view height=970 background-color="blue"
      text "Last row" height=30 background-color="red" color="black"
```

The report follows the current data and takes its height from its children.
It stays out of the window and the accessibility tree and takes no space
in a scroller. You can share it even when a parent is hidden.

Give the template a literal ID and width in points (1 to 8192).
Set `scale` to 1 (the default), 2 or 3 pixels per point. Here the picture
is 720 × 2060 pixels. The width times the scale must fit in 16,384 pixels.
The share fails if the report is empty, an image is still loading, or the
picture exceeds 16,384 pixels in height or 16,777,216 pixels in total.
Use `preview="#report"` to show the report while sharing text or a link.

On iOS 17 and later the report inherits the app’s appearance and text
size. On iOS 16, use explicit colours and font sizes if they must match
the screen.

On macOS the report uses the window’s appearance. Use the default AppKit
renderer. Build from source without a collection. On iOS, also leave out
Canvas and world. To introduce a template in an update, first ship a
binary that includes one. In a view shared with other platforms, guard
the template and its share action with
`if page.platform == "ios" || page.platform == "macos":`. On Android,
share a visible element instead.

With `mutation outcome as shape string`, use `send outcome = share(url=link)` to
learn how the share ended. iOS and macOS give `"completed"` or `"cancelled"`.
The web gives `"handoff"` or `"cancelled"`. A refusal or error sets `failed(outcome)`.
Omit `preview=` when using `send`. Android, Linux and Windows refuse this form.

A browser can lack a share sheet. Show the button where the `canShare` field
of `exactPage()` is true, and a `copyText` button elsewhere. When a host
refuses a share, nothing opens and its log says why. Closing the sheet is
not an error.

In standalone iOS and macOS apps, `share(files=["app:/data/words.csv"])` sends a copy named
`words.csv`. Grant `fs.read app:/data/words.csv` in app.json and write the file
before sharing. You can share up to 20 regular files under `app:/data/`,
`app:/cache/` or `app:/tmp/`, up to 16 MiB in all. A missing or ungranted file
keeps the sheet closed. Android shares pictures only in `files=`. Use
`if page.canShareFiles` to offer text elsewhere.

## use: an app in several `.contract` files
names: import, imports, export, exports, require, include, multiple files, several files, split, by platform, platform-specific file

A file's names are its own declarations and those its `use` lines list: `use A, B as C from
"./file.contract"`. Any component, shape, `fn`, style, keyframes or timeline can be named;
there is no `export`, and nothing comes along unnamed: a name `parts.contract` itself uses is
this file's only once its own `use` line names it. `app.contract` stays the root, its first
component the app. A name another file declares is unknown here until a `use` line names it;
`contract fmt --uses app.contract` writes every file's missing `use` lines.

```text
// parts.contract
component Tag
  props
    label: string
  view
    text label padding="2px 8px"

// app.contract
use Tag from "./parts.contract"

component App
  view
    Tag(label="New")
```

`use Sections from "./sections.contract" by platform` lets one target load its own file: a
build for iOS reads `sections.ios.contract` when it exists beside the named file, and
`sections.contract` when it does not. The suffix is `ios`, `macos`, `tvos`, `android`, `web`,
`linux` or `windows`; a check without a target reads the named file. Only the chosen file's own
`use` lines load, so another target needs no stub for a `local/` package it does not use. List a
package that one platform's file uses in `packages` as usual: the other targets accept it and link
nothing for it. The named file must exist. Both files declare each name of the line. A component keeps its props,
callbacks and slot, and may add a prop that has a default. A style keeps its parameters, a `fn`
its parameters and result, a type its fields and an enum its values; a style's rows, a `fn`'s
body and the content of `data` can differ. Put the types and functions that both files need in a
third file that both `use`.

More: docs/site/pages/contract-grammar.md (`use`, its paths and packages)

## members: a component's members written in another file
names: members file

`members "./typing.contract"` in a component's body stands for the block that file declares
under `members App`, as if written at that line: `state`, `derive`, `resource`, `mutation`,
`action`, `task` and `sequence`. The once-only sections (`props`, `view`) stay in the
component. Beside its block, the file may declare shapes, `fn`s and components: its block
calls them as they are, and another file, the root among them, names them on a `use` line.

```text
// app.contract
use TypingRow from "./typing.contract"

component App
  members "./typing.contract"
  view
    column
      input value=typing input=typed aria-label="Message"
      TypingRow(who=typing)

// typing.contract
members App
  state typing = ""
  action typed(v: string)
    typing = v

component TypingRow
  props
    who: string
  view
    text who
```

More: docs/site/pages/contract-grammar.md (members files)

## camera: the live camera, and reading a QR code or barcode
names: qr, qr code, qr-code, qrcode, barcode, barcodes, scan, scanner, webcam, take a picture, getUserMedia, media.camera

Contract has no camera tag. A camera is a view of a package.

- For a live picture on iOS, macOS, Android and the web, run `exact module install camera`. It adds
  `requestCamera()` and the view `camera-preview` as `local/camera`.
  Its `shutter` command holds a picture in the view for review. `retake` discards it
  and resumes the preview. On Android, approve `android.permission.CAMERA` in
  `android.permissions`.
- To show the camera and take a photo on iOS, Android or the web, list `@exact/media` in
  `packages` and write `use Viewfinder as camera-view, takePhoto from "@exact/media"`.
  Set `facingMode="user"` for the front camera.
- To read a QR code or barcode from the live picture on iOS, Android and the web, list
  `@exact/barcode-scanner` in `packages` and import its view `barcode-scanner`. `facing="user"`
  scans with the front camera.
- To read one on macOS and Linux too, copy `modules/camera` from
  `apps/stocktake`. It works on iOS, macOS, Android, the web and Linux, and also needs the
  libraries that the README there names.
- To read codes from the bytes of a picture on iOS and macOS, run
  `exact module install scanner` and call `readBarcodes(image=)`.
- To show a QR code, copy `modules/labels` from `apps/stocktake`.

List the grant `media.camera` in `app.json`, and a sentence for `NSCameraUsageDescription`
under `apple.permissions`. On Android, also list `android.permission.CAMERA`.

```text
use { requestCamera, camera-box } from "local/camera"

component App
  state live = false
  state code = ""
  mutation allowed as shape bool then opened
  action scan
    send allowed = requestCamera()
  action opened
    live = allowed ?? false
  action scanned(value: string)
    code = value
    live = false
  action unavailable(reason: string)
    live = false
  view
    column
      button "Scan" press=scan
      if live
        camera-box width="100%" height=300 scanned=scanned unavailable=unavailable presentationFailed=unavailable
      text code
```

More: docs/examples/stocktake, modules/AUTHORING.md (Install a device module)

## svg: a vector drawing (an icon, a chart, a QR code)
names: Svg, vector, SvgXml, Path, Circle, Rect, drawing

An `svg` is SVG's, children and attributes by SVG's names: `viewBox`, `path d=…`, `rect`,
`circle`, `line`, `polyline`, `polygon`, `g transform=…`, `fill`, `stroke`, `stroke-width`,
`stroke-linecap`. Any attribute may be computed (a path's `d` from a `fn`, a `fill` from
state or a theme token), and keyframes animate its geometry. On the web, `if` and `for` work
anywhere in it. iOS and macOS also draw a `for`, but not in a `clipPath`, `mask` or gradient.
Android, Linux and Windows refuse a `for`. Each host but the web takes one `if` on state,
directly in the `svg` and beside plain shapes only, as below.

```contract
component App
  state on = false
  action flip
    on = !on
  view
    button press=flip aria-label=(on ? "Pause" : "Play") testId="play"
      svg width=24 height=24 viewBox="0 0 24 24"
        if on
          rect x=6 y=5 width=4 height=14 rx=1 fill="currentColor"
          rect x=14 y=5 width=4 height=14 rx=1 fill="currentColor"
        else
          path d="M8 5v14l11-7z" fill="currentColor"
```

- In place of another `if`, keep the shape and hide it with a value: `fill=(on ? "red" : "none")`,
  or `r=(on ? 10 : 0)`. In place of a `for`, draw the list on Android, Linux and Windows as one
  `path` whose `d` a `fn` computes.
- An icon the platform has is `image "symbol:<role>"`, drawn from each host's own set; a one-colour
  SVG file is an `app.forma` icon (`contract vocab symbols`), and an `.svg` asset is an
  `image` source too.
- A `foreignObject` draws on the web only; on every host, place a box over the `svg`.

More: apps/svg-gallery/app.contract (each element and attribute, drawn alike on every host but `foreignObject`)

## env: a setting app.ts reads, from the build or from a launch (import.meta.env)
names: import.meta.env, process.env, .env, .env.local, dotenv, environment variable, launchEnvironment, SIMCTL_CHILD, API_BASE_URL

`env()` in a length is CSS's: the concept `safe-area`. A setting is a name in app.json's `env`
read in a top-level `const` of app.ts: `const API = import.meta.env.API_BASE_URL ??
'http://127.0.0.1:8080'`. Its value is the build's, inlined into the module: the environment,
then `.env.local`, then `.env` beside app.json, then the default. Every value is public.

`{ "name": "API_BASE_URL", "launch": true }` in `env` lets a launch replace it (a test, a
benchmark, a debugger): the same read takes a non-empty value from the launched process's
environment on Apple, Linux and Windows, and the build's on Android and the web. It is fixed
for the launch.

- iOS simulator: `SIMCTL_CHILD_API_BASE_URL=http://127.0.0.1:9000 xcrun simctl launch <udid> <bundle-id>`
- XCUITest: `app.launchEnvironment["API_BASE_URL"] = "…"` before `app.launch()`
- A phone: `xcrun devicectl device process launch --environment-variables '{"API_BASE_URL": "…"}' --device <id> <bundle-id>`
- macOS, Linux, Windows: the process's environment (`API_BASE_URL=… ./app`)
- Grants are fixed at build, so a grant over a marked name is refused: grant what a launch may
  name (`net.fetch https:`, `net.fetch http:`, or each origin). A `fetch` to its origin outside
  them is refused naming the setting.
- A native module is not the way to read one: this read holds the value before the module's
  first request.


## safe-area: the notch, the status bar and the home indicator
names: env(), safe-area-inset, safe-area-inset-top, safe-area-inset-bottom, safe-area-inset-left, safe-area-inset-right, SafeAreaView, useSafeAreaInsets, safeAreaInsets, notch, home indicator, home-indicator, --exact-safe-area-inset-top, --exact-safe-area-inset-bottom, --exact-safe-area-inset-left, --exact-safe-area-inset-right, bar height, navigation bar height, headerHeight, useHeaderHeight, -exact-safe-area, ignoresSafeArea, contentInsetAdjustmentBehavior

Inside a route, leave it unsaid: the host keeps the route's content clear of the status bar
and its bars (UIKit's inset on the route's scroller, else the route's padding), and a
scroller's end clear of the home indicator, as a hand-built screen is. `env()` is CSS's, in
any length (`padding-bottom="calc(env(safe-area-inset-bottom) + 16px)"`). On a native host
under the default `viewport-fit="auto"` it is 0, so `env()` padding inside a route adds
nothing; under the root's `viewport-fit="cover"` it is the device's insets, and a route's
content goes under the bar unless its column pads `var(--exact-safe-area-inset-top)`, as
`env()` leaves out the navigation bar. On the web it is the browser's. `env(-exact-layout-margins-inset-left)` is UIKit's layout margin.

`var(--exact-safe-area-inset-top)` (and `-right`, `-bottom`, `-left`) is the safe area where
the box is (LLP 1123 D9): inside a route, a tab or a sheet its own, the status bar, the bars
and a large title included, as UIKit's `safeAreaInsets` and `useHeaderHeight` give it; outside every route the screen's, even where `env()` is 0. A
background under the navigation bar is `margin-top="calc(-1 * var(--exact-safe-area-inset-top))"
padding-top="var(--exact-safe-area-inset-top)"` on a box at the route's top. A route's
clearance adds to its own padding unless that padding reads the inset (then the larger
counts), and `-exact-safe-area="top"` (or `none`, or other edges) on the route turns it off,
as `ignoresSafeArea`: a scroller at the route's top then starts under the bar, and
its first box pads `var(--exact-safe-area-inset-top)` itself. Names starting with `--exact-` are reserved for the host.

- A scroller's last row sits its `padding-bottom` above UIKit's inset: subtract the inset
  from the original's gap rather than adding `env(safe-area-inset-bottom)`.

See https://exact.expo.dev/docs/reference/pitfalls/layout#a-safe-area-inset-is-zero-inside-a-route
and https://exact.expo.dev/docs/learn/styles#safe-areas-and-layout-regions

## var: read an element's custom property or a design token
names: var(), custom-property, custom-properties, tokens.css

Write `--slider-progress=progress` on a built-in element that takes styles. On every host,
`var(--slider-progress)` reads the nearest declaration on the element itself or an ancestor.
A slot's content sees the declarations around the slot. The web also publishes the
property to stylesheets and the DOM. Put it on `svg`
itself for SVG content. On an app-owned native view, `--accent` is a module prop.
Use lowercase letters, digits and hyphens after `--`. Exact reserves `--exact-*`,
`--x-*`, `--route-width`, `--sheet-width`,
`--sheet-height`, `--sheet-side`, `--sheet-end` and `--sheet-clear`. CSS functions and
blocks can nest up to 64 levels. A string can supply units such as `"42%"`. Numbers
have no unit. Both can be optional, and `none` or `""` removes the declaration.
Choose the value on the element, outside style, media and state blocks.
For example, the grid line below is one pixel wide during a drag.

```contract
component App
  state dragging = true
  view
    box --image-cropper-dragging=`${dragging ? 1 : 0}px`
      box position="absolute" top=0 bottom=0 width="var(--image-cropper-dragging)"
```

A declaration reads names where it is written. To refer to another property,
write the reference in a string literal, as in `--fill="var(--slider-progress)"` or
`--fill="calc(var(--slider-progress) + 1px)"`. Exact refuses cycles, and a reference inside
a computed value such as `? :` when a style row reads the property.

Read an element property in the style row itself, or pass `"var(--slider-progress)"` as a
component argument or prop default: the row that uses the prop reads it. A `derive`, state,
function, `let` or `for` has no element to read it from, so Exact refuses a row that gets the
reference from one. Text that no style row uses is left as written.

When a declaration yields `none` or `""`, lookup continues
outward, then tries a design token, then the fallback in
`var(--slider-progress, 0%)`. With no value left the row clears. A name declared only
in another branch needs a fallback or a token. Exact refuses a name that the app
never declares, even with a fallback, to catch misspellings.

A design token comes from `app.forma` or a root `theme`. A token alone compiles
as its bare name does. Exact warns about its unused fallback (`forma-var-fallback`).

```contract
theme
  ink = "light-dark(#1d1d1f, #f5f5f7)"
  card = "light-dark(#f2f2f7, #1c1c1e)"

component App
  view
    column background-color="var(--card)" padding=16 gap=8
      text "Tonight" color="var(--ink)"
      text "3 patterns" color="ink"
```

- `contract forma import css tokens.css` writes `:root` custom properties into `app.forma`
  between `// forma:import tokens.css` and `// forma:end`. A `prefers-color-scheme: dark`
  override makes a `light-dark()` pair. Import again to replace that block. If the importer
  refuses a scope such as `.dark` or `[data-theme]`, or a value built around a `var()`,
  it names the offending property and writes nothing.
- A token of another kind (`color="var(--space)"` for a length) is refused as its name is.
- JavaScript's `var`, a name inside an action, is `let` (`contract vocab let`).

More: `contract vocab forma theme`

## media: a layout by width, where CSS has `@media`
names: @media, responsive, media-query, media-queries, breakpoint, breakpoints, matchMedia, container-query

A `style` or an element takes `@media (min-width: 640px):` and `@media (max-width: 480px):` with
the rows for that window width, bounds included. An element's own attributes win over its style's
`@media` rows. Many layouts need none, as in CSS: a grid of
`repeat(auto-fill, minmax(min(100%, 12rem), 1fr))` columns, or flex items that wrap at a basis
(`flex-wrap="wrap"` and `flex="1 1 280px"`), fit as many columns as the width holds. To show
other elements by width, read the viewport and branch: `viewport.width >= 640` is
`@media (width >= 640px)`. A rendered page that compares it carries the comparison as a media query,
so a page waiting for the reader wakes where the width differs.

```contract
type Viewport = {
  width: number,
}

style Page
  gap=16 padding=16
  @media (max-width: 480px)
    padding=8

component App
  resource viewport = exactViewport() as shape Viewport
  view
    column class=Page
      column display="grid" grid-template-columns="repeat(auto-fill, minmax(min(100%, 12rem), 1fr))" gap=12
        for n in ["Bulbasaur", "Ivysaur", "Venusaur"] key=n
          text n testId=`card-${n}`
      if viewport.width >= 640
        text "Side by side" testId="wide"
      else
        text "Stacked" testId="narrow"
```

More: `contract vocab responsive-columns`

## css: CSS without a stylesheet (a class, a global style, tokens.css)
names: stylesheet, style-sheet, global-css, global-styles, app.css, index.css

There is no stylesheet and no selector: each CSS property is an attribute of the element it
styles, by CSS's name and value (`padding=16`, `font-family="Georgia, serif"`). Properties CSS
inherits are inherited, so `font-family` and `color` on the root reach every text below it. A
`style Name` block at file scope is a class that an element takes with `class=Name`; its own
attributes win over the class's. A stylesheet's custom properties become the app's design:
`contract forma import css tokens.css`, then `var(--name)` names one (`contract vocab var`).

```contract
style Card
  border-radius=12 padding=16 gap=8

component App
  view
    column font-family="Georgia, serif" gap=12 padding=16
      column class=Card testId="card"
        text "Bulbasaur"
      column class=Card padding=8 testId="tight"
        text "Ivysaur"
```

More: `contract vocab web-look`

## cache: keeping an API's answers (HTTP caching, memoizing)
names: caching, http-cache, cache-control, max-age, memoize, memoization

A data source's `fetch` keeps each answer as long as its HTTP headers allow (`Cache-Control:
max-age` or `s-maxage`, `stale-while-revalidate`), as a browser's HTTP cache does: in the
browser by the browser, and in `serve`'s renders by one cache every request shares, so a page made
only of answers still fresh is served again without rendering. Write no cache of your own: a data
module has no clock or timer to expire one, and on the server each render runs it afresh, so its
module state lasts one render. An API that sends no `Cache-Control` is asked every time; to cache
its answers, have it say how long they keep.

More: `contract vocab rest-backend`

## rtl: an app in Arabic, Hebrew, Persian or Urdu (right to left)
names: right-to-left, RTL, dir, bidi, I18nManager, isRTL, forceRTL, writing-direction, layout-direction

An app's direction comes from the strings table it shows (LLP 1060): with `strings/ur.json`
shown, the web's document is `lang="ur" dir="rtl"`, and a native host lays out and reads aloud
right to left, so rows and alignment mirror with no `direction` written. The table shown is the
one for the person's language, else the base. The base is `en` unless app.json names another,
so an app only in Urdu says:

```json
{ "strings": { "base": "ur" } }
```

`strings/ur.json` then holds every key a `t("key")` reads, as `{"title": "سلام"}`. Without
that line, a build with no `strings/en.json` is refused (`strings-base-missing`). On the web the
agent's `state` shows the page's as `language {"lang":"ur","dir":"rtl"}`.

`direction="rtl"` is CSS's, for one box: it mirrors that box's content and leaves the page's
`lang` and `dir` alone. Use it for a run that reads against the page, as `direction="ltr"` on a
phone number in Arabic text.

More: docs/site/pages/contract.md (`t`, `setLocale`)

## data: typed build-time static data from `.json`, `.md`, or `.txt`
names: static-data, from, fixture-data

Top-level `data <name>: <Type> from "./path"` reads a relative `.json`, `.md`, or `.txt` file
inside the app or package root at compile time (<= 16 MiB), validates JSON strictly against
Contract `shape`, `enum`, `T?`, `T[]`/`T[N]`, and `where` refinements (refusing unknown and
duplicate keys with exact JSON Pointer diagnostics), and lowers with zero new opcodes and no
JavaScript runtime (`LLP 1234`).

- Import across `.contract` files with `use items from "./catalog.contract"`.
- Combine with `render=build pages=items.map(i => i.slug)` to prerender 0-JS static web pages (`contract vocab pages`).
- `.md` and `.txt` bind `string` (or `where !isEmpty` string); on `!live` static pages, `text(a.body, markup="markdown")` settles at build time with 0 B JS.

More: `contract vocab shipped-data` (`web/AUTHORING.md`)

## pages: data-driven static route prerendering (`render=build pages=…`)
names: prerender, static-pages, ssg, static-routes

On a single-parameter `render=build` route, `pages=<expr>` accepts a pure compile-time `string[]`
expression (over literals, `fn`, and `data` bindings), evaluated once at compile time (`LLP 1235`).
`exact --static-web build` emits `<prefix>/<slug>/index.html` for every enumerated slug, supports
`"web_host": "exact-path"`, settles per-page Markdown with 0 B JS on stateless pages, and enforces
closed-domain routing so unenumerated slugs fall through to `notfound` / `404.html` identically
across Rust and Web.

```contract
routes nav:
  home "/" render=build HomePage
  article "/articles/:slug" render=build pages=["intro", "guide"] ArticlePage
  notfound render=build NotFoundPage

component App:
  view:
    column:
      outlet

component HomePage:
  view:
    main:
      link(href=path("article", "intro")):
        text("Intro")

component ArticlePage(slug: string):
  view:
    article:
      h1(slug)

component NotFoundPage:
  view:
    main:
      h1("Missing")
```

- The app can list up to 32,768 pages across all static `pages=` expressions.
  One route can use the entire limit. Literal routes do not count.
- Refuses impure expressions, invalid segments (`""`, `".."`, `"a/b"`), NFD case-folded duplicates
  and collisions with literal routes or redirects.
- Recorded builds with `--previous` enforce URL continuity (`web.url-continuity`): add a `redirect`
  before removing a previously published slug.

More: web/AUTHORING.md (`contract vocab website`)

## aria: describe a composite widget
names: aria-multiselectable, aria-readonly, aria-posinset, aria-setsize, aria-rowcount, aria-colcount, aria-rowindex, aria-colindex, aria-roledescription

Give an item its position and the full size even when only a few items are mounted.

```contract
component App:
  view:
    column role="listbox" aria-label="Fruits" aria-multiselectable=true aria-readonly=false:
      row role="option" aria-selected=true aria-posinset=3 aria-setsize=200:
        text "Apple"
```

- `aria-multiselectable` and `aria-readonly` take `bool` or `bool?`. Use `readonly` on text, number, date and time inputs and on `textarea`. Checkboxes, switches and ranges take `aria-readonly`.
- `aria-posinset`, `aria-rowindex` and `aria-colindex` start at 1. `aria-setsize`, `aria-rowcount` and `aria-colcount` start at 0 or take `-1` for an unknown total. All six take whole numbers up to 2147483647.
- `aria-roledescription` takes a nonempty string on an element with a role, such as `role="region" aria-roledescription="carousel"`.
- `none` omits the attribute. The web keeps `false`. Your app supplies the keys and actions. Android passes them to the screen reader, except `aria-readonly`. Linux passes them on, except the row and column numbers. They are silent on iOS and macOS where the role is supported. `exact check` warns about each silent one. Windows refuses them.

## aria-actions: offer a button's press on another element
names: accessibilityActions, accessibilityCustomActions

Let a screen reader's user act on an item without first finding its button.

```contract
component App:
  state playing = false
  action play:
    playing = !playing
  view:
    column:
      text "Example sentence" aria-actions="listen"
      button "Listen" id="listen" press=play
      text (playing ? "Playing" : "Paused")
```

- The value is one or more literal ids, separated by spaces. Each belongs to a `button` with `press` in the same component and, in a `for`, in the same row.
- Use it on a `text`, a `button`, a `link`, a box with `role="group" a11y-merge=true` or an element with a widget role.
- VoiceOver on iOS and macOS and TalkBack on Android offer the press under the button's name, except while the button is disabled or not shown. The web writes the attribute for browsers that support it. Linux and Windows refuse it.

## aria-details: more to hear on demand
names: accessibilityCustomContent

Keep a row's name short and offer the rest when a screen reader's user asks.

```contract
component App:
  view:
    column role="group" a11y-merge=true aria-details="history":
      text "Cat"
      dl id="history":
        dt:
          text "Seen"
        dd:
          text "12 times"
```

- The value is one or more literal ids of `dl` elements in the same component and, in a `for`, in the same row.
- Use it on a box with `role="group" a11y-merge=true`, a `text`, a `button`, a `link` or an element with a widget role. A list inside a merged box stays out of its name.
- VoiceOver on iOS and macOS has each term and its description under More Content. On Linux and the web, a screen reader can follow the attribute to the list. Android and Windows refuse it.

## files: a file that a person chooses, its bytes and its SHA-256
names: Picked, file-input, file-picker, pickFiles, sha256, SHA-256, file-hash, checksum

`input type="file"` hands its `change` action a list of `Picked` records. A record describes the
file and holds no bytes: `path`, `name`, `type`, `size`, `width`, `height`, `duration` and
`relativePath`.

```contract
component App:
  state names: string[] = []
  action loaded(files: Picked[]):
    names = files.map(f => f.name)
  view:
    column:
      input type="file" multiple change=loaded aria-label="Choose files"
      for name in names key=name:
        text name
```

- To send the file on Android, iOS, macOS, Linux or Windows, pass its `path` to a function in `app.ts` that calls
  `fetch(url, { method: "PUT", exactBodyFrom: path })`, with the grant `fs.read app:/tmp`
  (`docs/site/pages/typescript.md#send-an-app-file`).
- `app.ts` cannot read the bytes there. To compute a SHA-256 or read a header on iOS or macOS,
  give the `path` to a Swift module of the app, whose `withFile` opens the file
  (`modules/AUTHORING.md#hash-a-picked-file`).
- On the web, `pickFiles(files)` in the page module receives the browser's `File` objects, which
  `crypto.subtle.digest` can hash (`web/DATA.md#trusted-browser-sources`).
- On Windows, use `multiple` to choose up to 64 files at once. The picker cannot choose a folder.
