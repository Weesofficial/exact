# Interactions across hosts

Text fields, buttons, dialogs and long lists work on the web, iOS, Android, macOS, Linux and Windows. Run `exact check <host> app.contract` to check your controls and events. Some hosts accept an event without sending it yet. This guide points out those cases.

[Browser interactions](../../@main/web/INTERACTIONS.md) covers what only the web does, such as input made before the page's script runs, keyboard shortcuts on buttons and tooltips. [Accessibility and screen readers](accessibility.md) covers what each host reads out.

## Forms and controlled inputs

A control shows a state through `value` or `checked`, and an event's action stores the new value in that state. `input` fires as the value changes, and `change` when the person commits it, such as when they pick an option. Enter in a text field fires `submit`: Contract has no `form` element.

```contract
component Signup:
  state name = ""
  state plan = "free"
  state seats = 1
  state news = false
  state sent = ""
  action typeName(v: string):
    name = v
  action choosePlan(v: string):
    plan = v
  action chooseSeats(v: number):
    seats = v
  action toggleNews(v: bool):
    news = v
  action send:
    sent = name
  view:
    column gap=8:
      input value=name input=typeName submit=send aria-label="Name"
      select value=plan change=choosePlan aria-label="Plan":
        option "Free" value="free"
        option "Team" value="team"
      input type="range" min=1 max=20 value=seats input=chooseSeats aria-label="Seats"
      input type="checkbox" switch checked=news change=toggleNews aria-label="Email me news"
      button "Sign up" press=send
      if sent != "":
        text `Welcome, ${sent}` role="status"
```

- A text field or a `select` passes a `string`, a range a `number`, and a checkbox or switch a `bool`. An optional last parameter of type `InputEvent` adds the selection and the kind of edit. [Events](contract-grammar.md#events) lists every event and the fields of its record.
- `textarea` takes the same `value`, `input` and `change` as a text field.
- iOS refuses a plain checkbox. Use `input type="checkbox" switch` for a switch. Android accepts the switch but does not draw a native widget for it yet, and refuses the range (`input.range`). See [Controls on each host](controls.md).
- The web, iOS and Linux refuse `input type="radio"`. Use a `select` for one choice among several.
- Linux supports `input type="date"` and `input type="time"`. You can type a value or use the picker.

## Focus and selection

`focus` and `blur` fire when a control gains and loses focus, and `autofocus=true` focuses a control when it appears. The `focus("id")` action moves focus to the element with that `id`, and `blur()` removes it.

```contract
component Search:
  state query = ""
  state typing = false
  action typeQuery(v: string):
    query = v
  action clear:
    query = ""
    focus("search")
  action entered:
    typing = true
  action left:
    typing = false
  view:
    column gap=8:
      input id="search" value=query input=typeQuery focus=entered blur=left autofocus=true aria-label="Search"
      button "Clear" press=clear
      text (typing ? "Typing" : "Not typing")
```

- Every host sends `focus` and `blur`, and carries out `focus("id")` and `blur()`. On iOS and Android, `focus("id")` reaches only a text field.
- The web, iOS, macOS and Linux accept [commands to select or replace text](contract-grammar.md#focus-and-selection). A field can report `selectionchange` on the web, iOS and macOS. The `select` event is web only.

## Keyboard

`keydown` and `keyup` call an action with the key's name and an optional `KeyboardEvent` with the modifier keys. On the web, `preventDefault()` in the action stops the browser's default handling of the key.

```contract
component Keys:
  state last = ""
  action pressed(key: string):
    last = key
  view:
    column gap=8:
      input keydown=pressed aria-label="Type here"
      text `Last key: ${last}`
```

- The web, macOS and Linux send `keydown` and `keyup`.
- iOS sends hardware keyboard presses to the focused editor or a page listener. It runs `keycapture` from the outside in, then `keydown` from the target out. UIKit still handles native editing. iOS does not send `keyup`.
- Android accepts both events, but does not send them yet.

A button's `aria-keyshortcuts`, such as `"Control+K Meta+K"`, names the keys that press it. On the web, the manifest's `web_shortcuts` turns it on (see [Declare editor shortcuts](../../@main/web/INTERACTIONS.md#declare-editor-shortcuts)). macOS and Linux press a button whose `aria-keyshortcuts` names the keys.

## Dialogs, menus and sheets

A `dialog` opens with `command="show-modal"` on a button, or the `showModal("id")` action, and closes with `command="close"` or the `close("id")` action. Its `close` event calls an action, and `closedby="any"` lets a click outside or Escape close it. Every host draws a dialog.

A `dialog role="alertdialog"` is the platform's alert, such as iOS's. Its `aria-label` is the question, a `text` the message, each action a `button` with a `press` that also closes it, and one Cancel button that only closes it:

```contract
component Notes:
  state deleted = false
  action remove:
    deleted = true
  view:
    column gap=8:
      button "Delete" command="show-modal" commandfor="confirm"
      dialog id="confirm" role="alertdialog" aria-label="Delete the note?":
        text "This can't be undone."
        button "Delete" press=remove commandfor="confirm" command="close"
        button "Cancel" commandfor="confirm" command="close"
      if deleted:
        text "Deleted" role="status"
```

On iOS and macOS, add one input to turn the alert into a rename prompt. Call `selectText("name")` when the field first gets focus. At that point the native editor is ready. Typing replaces the name, and placing the caret between letters lets you edit it.

```contract
component Rename:
  state saved = "Practice"
  state draft = "Practice"
  state selected = false

  action selectOnce:
    if !selected:
      selected = true
      selectText("name")

  action save:
    saved = draft

  action reset:
    draft = saved
    selected = false

  view:
    column:
      text saved
      button "Rename" command="show-modal" commandfor="rename"
      dialog id="rename" role="alertdialog" aria-label="Rename deck" close=reset:
        input id="name" bind=draft focus=selectOnce aria-label="Deck name"
        button "Save" press=save command="close" commandfor="rename"
        button "Cancel" command="close" commandfor="rename"
```

The `selected` flag keeps a later focus in the same prompt from selecting the name again. Save copies the draft before `close` runs. Both Save and Cancel reset the flag and restore the draft from the saved name, ready for the next opening.

On macOS and the web, put one `input type="checkbox" bind=suppress aria-label="Do not ask again"` directly inside the alert before its buttons. Keep it outside `if`, `match` and `for`. For conditional controls or other hosts, remove `role="alertdialog"` to use a plain `dialog`. On iOS, also add `switch` to the checkbox.

Bind the checkbox to a draft boolean. On macOS the native suppression checkbox updates the draft when the user responds, including Cancel or Escape. The confirmation action sees the final value even if the user checks the box and immediately presses Return. On the web an ordinary checkbox updates the draft as the user toggles it.

Save the preference in the confirmation action. Restore the draft from the saved value in the dialog's `close` handler so Cancel and Escape discard the edit.

A menu is a `column popover="auto" role="menu"` of buttons, which a button's `popovertarget` opens. Each item closes it with `popovertarget` and `popovertargetaction="hide"`.

```contract
component Sort:
  state by = "name"
  action sort(v: string):
    by = v
  view:
    column gap=8:
      button "Sort" popovertarget="sort-menu"
      column id="sort-menu" popover="auto" role="menu":
        button "Name" press=sort("name") popovertarget="sort-menu" popovertargetaction="hide"
        button "Date" press=sort("date") popovertarget="sort-menu" popovertargetaction="hide"
      text `Sorted by ${by}`
```

The Sort menu works on the web, iOS, macOS, Android and Linux. On iOS, the Sort button opens a native pull-down in the page body.

For an iOS page menu, put the menu and its only opener under the same parent. Give the menu a unique, nonempty constant ID. Set `popovertarget` on the opener and omit `popovertargetaction` and event handlers. Keep the menu flat, with one text label and a `press` action on each item.

You can repeat the items with `for`. Keep the opener and menu outside the loop. To show a checkmark beside the current choice, set `role="menuitemradio"` and bind `aria-checked` on each item. Choose Second, then reopen the menu to see the checkmark move.

```contract
component App:
  state picked = "First"
  action pick(value: string):
    picked = value
  view:
    main:
      row:
        button popovertarget="picker" aria-haspopup="menu" testId="choose":
          text "Choose"
        column id="picker" popover="auto" role="menu":
          for a in ["First", "Second"] key=a:
            button press=pick(a) popovertarget="picker" popovertargetaction="hide" role="menuitemradio" aria-checked=(a == picked) testId=a:
              text a
      text picked
```

- iOS also draws a native menu in a routed navigation bar (`header` `row role="group"` inside a `navigationKey`).
- A long-press menu is the same column, named by `contextPopover` on the element, with a `contextmenu` action. The web, macOS and Android draw it on elements, and iOS draws it on routed `link` elements.
- A route with `navigationPresentation="modal"` is a sheet. The web, iOS, macOS and Android present it, and Linux refuses it. `contract vocab modal` shows one.

### Popovers

A popover is a small panel that opens over the page and closes when the person presses outside it. Any element can be one: give it an `id` and `popover="auto"`, and name it in a button's `popovertarget`.

```contract
type Mail = { id: string, from: string, subject: string, sent: string }

component App:
  state inbox: Mail[50] = [
    Mail(id="1", from="Garden club", subject="Lunch", sent="09:12"),
    Mail(id="2", from="Travel desk", subject="Tickets", sent="08:40"),
  ]
  state openId = ""
  derive openMail = inbox.filter(m => m.id == openId)
  action inspect(id: string):
    openId = id
  action archive:
    inbox = inbox.filter(m => m.id != openId)
  view:
    column padding=16 gap=8:
      for m in inbox key=m.id:
        row gap=8 align-items="center":
          text m.subject flex=1
          button "Details" press=inspect(m.id) popovertarget="details" testId=`details-${m.id}`
      column id="details" popover="auto" position-area="bottom span-left" padding=16 gap=8 testId="details":
        for m in openMail key=m.id:
          text `From ${m.from}, ${m.sent}` testId="from"
        button "Archive" press=archive popovertarget="details" popovertargetaction="hide" testId="archive"
```

This app passes `exact check` on the web, iOS, macOS and Android. Linux refuses every popover that is not a `role="menu"`.

The rows share one panel, which sits outside the loop. The button's `press` action runs as the panel opens, so it can choose what the panel shows. iOS needs this shape: it refuses a panel inside a `for` or an `if`, one with a computed `id`, and `popover="hint"`.

| `popover` | A press outside | Use it for |
| --- | --- | --- |
| `auto` | Closes it | Details, pickers and menus |
| `manual` | Leaves it open | A message that stays until you close it |

An action opens and closes one too. `showPopover("details", source="details-button")` opens it beside the element with that `id`, and `hidePopover("details")` closes it. They work on the web, iOS and macOS. On iOS, the `source` also needs a constant `id` outside any `for` or `if`. `togglePopover` works only on the web.

**Appearance.** Without a `background`, `border` or `box-shadow` of its own, the panel gets the platform's look: the browser's default, a bubble with an arrow on iOS, an `NSPopover` on macOS, and a rounded panel on Android. Set your own to replace it. On iOS, a `manual` popover with a background stays where the layout puts it, which suits a banner.

**Position.** `position-area` says which side of its button the panel opens on, and [Popover position-area](contract-grammar.md#popover-position-area) lists the values. Only the web follows it. iOS and macOS choose a side with room, and Android opens every popover in the middle of the screen. The three accept `position-area` and ignore it, so you can leave it in an app that also ships there. To place a panel at an exact point, [read the button's position](geometry.md) and set the panel's own.

If there is no room on the web, `position-try-fallbacks="flip-block"` opens the panel on the opposite side, and `flip-inline` flips it left to right. Every native host refuses `position-try-fallbacks`, so use it only in an app for the web.

`exact test` keeps a popover's content in the page while it is closed, so a test cannot check that one closed.

## Scrolling

On iOS, `scroll-behavior="smooth"` on a `scroll` animates changes to
`scrollLeft` and `scrollTop`. The initial position, `"auto"` and Reduce
Motion apply the offset immediately. To reveal a mounted date by its id,
call `scrollIntoView("week-2", block="nearest", inline="start", behavior="smooth")`.

A `scroll` element scrolls its content. Its `scroll` event calls an action with the horizontal and vertical offsets, and `scrollend` fires when scrolling stops. `scrollIntoView("id")` scrolls an element into view.

```contract
component Chapters:
  state offset = 0
  action moved(x: number, y: number):
    offset = y
  action toEnd:
    scrollIntoView("end")
  view:
    column gap=8:
      button "Go to the end" press=toEnd
      text `Scrolled ${offset}`
      scroll height=200 scroll=moved:
        column gap=8:
          text "Chapter 1" height=120
          text "Chapter 2" height=120
          text "Chapter 3" height=120
          text "The end" id="end"
```

- Every host sends `scroll` and `scrollend`.
- Use `scrollIntoView("end")` for the last element in this example. For a virtualized row, use `scrollIntoView("list-id", key)`. The Android presenter handles both.
- `scrollBy("id", x, y)` works on the web, iOS and macOS.
- There is no `scrollTo`.

### Pull to refresh

On iOS, macOS and the web, set `refresh=reload` on a `list` or `scroll` to run `reload` when someone pulls down from the top and releases. Use a trackpad on macOS or a touch screen on the web. Set `refreshing` to `true` while the request runs and clear it on success or failure.

Android has no pull-to-refresh control. Both `exact check android` and `exact build android` reject either attribute, even `refreshing=false`. For a screen shared with Android or Linux, omit both attributes and use a button such as `button "Refresh" press=reload`.

## Long and grouped lists

A `list virtualized=true` draws only the rows on screen. It needs one direct `for` with a `key`, a `height` and an `estimated-item-height`. `reachend` calls an action as the person nears the end, which suits [loading the next page](contract.md#load-more-pages).

```contract
type Item = {
  id: string,
  title: string,
}

component Feed:
  state items: Item[] = [Item(id="1", title="First"), Item(id="2", title="Second")]
  state asked = 0
  action more:
    asked = asked + 1
  view:
    list virtualized=true height=400 estimated-item-height=48 reachend=more:
      for i in items key=i.id:
        row height=48:
          text i.title
```

A grouped list, such as a settings screen, is a `list` with a `listStyle` of `"inset-grouped"`, `"grouped"` or `"plain"`, and a `section` for each group. `delete` on a row is its swipe to delete.

```contract
component Groceries:
  state items: string[64] = ["Milk", "Eggs"]
  action remove(item: string):
    items = items.filter(i => i != item)
  view:
    list listStyle="inset-grouped":
      section:
        for i in items key=i:
          row delete=remove(i):
            text i
```

- Every host draws a virtualized list and sends `reachstart` and `reachend`.
- iOS, macOS and Android draw swipe to delete. The web and Linux refuse it.
- The web refuses a `list` with a `for` that is not virtualized.
- A web list can use a `link`, `image` or `button` as the whole row. Each starts a new line by default. Give images a width and height to reserve their space while they load. If every image fails and the rows collapse, they stay mounted. You can retry with new image addresses and keep the same row keys.
- The web keeps every row mounted if the list snaps or the row starts with a field, a video or an absolutely positioned element. A negative or computed `margin-block` also keeps every row mounted.
- To window rows with `min-height` or `max-height`, use literal pixel values. For a height cap, set `overflow="hidden"` if clipping is acceptable. Images can use a cap on their own. If you set `height`, use literal pixels too. A plain view or text row can also vary in height when it has no vertical margins or height limits and the list has no vertical border. Avoid percentage heights because a windowed row cannot size itself against the list.

To keep a title and a source line above the card, put a column of text
labels in the section header. Each label can have its own font and colour.

```contract
section:
  header:
    column:
      text "Title"
      text "Source" font-weight=400 font-size="0.875rem"
  row:
    text "Amount"
```

### Confirm before removing a row

On the web, put one `dialog` beside the `column` of repeated rows because a dialog inside a row disappears without firing `close` when that row is removed. Save the order ID before calling `showModal` so the title and the action still refer to that order if the selection changes.

```contract
component Orders:
  state orders: string[64] = ["A12", "B34"]
  state pendingId = ""
  state confirmed = false
  action ask(id: string):
    pendingId = id
    showModal("remove")
  action confirm:
    confirmed = true
  action finish:
    if confirmed && orders.includes(pendingId):
      orders = orders.filter(id => id != pendingId)
    pendingId = ""
    confirmed = false
  view:
    column:
      column:
        for id in orders key=id:
          button `Remove order ${id}` press=ask(id)
      dialog id="remove" role="alertdialog" aria-labelledby="question" close=finish:
        text `Remove order ${pendingId}?` id="question"
        button "Cancel" commandfor="remove" command="close"
        button "Remove" press=confirm destructive=true commandfor="remove" command="close"
```

On confirmation, `finish` removes the order only if its ID is still in `orders`. Binding `finish` to `close` clears `pendingId` once after Remove, Cancel or Escape.

### Card insets

A list with `listStyle="inset-grouped"` leaves space on both sides of each rounded card. By default, the platform chooses that space. On iOS it can change when the controller reports its margins.

Use `cardInset` to fix the space inside the list. In this two-column meal editor, the list already has 16-point margins. With `cardInset=0`, the first card starts 16 points from the left edge of the panel, even before the controller reports.

```contract
component Meal:
  view:
    row width="100%" height="100%":
      list listStyle="inset-grouped" cardInset=0 flex=1 min-width=1 margin-left=16 margin-right=16:
        section:
          header:
            text "Amount"
          row:
            text "One serving"
      column flex=1 min-width=1:
        text "Nutrition per serving"
        text "Protein 12 g"
```

Write a nonnegative number literal. With `cardInset=8`, the card starts 24 points from the panel edge. Headers and footers add the platform’s row inset to the card inset on each side. Padding on a header or footer overrides that side’s default. The list still respects safe areas. The `"grouped"` style keeps its platform margins.

## Drag and drop

A `link` with `draggable=true` and a `dataTransfer` is a drag source. An element with `dropAccept` and a `drop` action is a drop target. iOS, macOS and Linux carry drags from source to target. The web refuses them, and Android accepts them but does not start a drag yet.

On Linux the drop target needs a source in the same app. Give both the same literal type, such as `dataTransfer=DataTransfer(text="Peak", type="x-exact/card", data="item-41")` on the link and `dropAccept="x-exact/card"` on the target.

To reorder rows in a virtualized list, use a stable string key for each row. Give each row a grip with `reorderFor` naming the list, `touch-action="none"` and an accessible name. In the list’s `reorderdrop` action, move the first key before the second key, or to the end if the second key is `none`.

The web, iOS, Android, Linux and macOS support reordering within a list. On macOS, leave `reorderGroup` unset. Drag a grip toward either edge to scroll. Escape cancels the drag. With the grip focused, press Command+Option+Up or Command+Option+Down to move one row. VoiceOver offers Move up and Move down where those moves are available.

On iOS and the web, a `grouped` or `inset-grouped` settings list can reorder one section. Give that section a loop over distinct strings. Use the string itself as the key. Other sections can have fixed text rows. Each section can start with a text header.

```contract
list id="choices" height=360 listStyle="inset-grouped" reorderdrop=drop:
  section:
    header:
      text "Agents"
    for name in rows key=name:
      row height=60:
        box reorderFor="choices" width=44 height=44 touch-action="none" aria-label=`Reorder ${name}`:
          image "symbol:reorder" width=18 height=18
        text name
```

Set the list and row heights to at least 44. Put the 44 by 44 grip first and the text second. You can omit the icon. If the label is missing or blank, the grip’s name is “Reorder” followed by the key. Set `aria-disabled=true` to prevent dragging that row.

The action receives `none` at the end of the section, even when another section follows. Both `from` and `to` are `"choices"`. Leave `virtualized` and `reorderGroup` unset.

### Reorder a grid of tiles on the web

For a small grid, leave all the tiles mounted. Give the `list` one direct `for` with a unique string key per tile. Each iteration draws one element in normal flow. Give the tiles the same numeric width and height, inline or in a shared style. Put any padding or borders that vary by tile on a child. Leave `virtualized` and `reorderGroup` unset.

```contract
component App:
  state tiles = ["a", "b", "c", "d", "e", "f"]
  action move(item: string, before: string?):
    let rest = tiles.filter(k => k != item)
    let i = match before { case some(b) => rest.indexOf(b), case none => rest.length }
    tiles = rest.slice(0, i).concat([item]).concat(rest.slice(i, rest.length))

  view:
    list id="tiles" width=316 display="flex" flex-wrap="wrap" gap=8 reorderdrop=move:
      for tile in tiles key=tile:
        column width=100 height=100:
          button reorderFor="tiles" touch-action="none" aria-label=`Move ${tile}`:
            text tile
```

For three fixed columns, replace `display="flex" flex-wrap="wrap"` with `display="grid" grid-template-columns="100px 100px 100px"`. Drag **b** to the first position in the second row. **c** moves left and **d** moves up to the end of the first row. Releasing calls `move("b", some("e"))` once.

With a handle focused, press Space to lift, use the arrows to move, then press Enter to drop or Escape to cancel.

## Gestures and pointer events

| Event | Calls its action | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- | --- |
| `longpress`, `dblclick` | After a long press, or a double click or tap | Yes | Yes | Not yet | Yes | Yes |
| `swipeleft`, `swiperight` | On release after a sideways drag of at least 64 points by default | Yes | Yes | Not yet | Yes | Yes |
| `hover` | With `true` and `false` as the pointer enters and leaves | Yes | Yes | Yes | Not yet | Yes |
| `pan` | With the distance moved | Yes | Yes | Yes | Refused | Refused |
| `pointerdown`, `pointermove`, `pointerup` | With a `PointerEvent` | Yes | Refused | Yes | Refused | Refused |
| `wheel` | With a `WheelEvent` | Yes | Refused | Refused | Refused | Refused |

"Not yet" means that `exact check` accepts the event, but the host does not send it yet.

Declare the gesture on the element that handles it. For a left swipe, use `gesture="swipe(left)" swipeleft=remove`. Linux refuses `touch-action="pan-y"` but accepts this gesture. On Linux, `longpress` works as the first step of a hold and drag (`gesture="long-press(duration=0.35); pan; sequence(0, 1)"`), and `dblclick` works on a photo with `gesture="photo-transform(min-scale=0.6, max-scale=3.0); tap(taps=2); simultaneous(0, 1)"`.

See [Motion and gestures](motion.md#gestures) for the gesture clauses, their defaults and examples of drag handles.

### Track one hold

On the web, Exact sends `pointerdown`, `pointermove` and `pointerup` only for the primary pointer. With two fingers down, lifting the first ends the hold. The second finger doesn't take over. Contract's `PointerEvent` has no `isPrimary` field, and both touches can report `button == 0`.

Bind all three handlers on the same control for pointer capture on the web. The control keeps receiving moves and the release even if the pointer leaves its bounds. Save `e.pointerId` on `pointerdown` and handle only the moves and release that match it.

Use `pointerup` to clear the hold and `press` to activate the button. A tap sends `pointerup` followed by `press`. If the browser interrupts a captured touch, the button gets `pointerup` without `press`. In both cases, `e.buttons` is zero on `pointerup`.

On macOS, the same pattern works with the mouse. If the window loses focus during a hold, the button gets one `pointerup` and no `press`.

```contract
component Talk:
  state held: number? = none
  state status = "Ready"
  action start(e: PointerEvent):
    if held == none:
      held = some(e.pointerId)
      status = "Holding"
  action move(e: PointerEvent):
    if held == some(e.pointerId):
      status = `Holding at x = ${e.offsetX}`
  action finish(e: PointerEvent):
    if held == some(e.pointerId):
      held = none
      status = "Ready"
  action openChat:
    status = "Chat open"
  view:
    column:
      button "Talk" pointerdown=start pointermove=move pointerup=finish press=openChat
      text status
```

## Haptics

Call `haptic(kind)` in an action to request feedback after the action commits. Use `"selection"`, an impact such as `"impact-light"`, or an outcome such as `"success"`, `"warning"` or `"error"`.

On iOS the command plays a haptic.

On Android the active view requests [touch feedback](https://developer.android.com/develop/ui/views/haptics/haptic-feedback) without the `VIBRATE` permission. The device and the user's touch feedback settings determine what plays.

On the web the command uses `navigator.vibrate` when available. Selection and impacts request one pulse, success and warning request two, and error requests three. The browser and device decide whether to vibrate.

To replace an iOS cue with your own pattern, see [Core Haptics patterns on iOS](ios-haptics.md).
