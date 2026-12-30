# Interactions across hosts

Text fields, buttons, dialogs and long lists work on the web, iOS, Android, macOS, Linux and Windows. Run `exact check <host> app.contract` to check your controls and events. Some hosts accept an event without sending it yet. This guide points out those cases.

[Browser interactions](../../@main/web/INTERACTIONS.md) covers what only the web does, such as input made before the page's script runs and keyboard shortcuts on buttons. [Accessibility and screen readers](accessibility.md) covers what each host reads out.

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
- A field passes a number as text. For a price, see how to [read an amount of money](controls.md#read-an-amount-of-money).
- Use `input type="checkbox"` for a checkbox or add `switch` for a switch. See [Controls on each host](controls.md).
- On Windows, selecting a new `input type="radio"` passes its `value` as a string to `input` and `change`. The default value is `"on"`. Selecting an already checked radio sends neither event.
- On macOS and iOS, a `readonly` date or time input shows a disabled picker.
- On macOS and iOS, an empty date or time input shows a symbol. Its picker opens on a suggestion and sends nothing until someone chooses a value.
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

- The web, iOS, Android, macOS and Linux send `focus` and `blur`, while Windows refuses both events. On iOS only a text field sends them and starts with `autofocus`. On Android a [canvas or box that takes keys](#type-into-a-canvas) does too. Every host carries out `focus("id")` and `blur()`. On iOS and Android, `focus("id")` reaches a text field and the [canvases and boxes that take keys](#type-into-a-canvas). There the caret goes after the text of the field. A read-only field takes the focus too, except a `textarea` on iOS.
- On the web, iOS, macOS and Android, a field with `opacity=0` still takes focus and typing, so it can receive the keyboard for something you draw yourself. On iOS and Android a tap passes through it, so call `focus("id")` from the element behind it.
- `maxlength` limits what a person can type or paste into an `input` or `textarea`, in UTF-16 code units. If a server counts bytes, [set a third of its limit or count the bytes](contract.md#send-a-mutation). Set a smaller share if the app sends the text in upper case, normalized or through `foldAccents`.
- At the `maxlength` limit, the web, iOS, Android, macOS, Linux, Windows and [terminal apps](platforms/terminal.md) cut a paste to fit. They keep both halves of a UTF-16 surrogate pair together, so a single scalar such as `😀` stays whole. A cut can still separate a letter from its accent, an emoji from its skin tone or the two parts of a flag. An input method can compose a longer reading. The limit applies when it commits the text. An action can still assign a longer value. Windows caps the limit at 1,048,576. If the app lowers the limit during composition on Windows and the result is too long, the field restores the original text and selection. On iOS, Android and macOS, `input type="email" multiple=true` counts the whole address list, including separators. On macOS a comma and a space separate the addresses, so each separator takes two units.
- On iOS and macOS, write `textarea maxlength=2 -exact-maxlength-boundary="grapheme"` to keep only whole graphemes from each insertion. The budget stays at two UTF-16 units. Pasting `A` followed by `か` and its combining mark (U+3099) into an empty field inserts just `A`. Pasting `👍🏽` or `🇯🇵` inserts nothing. This also works on a text `input` with a fixed type and a single value.
- The web, iOS, macOS, Android, Linux and Windows accept [commands to select text](contract-grammar.md#focus-and-selection). On all but Windows, use `selectText("draft")` to focus a field and select all its text. To select a range on iOS, Android or Windows, call `focus("draft")` before `setSelectionRange("draft", 0, 4)`. Android and Windows accept this command only without `then=`.
- To replace a range, use `setRangeText` on the web, iOS, macOS and Linux. On Android and Windows, assign the new value to the field’s state. `exact check windows` refuses `selectText` and `setRangeText`. On the web, iOS and macOS, you can [save a range to replace later](contract-grammar.md#replace-a-range-later), for example when a transcript arrives.
- A field can report `selectionchange` on the web, iOS and macOS. A `text` with `user-select="text"` can report it on the web, iOS, macOS, Android and Linux, for the part of the selection that is inside it. On iOS and macOS, `start` and `end` count UTF-16 units in the original string. Selecting “two” in `"One    two three"` gives 7 to 10 even when the four spaces appear as one. Use `removeAllRanges()` to clear the selection without moving a field’s caret. On iOS, Canvas and Origin sessions do not support this command. On Linux, that `text` has no other handler and is outside any button or other `text`. `exact check linux` refuses `selectionchange` and `removeAllRanges()` in an app with Rust queries, live activities, signed updates, server regions or a game. Without a collection, it also refuses them with reminders, or with `openWindow` beside native modules or the clipboard. The web sends `select` from any text field. Linux sends it only from an editable `textarea` with `markup="markdown"`, to report the active formats.
- Set `user-select="text"` on a `text` to let readers select and copy words on iOS, macOS, Android, Linux and the web. The `text` can hold elements with a background, and on hosts other than Linux elements with a press or a link. On Linux, put it on a single paragraph. A tap still opens a link. On Android, macOS and the web you can also [open a menu on that paragraph](#a-menu-on-selectable-text). iOS and macOS accept `user-select="none"` on a separate text, box or button. On iOS and macOS, exclude the whole paragraph if you need to keep a run out of the selection.
- To select across paragraphs on iOS, macOS and Android, put `user-select="text"` on a `column` or `row` without event handlers, `href`, `tabindex`, `focusable` or `autofocus`. **Select All** takes the group. **Copy** puts a blank line between paragraphs on iOS and macOS and a line break on Android. Set `user-select="none"` on a text or box to skip it. On macOS, the group skips paragraphs that require separate pieces or the glyph renderer. Drag between paragraphs or Shift-click to extend the selection. Double-click for a word or triple-click for a paragraph.
- Put separate `text` paragraphs in an `article user-select="text"` to keep their selections independent. On iOS 18 and later, VoiceOver can move to the previous or next paragraph. On macOS, the article groups the native text readers in document order. It skips paragraphs drawn as separate pieces, paragraphs with an inline `time` and paragraphs drawn as glyphs. A nested `scroll` keeps its place in the order on both hosts.

### Dismiss the keyboard with a drag

Set `keyboardDismissMode` on a `list` or `scroll` to let a drag put the software keyboard away on iOS and Android.

```contract
component App:
  state draft = ""
  view:
    column height="100%":
      scroll keyboardDismissMode="interactive" flex=1 min-height=0:
        text "Hello"
      input bind=draft placeholder="Message" aria-label="Message"
```

- `"on-drag"` hides the keyboard when the drag starts.
- `"interactive"` moves the keyboard with the finger once a downward drag reaches it. On Android 10 it hides the keyboard when the drag starts. A dialog or sheet moves with it. In a popover on Android, the keyboard hides when the finger reaches it. In a page that resizes for the keyboard, a field below the list moves with it.
- `"none"`, or no attribute, leaves the keyboard up during a drag.

The web, macOS, Linux and Windows accept the attribute on a `list` or `scroll`, and it has no effect there.

On iOS, a `textarea` can take the attribute itself. The web accepts it there too, without effect: the browser moves its own keyboard. `exact check` refuses it on a `textarea` for every other host. For Android, omit it there and call `blur()` from a Done button.

## Keyboard

`keydown` and `keyup` call an action with the key's name and an optional `KeyboardEvent` with the modifier keys. On the web, `preventDefault()` stops the browser's default handling of the key.

On macOS, `preventDefault()` in a field's `keydown` action stops Up, Down, Home, End, Page Up and Page Down from moving the caret, and Tab and Shift+Tab from moving the focus. A list of suggestions under the field can then use those keys.

The macOS field still handles these keys when Command, Control or Option is held, and handles all of them except Tab when Shift is held. Left, Right and typed characters always reach the field, as does every key while an input method is composing text.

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

On the web, macOS, iOS and Android, a modifier key calls both actions too. Its name is `Alt` for Option, `Meta` for Command, `Shift` or `Control`. A label can therefore change before the pointer moves. This picker says what a click will do while a person holds Option:

```contract
component Picker:
  state copying = false
  state result = ""
  action open(e: MouseEvent):
    copying = e.altKey
    showModal("picker")
  action hold(key: string, e: KeyboardEvent):
    copying = e.altKey
  action send(e: MouseEvent):
    result = e.altKey ? "Copied" : "Moved"
    close("picker")
  view:
    column gap=8:
      button "Send to deck" press=open
      text result
      dialog id="picker" aria-label="Choose a deck":
        column keydown=hold keyup=hold:
          button (copying ? "Copy to deck" : "Move to deck") press=send
```

No key event comes for a key that was down before, so take the first value from the press that opens the picker. If the app loses the focus while Option is down, macOS, iOS and Android call `keyup` at once, with no modifier key in the event. The label then says Move when the person returns.

On Android, the `column` in this example hears no key. With `tabindex=0` it hears keys while it has the focus, which a tap, Tab or `focus("id")` gives it.

- The web, macOS, iOS and Android send `keydown` and `keyup`.
- iOS sends hardware keyboard presses to the focused editor, `canvas` or box, or to a page listener. It runs `keycapture` from the outside in, then `keydown` from the target out. UIKit still handles native editing.
- On iOS, macOS and Android, `keyup` runs at the element that heard the press, then at the elements around it. It comes once for each held key, also when a sheet covers that element, the focus moves or the app leaves the foreground. An action can therefore hide on `keyup` what it showed on `keydown`. If the element is gone by then, no action runs. On the web, `keyup` goes to the element that has the focus when the key comes up, and no `keyup` follows when the window loses the focus.
- Android sends the keys of a hardware keyboard to the focused text field, or to a focused `canvas` or `view` with `tabindex`. `keycapture` runs first, from the outside in, then `keydown` from that element out. A `canvas` or `view` needs its own `keydown` or `keyup`, and a field needs its own `keydown`, `keyup` or `keycapture` or a `keycapture` around it. A `keydown` around a field that has none does not run. A field’s action runs before the key edits the text, and `preventDefault()` does not keep the key from the field. The software keyboard sends no key from a field, so use `input` and `submit` there. TalkBack also sends the arrow keys to a [spinbutton](accessibility.md#build-a-stepper) that it adjusts. `exact check android` warns about each handler that never runs and lists every place that uses it.
- Linux sends `keydown` from the focused element out to the page or the open dialog, and to the page or dialog when nothing has the focus. An action that takes only the key's name and calls neither `preventDefault()` nor `stopPropagation()` keeps the key from the elements around it. Shift, Control, Alt or Meta alone calls the action too, and `code` is always empty.
- On Linux, `preventDefault()` stops the key's usual work, such as typing in a field, moving the focus or pressing a button. A password field, an open menu and text that an input method is composing send no key. Neither does an Escape that hides a hint, cancels a drag or leaves a full screen that the app asked for.
- `exact check linux` accepts `keyup` and `keycapture` too, but no window sends them. Use `keydown`, or `aria-keyshortcuts` on a button for a shortcut.
- In a Linux app with a `canvas` drawer, only a focused field sends `keydown`, for a key pressed without Control, Alt or Meta. Put the action on the field itself, because `exact check linux` refuses it on another element. `preventDefault()` does not keep the key from the field there. `exact check linux` also refuses `keydown` in an app with `worlds`.
- Windows sends `keydown` from the focused element out to the page, and to the page when nothing has the focus. A text field keeps the keys that it uses, such as letters, Backspace, Left and Right, and Enter when it has `submit`. Its `keydown` hears the others, such as Up and Down in an `input`, and Escape. A slider and a `select` keep their keys too. After the action, the key does its usual work, unless the action calls `preventDefault()`: Tab moves the focus, Enter and Space press a button, the arrow keys scroll and Escape closes a dialog. Windows sends no key for Shift, Control or Alt alone, for F10, or for a chord with Alt other than Alt with an arrow key. `code` is always empty. Use `stopPropagation()` to keep a key from reaching the page while allowing its usual work. `exact check windows` refuses `keyup` and `keycapture`. An action that takes only the key's name and calls neither command keeps the key from the elements around it.

Write `aria-keyshortcuts="Mod+K"` for Command+K on macOS, iOS and iPadOS and Control+K elsewhere. Use spaces to offer alternatives, as in `"Mod+K /"`. The other modifiers are `Control`, `Alt`, `Shift` and `Meta`. Keep `Control` and `Meta` out of a chord that uses `Mod`.

On the web, macOS, Linux, Windows and Android, a chord that types a character without Command or Control, such as `D` or `/`, does not press its button while a text field has the focus. A chord with Command or Control, such as `Mod+Enter` or `Mod+K`, does. On the web, a field keeps the chords that edit it: Command or Control with A, C, V, X, Y or Z, an arrow, Home, End, Page Up, Page Down, Backspace, Delete or Insert.

On iPhone and iPad, an arrow, Space or Return presses its button before the page scrolls. While a person edits a text field, these keys go to the field.

On iPhone and iPad, a button with `aria-keyshortcuts="Mod+Z"` is also the page's action for Shake to Undo. A shake shows the system's Undo alert with the button's label as its title, and Undo in the alert presses the button. A button with `Mod+Shift+Z` adds Redo to that alert. No alert appears while both buttons are disabled, or when the person has turned off Shake to Undo in Settings. While a person edits a text field, a shake offers to undo the typing instead. In the menu bar of an iPad, Edit > Undo and Edit > Redo show these labels and press these buttons.

On macOS, such a chord also does not press its button in these cases:

- An `iframe` or a module's web view has the focus.
- The button is in a closed popover or dialog and has no `-exact-menu`.

On macOS, a chord with Command or Control, such as `Mod+D`, can still press a button in a closed popover, unless a dialog without that popover is open.

On macOS, a dialog, an alert or a sheet has the keys while it is open, and the buttons on the page behind it do not hear them. A dialog on Linux does the same. A button in an open popover hears a key first, then a button behind the popover. A column with `inspector` is not a sheet, so both it and the page beside it hear their keys.

On Android, the shortcuts work with a hardware keyboard:

- A text field that has the focus keeps the keys that edit it, such as the arrows, Ctrl+A and Ctrl+Z. If it has `keydown`, the action also hears each chord that presses a button, before the button. A `canvas` or `view` with `keydown` that has the focus hears every key first.
- A button does not hear its shortcut while it is disabled, `inert`, in a closed dialog, or on a page that another page or a modal dialog covers.
- If an open popover and the page behind it use the same shortcut, the button in the popover hears it.
- Escape closes an open popover before it presses a button behind it. A popover with `popover="manual"` leaves Escape to the page.
- Holding the keys presses the button once.
- `Meta` in a chord is Ctrl. Android keeps the keyboard's own Meta key, and Meta+/ shows a list of the app's shortcuts with the buttons' labels.

A browser ignores the chord until `app.json` has `"web_shortcuts": {}`. `exact check web` warns when it is missing. `formatShortcut(chord)` shows the same chord in a menu or tooltip, also while the shortcut is off.

```text
button "Open" aria-keyshortcuts="Mod+Shift+O" title=formatShortcut("Mod+Shift+O")
```

The label reads `⇧⌘O` on macOS, iOS and iPadOS and `Ctrl+Shift+O` on Windows, Linux and Android. Pass one chord at a time. An invalid chord or a list gives `""`. On the web the published HTML leaves the label empty until the page starts and reads the reader’s platform. Set a `min-width` on a visible label to reserve its space.

[Declare editor shortcuts](../../@main/web/INTERACTIONS.md#declare-editor-shortcuts) lists the options of `web_shortcuts`, such as a chord without Command or Control that works while a person types. Apple hosts, Android, Linux, Windows and [terminal apps](platforms/terminal.md#add-keyboard-shortcuts) support button shortcuts. The Windows check refuses a shortcut if every chord in it uses `Meta`, `F10`, or `Alt` without an arrow key. Include a chord that Windows sends to the app, as in `aria-keyshortcuts="Mod+S"`.

### Press a button with a game controller

On the web, iOS, iPadOS, macOS and Linux, `aria-keyshortcuts` can also name the buttons of a game controller:

```contract
component Card:
  state good = 0
  state again = 0
  action pass:
    good = good + 1
  action fail:
    again = again + 1
  view:
    row gap=8:
      button "Again" aria-keyshortcuts="1 GamepadX GamepadDPadLeft" press=fail
      button "Good" aria-keyshortcuts="3 GamepadA GamepadDPadRight" press=pass
      text `${good} good, ${again} again`
```

By default a controller button presses the page's button once, when it goes down. It does nothing while the button is disabled, while a dialog without the button is open, or while a person edits a text field.

On iOS and macOS, put key handlers on the button itself to hear a hold. The controller sends its name to the handlers and skips `press`. A tap still uses `press`.

```contract
component App:
  state hint = false
  action show(key: string):
    hint = true
  action hide(key: string):
    hint = false
  action toggle:
    hint = !hint
  view:
    column:
      button "明日" aria-keyshortcuts="GamepadRightShoulder" keydown=show keyup=hide press=toggle
      if hint:
        text "あした"
```

Opening a sheet keeps the release with the original button. Disconnecting the controller or leaving the app releases the hold once. Removing the button discards its release.

- The face buttons are `GamepadA`, `GamepadB`, `GamepadX` and `GamepadY`, named as on an Xbox controller. The others are `GamepadDPadUp`, `GamepadDPadDown`, `GamepadDPadLeft`, `GamepadDPadRight`, `GamepadLeftShoulder`, `GamepadRightShoulder`, `GamepadLeftTrigger`, `GamepadRightTrigger`, `GamepadLeftThumbstick`, `GamepadRightThumbstick`, `GamepadMenu` and `GamepadView`. The thumbstick names mean a click on the stick.
- A name takes no modifier. If the value is computed, write each name in full in the source.
- On iOS and macOS, a small controller without sticks or triggers works with the buttons that it has. A controller in its keyboard mode sends keys, so name those keys.
- On the web, set `"web_shortcuts": {}` in `app.json`, as for a key. Write a key first, because a [tooltip that shows shortcuts](../../@main/web/INTERACTIONS.md#show-a-tooltip) shows the first one. A browser may hide a controller until someone uses it on the page. Only a controller with the standard layout works. Release a button held when the controller appears before pressing it again.
- On Linux, the face buttons of Sony and Nintendo controllers go by their place, so `GamepadA` is the lowest one. The app reads the controller from `/dev/input`, which a sandbox can close to it.
- A world in a `canvas` hears the controller as well.
- `exact check` refuses these names for Android, Windows and terminal apps when they stand in the attribute itself. A computed value does nothing there. Put the button in a file [for one platform](contract.md#use-another-file-on-one-platform).
- `formatShortcut` gives `""` for a controller button. The shortcuts do not read stick movement.

To show hints on standalone iOS, iPadOS, macOS and the web, run `exact module install gamepad` in the app directory. Read `gamepadShortcuts()` in the root component. It lists each available name once, up to 16 names. A hint stays visible until the last controller with that button disconnects. Connecting and disconnecting never press a button.

```contract
use gamepadShortcuts from "local/gamepad"

component App:
  resource shortcuts = gamepadShortcuts() as shape string[] else empty()
  derive pads = shortcuts.slice(0, 16)
  state grade = ""
  action good:
    grade = "Good"
  action easy:
    grade = "Easy"
  view:
    column:
      button (pads.includes("GamepadA") ? "A · Good" : "Good") aria-keyshortcuts="3 GamepadA" press=good
      button (pads.includes("GamepadB") ? "B · Easy" : "Easy") aria-keyshortcuts="4 GamepadB" press=easy
      text grade
```

On Apple devices the list includes controllers connected before launch. On the web it includes only the controllers the browser reports. On Linux the shortcuts work without the hints. Leave the module out of that build.

### Type into a canvas

A terminal or a game that draws its own text can take keys without a field. Give the `canvas` `tabindex=0` and a `keydown` action. A tap or `focus("id")` gives it the focus.

```contract
component Terminal:
  state typed = ""
  state typing = true
  action key(name: string, e: KeyboardEvent):
    typed = e.ctrlKey ? `${typed}^${name}` : `${typed}${name}`
  action toggle:
    typing = !typing
    focus("screen")
  view:
    column gap=8:
      canvas id="screen" tabindex=0 keydown=key inputmode=(typing ? "text" : "none") aria-label="Terminal" height=300
      button (typing ? "Hide keyboard" : "Show keyboard") press=toggle
      text typed
```

With `inputmode="text"`, a focused canvas on iOS or Android opens the software keyboard. With `"none"`, or without `inputmode`, only a hardware keyboard types into it. A software key sends `keydown` and then `keyup` at once. Changing the value opens or closes the keyboard and keeps the focus. On Android, a keyboard that was open when a sheet or another app covered the canvas opens again when the canvas is back in front. A canvas accepts no other value.

Each software key calls `keydown` once, with the character, `Enter` or `Backspace` as the key and an empty `code`. The keyboard does not correct, capitalize or replace what a person types, and Backspace always arrives. A held hardware key repeats with `repeat` set to `true`.

A page listening for `keydown` hears only finished characters. The canvas has no selection or paste menu. Use an `input` or a `textarea` for messages, names and any other text that people write in their own language.

- On Android, a [GPU surface](../../@main/contract/reference/docs/recipes/gpu-module.md#on-android) with `inputmode="text"` takes text on a tap without a page key handler. Its Rust drawer hears `Input::Edit` for composition, committed text and deletion. The keyboard uses the same inset as a field.
- `exact check` for the web and iOS refuses a `canvas` that nothing draws, such as the one above. Give it a `surface` from a [drawing module or a game](contract-grammar.md#media-and-embedded-content), or on iOS from the app's Rust data crate.
- On Windows, pressing a canvas declared in `surfaces` gives its Rust drawer the physical keys. The canvas can have `inputmode="text"`, `"none"` or a choice between them, as in the example above, and the drawer gets the same keys with each. `exact check windows` refuses an `inputmode` that reads its text from a state variable. Use an `input` for typing.
- Linux accepts only a literal `tabindex=0`, on a box such as a `view` or `column`, and refuses `tabindex` on a canvas. Use an `input` for typing there too. A canvas under [`surfaces` in `app.json`](../../@main/contract/reference/docs/recipes/gpu-module.md) takes the focus without `tabindex`: at a press, or when it appears and nothing else in the window has the focus. The Rust that draws it hears the keys, and a `keydown` action on the canvas does not run.
- On iOS, a tap or `focus("id")` gives the canvas the focus when the app's Rust data crate (`data/Cargo.toml`) draws it. A tap on a canvas under `surfaces` in `app.json` gives it the hardware keyboard, and the Rust that draws it [hears the keys](../../@main/contract/reference/docs/recipes/gpu-module.md#hear-fingers-the-mouse-and-keys). `focus("id")` does not reach that canvas, and the software keyboard never opens for it, whatever its `inputmode`. The canvas of a game passes `exact check ios`, but neither a tap nor `focus("id")` gives it the focus.
- On the web, a phone opens its keyboard only for a field. `exact check web` warns about a canvas that asks for it. A hardware keyboard works.
- On iOS and Android, a `view` with `tabindex=0` and `keydown` takes keys from a hardware keyboard in the same way. On iOS, it must not have a `press` or `role="separator"`. It never opens the software keyboard, so it takes no `inputmode`.
- On Windows and Linux, a `view` with `tabindex=0` hears `keydown` while it has the focus. `exact check linux` refuses that `keydown` in an app with a `canvas` drawer or `worlds`.
- On iOS and Android, a `canvas` or `view` with `tabindex=0` takes the focus with a `keyup` action alone too.
- On Android, Tab and Shift+Tab call `keydown` and then move the focus to the next text field, slider, button, link, `canvas` or box, unless the action calls `preventDefault()`. A terminal that uses Tab needs that call. Tab passes by a `canvas` or box with a negative `tabindex`, which `focus("id")` still reaches. The arrow keys never move the focus away. The element that Tab reaches has a ring until a touch.
- On Android, Back closes the software keyboard first and does not call `keydown`. The volume keys and other system keys do not call it either, and Android keeps every chord with Meta for itself. In a canvas that a game draws, the game gets each key first and `keydown` hears the ones that the game does not take.

## Dialogs, menus and sheets

A `dialog` opens with `command="show-modal"` on a button, or the `showModal("id")` action, and closes with `command="close"` or the `close("id")` action. Escape closes it too. `closedby="any"` lets a click outside close it as well. With `closedby="none"`, for example during a save, only the app's own buttons and actions close it. Its `close` event calls an action. An action can close a dialog and also leave the screen that holds it. Every host draws a dialog.

An iPhone shows a dialog as a sheet, as tall as its content until the screen is full. If the content can be taller, put all of it in one `scroll height="100%"` directly inside the `dialog`. To keep a title or a button in view, use `display="flex" flex-direction="column"` on the `dialog` and `flex=1 min-height=0` on the `scroll` between them. Leave out the dialog's own height so that the `scroll` can end above the keyboard.

A `background-color` on the `dialog` itself replaces the sheet with a box of your own. A browser centers that box, and an iPhone places it at the top left of the page. To center it on both, give it a place and a size:

```contract
component Menu:
  view:
    column:
      button "Open" commandfor="menu" command="show-modal"
      dialog id="menu" aria-label="Menu" position="absolute" inset=0 margin="auto" width="20rem" height="fit-content" background-color="-exact-secondary-background" border-radius=16 padding=20:
        text "Choose a view"
        button "Close" commandfor="menu" command="close"
```

On an iPhone this box lies inside the safe area. With `viewport-fit="cover"` on the app's root it lies in the whole window instead, so one of full height reaches under the status bar and the home indicator. To keep its content clear of them, write `padding-top="var(--exact-safe-area-inset-top)"` and `padding-bottom="var(--exact-safe-area-inset-bottom)"` on the `dialog`. Android shows the box as a sheet that ends below the status bar, where the top padding is 0. `env(safe-area-inset-top)` would leave a gap there.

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

The web draws the alert itself and shows the `aria-label` above the texts, unless the alert has a heading. Write the question once, as the `aria-label`, and it shows once on every platform. An alert gets a plain look in both themes. Once you style the `dialog`, its box and its buttons look as you write them.

Other platforms show their own alert. Styles on the `dialog` and its buttons change nothing there, so you can keep them for the web. A person can always close it: when an `if` hides every button, the alert gets the system's OK, or a tap beside it closes it.

By default, a closing button without `press` is Cancel. To run an action on Cancel, give that button `-exact-button-role="cancel"`:

```contract
component Rename:
  state draft = "Travel"
  state result = ""
  action save:
    result = draft
  action abandon:
    result = "Cancelled"
  view:
    column:
      text result
      button "Rename" commandfor="edit" command="show-modal"
      dialog id="edit" role="alertdialog" aria-label="Rename deck":
        input bind=draft aria-label="Name"
        button "Save" press=save commandfor="edit" command="close"
        button "Keep name" press=abandon -exact-button-role="cancel" commandfor="edit" command="close"
```

Put the button directly in the alert. Keep it enabled, leave off `destructive` and leave `cancel` off the dialog. Pressing **Keep name** or cancelling with Escape or Back runs `abandon` once. Saving or calling `close("edit")` skips it. For work after every dismissal, use the dialog's `close` event, as in [Confirm before removing a row](#confirm-before-removing-a-row).

A `dialog role="alertdialog"` with no question (a `text`, a labelled `input` or a checkbox), without exactly one Cancel, or with more than three buttons is a list of choices instead of an alert. iOS shows it as an action sheet and macOS as a sheet of buttons:

```contract
component Share:
  state sent = "Not sent"
  action send(way: string):
    sent = way
  view:
    column gap=8:
      button "Share" command="show-modal" commandfor="ways"
      dialog id="ways" role="alertdialog" aria-label="Share the note":
        button "Mail" press=send("Mail") commandfor="ways" command="close"
        button "Message" press=send("Message") commandfor="ways" command="close"
      text sent
```

If no button is titled Cancel, as here, iOS and macOS add the system's own. It runs the dialog's `cancel` action and then `close`. On iOS, a tap outside the sheet does the same. On macOS, Escape presses the added button. If a button is titled Cancel and has a `press`, a tap outside or Escape runs that `press`. The `cancel` action cannot keep the sheet open with `preventDefault()`, because the system has already closed it.

If you add an action while this sheet is open, iOS shows the sheet again with the new action before its Cancel.

On macOS, `-exact-severity="critical"` on the `dialog` adds the caution symbol to the alert. Keep it for an unexpected loss of data, such as quitting after a save that failed. A Delete that the person chose needs none, and `destructive=true` on its button is enough. iOS has no such symbol and shows the alert as usual. The other hosts refuse the word.

```contract
component Quit:
  action leave:
    close()
  view:
    column:
      button "Quit" command="show-modal" commandfor="lost"
      dialog id="lost" role="alertdialog" -exact-severity="critical" aria-label="Quit without saving?":
        text "The last save failed. Your changes since then are only in this window."
        button "Quit" press=leave destructive=true commandfor="lost" command="close"
        button "Cancel" commandfor="lost" command="close"
```

On macOS, an `image` in an alert takes the place of the app's icon. Use it where a picture tells two similar things apart, such as the covers of two editions, or show a symbol:

```contract
component Decks:
  state erased = false
  action erase:
    erased = true
  view:
    column:
      button "Erase" command="show-modal" commandfor="erase"
      dialog id="erase" role="alertdialog" aria-label="Erase the deck?":
        image "symbol:delete" alt=""
        text "This can't be undone."
        button "Erase" press=erase destructive=true commandfor="erase" command="close"
        button "Cancel" commandfor="erase" command="close"
```

macOS scales the picture to the icon's place, 64 points at its longest side. A picture that is still loading appears when it is ready, and the next alert without an `image` shows the app's icon again. An alert has room for one `image`, and a list of choices has none. The web draws it in the alert, and iOS leaves it out because its alerts have no place for one. `exact check` refuses it for Android, Linux and Windows.

On iOS, the actions of an open alert follow your state. A change of `disabled` and a new action at the end appear in place. If you rename, move or remove an action, iOS shows the alert again with the new actions. In an alert with an input that would close the keyboard, so there the old actions stay and the error log says why. Close such an alert before you change its actions.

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

On macOS and the web, put one `input type="checkbox" bind=suppress aria-label="Do not ask again"` directly inside the alert before its buttons. Keep it outside `if`, `match` and `for`. For conditional controls or other hosts, remove `role="alertdialog"` to use a plain `dialog`.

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

The Sort menu works on the web, iOS, macOS, Android and Linux. On iOS and macOS, the Sort button opens a native pull-down in the page body.

On iOS and macOS, set `-exact-menu-indicator="visible"` on a native page button that opens a `role="menu"` popover by its literal ID. A chevron follows the title and takes the button's one symbol slot. With `"hidden"` the chevron takes no space. Omit the attribute or use `"automatic"` for the platform default.

Keep the button horizontal. On iOS, `exact check` refuses a pull-down opener with its own `press` action. Put the action on the menu item instead.

To switch to an icon in a narrow row, use the same boolean for the indicator and the button's content. Make one `if` the button's only child, with the icon in one branch and the text in the other. You can negate the name with `!`. For a compound condition, derive a boolean first. Omit `-exact-sizing-titles` when the symbol changes. Give the button a name that works at either width.

```contract
component App:
  state compact = false
  state group = "Frequency"
  action pick(value: string):
    group = value
  action resize:
    compact = !compact
  view:
    column gap=8:
      button "Change width" press=resize
      button aria-label="Group by" popovertarget="choices" -exact-menu-indicator=(compact ? "hidden" : "visible"):
        if compact:
          image "symbol:sf/square.stack"
        else:
          text group
      column id="choices" popover="auto" role="menu":
        button "Frequency" press=pick("Frequency") popovertarget="choices" popovertargetaction="hide"
        button "Date" press=pick("Date") popovertarget="choices" popovertargetaction="hide"
```

On the web, press Enter or Down on Sort to open the menu at the first available item. Press Up to start at the last one. If you set `autofocus` on an item, it takes focus instead. If the items load later, the menu takes focus when an item becomes available.

For an iOS page menu, give the menu an ID that nothing else on the page has. The ID is constant or contains fixed text. Mount the menu once, wherever its openers are mounted: beside them, elsewhere on the page or around all pages. Set `popovertarget` on each button that opens it and omit `popovertargetaction` and event handlers. An opener can have its own background, border or glass, except in the page's navigation bar or bottom toolbar. Give each item a `press` action or a [dialog to open](#open-a-dialog-from-a-menu), and a text label. You can put one `symbol:` image before the label, as in `image "symbol:star"`, and a second `text` after it as a subtitle. The menu sets the size of the image. If the symbol adds meaning, give it a name, as in `image "symbol:star" alt="Favorite"`. On iOS the item's accessible name is then the symbol's name, followed by the item's text and any subtitle. Write `alt=""` for a decorative symbol. An `aria-label` on the item replaces the whole name.

Divide items with `hr` or [titled sections](#title-and-group-an-ios-menu). For more choices, [open a submenu](#open-a-submenu).

You can repeat the items with `for`. To show a checkmark beside the current choice, set `role="menuitemradio"` and bind `aria-checked` on each item. Choose Second, then reopen the menu to see the checkmark move.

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

Each row of a list can own a menu. Put the button and its menu in one box inside the loop, and build the menu's ID from fixed text and the row's item or index. In nested loops, use the item or index of every loop. If the list reorders while a menu is open, the menu stays with its row. If the row goes away, its choices do nothing.

```contract
component App:
  state saved = ""
  action save(id: string):
    saved = id
  view:
    column:
      for id in ["A", "B"] key=id:
        row:
          text id
          button "More" popovertarget=`menu-${id}`
          column id=`menu-${id}` popover="auto" role="menu":
            button "Save" press=save(id) popovertarget=`menu-${id}` popovertargetaction="hide"
      text saved
```

The rows of a list and a button can also share one menu. Name it in `contextPopover` on each row and in `popovertarget` on the button. The row's `contextmenu` action runs before the menu opens, so it can note which row the choice is for. On iOS, a link or button in a navigation bar or bottom toolbar cannot open this shared menu.

```contract
routes nav:
  home "/"
  detail "/detail"
component App:
  state aimed = "all"
  state last = ""
  action aim(id: string):
    aimed = id
  action move(list: string):
    last = `${aimed} to ${list}`
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          for id in ["A", "B"] key=id:
            link href="/detail" contextmenu=aim(id) contextPopover="move":
              text id
          button "Move" popovertarget="move"
          column id="move" popover="auto" role="menu":
            button "Inbox" press=move("Inbox") popovertarget="move" popovertargetaction="hide"
            button "Later" press=move("Later") popovertarget="move" popovertargetaction="hide"
          text last
```

- iOS also draws a native menu in a routed navigation bar (`header` `row role="group"` inside a `navigationKey`).
- A long-press menu is the same column, named by `contextPopover` on the element, with a `contextmenu` action. The web, macOS, Linux and Android draw it on elements, and iOS draws it on routed `link` elements and on [tabs](#open-a-menu-from-a-tab). On macOS a Control-click opens it as a right click does. On Linux the Menu key and Shift+F10 open it for the element that has the keyboard focus or the closest one around it.
- A button can act on a tap and open a menu on a hold. Keep its `press` action and name the menu in `contextPopover`, without `contextmenu`: `button "Back" press=previous contextPopover="history"`. On iOS this works in a routed `header` and in the page, and on Android wherever the button is. On the web, macOS and Linux a right click opens the menu.
- Write `modal` on a route to open a [sheet](navigation.md#sheets) on the web, iOS, macOS and Android. `contract vocab modal` shows one.

### Preview a link above its iOS menu

On iOS, a long press on a routed `link` can show a short text preview above the menu. Put one `button` with `appearance="none"` and `contextPreview=true` directly inside the menu, and the preview's text inside that button. A tap on the preview runs the button's `press` action.

```contract
type Page = { platform: string }

routes nav:
  home "/"
  detail "/words/:word"

component App:
  resource page = exactPage() as shape Page
  state aimed = ""
  action aim(word: string):
    aimed = word
  action open(word: string):
    nav = push(nav, path("detail", word))
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          link href="/words/lake" contextmenu=aim("lake") contextPopover="wordMenu":
            text "Lake"
          column id="wordMenu" popover="auto" role="menu":
            if page.platform == "ios":
              button appearance="none" contextPreview=true press=open(aimed):
                WordPreview(word=aimed)
            button press=open(aimed) popovertarget="wordMenu" popovertargetaction="hide":
              text "Open"

component WordPreview:
  props:
    word: string
  view:
    column:
      text `${word} · /leɪk/`
      text "We swam in the lake."
```

- Open the menu only from routed `link` elements in the page that have `contextmenu` and `contextPopover`. `exact check ios` refuses the preview if a button also opens the menu.
- Give the preview button a `press` action and no `popovertarget`. The menu also needs at least one ordinary row, such as **Open** here.
- Put only text in the preview, directly or in boxes and components. It appears in the system's body font without your styles. Move other actions into ordinary rows.
- Keep the `if page.platform == "ios":` in an app that also runs elsewhere. It [leaves the button out of other builds](contract.md#use-another-file-on-one-platform). The web and Linux refuse `contextPreview`, and macOS and Android accept it but show no preview. Windows refuses `contextPopover` itself.
- iOS refuses a preview button under an `if` that reads the app's state.

### Open a menu from a tab

A tab of a [native tab bar or sidebar](navigation.md#tabs) keeps its `press` action and names a menu in `contextPopover`:

```contract
routes nav:
  tab library "/" Library
  tab review "/review" Review

component App:
  state result = ""
  action pick(name: string):
    nav = select(nav, name)
  action settings:
    result = "Review settings"
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%" display="flex" flex-direction="column":
      text result
      column flex=1 min-height=0 position="relative":
        outlet
      column id="options" popover="auto" role="menu":
        button "Settings" press=settings popovertarget="options" popovertargetaction="hide"
      row role="tablist" toolbarPlacement="sidebar-adaptable":
        button role="tab" aria-controls="panel-library" aria-selected=(nav.tab == "library") press=pick("library"):
          image "symbol:book"
          text "Library"
        button role="tab" aria-controls="panel-review" aria-selected=(nav.tab == "review") press=pick("review") contextPopover="options":
          image "symbol:star"
          text "Review"

component Library:
  view:
    text "Library"

component Review:
  view:
    text "Review"
```

A long press on **Review**, or a secondary click on an iPad with a pointer, opens the menu. In the sidebar of a Mac window a right click or a Control-click does. The selected tab stays. A tap or a click opens the tab as before.

A `contextmenu` action on the tab runs before its menu opens. It also runs on a tab without a menu. `offsetX` and `offsetY` count from the corner of the tab in the bar or in the sidebar.

On iOS 16 the native tab bar opens no menu and runs no `contextmenu` action because UIKit does not report tab positions. `exact check ios` warns about these tabs until you set `host.ios.minimumOS` to `"17.0"` or later. A tab list drawn with `appearance="none"` can still open a menu. The **More** button and the tabs it lists have no tab menu.

### Open a submenu

To open a second menu from an item, name that menu in the item's `popovertarget` and leave out `press` and `popovertargetaction`. Put the second menu beside the first or inside it. Its items hide the first menu, which closes both.

```contract
component Card:
  state deck = "none"
  action move(name: string):
    deck = name
  view:
    column gap=8:
      button "Actions" popovertarget="card-menu"
      column id="card-menu" popover="auto" role="menu":
        button popovertarget="deck-menu":
          image "symbol:bookmark"
          text "Move to deck"
      column id="deck-menu" popover="auto" role="menu":
        button "Core" press=move("core") popovertarget="card-menu" popovertargetaction="hide"
        button "Travel" press=move("travel") popovertarget="card-menu" popovertargetaction="hide"
      text `Deck: ${deck}`
```

Submenus work on the web, iOS, macOS and Linux. On iOS the item takes one text label after an optional `symbol:` image and no subtitle, and a submenu cannot open another. When a page button opens an iOS menu, an open submenu shows changes to its items and closes if its opener becomes disabled.

In a native menu on iOS or macOS, you can also put independent action buttons directly in a `row role="group" aria-label="Text size"`. The row becomes a submenu named **Text size**. On macOS this works in context menus, at the top level of a status item menu, in menus opened from the menu bar and in a page button’s native pull-down.

In a Mac document window, a page button opens a native pull-down when a click outside dismisses the menu and every visible item and submenu fits a native menu. The items stay as they were when the menu opened. The button opens a popover if the menu includes other content such as a `text` between items, if a submenu cannot open or if the button is in a sheet or popover. For a submenu in a popover, use the two menus above.

### Open a dialog from a menu

An item with `commandfor` and `command="show-modal"` closes the menu and opens the dialog of that `id`. It needs no `popovertarget` and no `press` action. If you add `press`, the action runs too, and the dialog shows the state that it leaves.

```contract
component App:
  state deleted = false
  action remove:
    deleted = true
  view:
    column gap=8:
      button "Options" popovertarget="item-menu"
      column id="item-menu" popover="auto" role="menu":
        button "Delete" commandfor="confirm-delete" command="show-modal" destructive=true
      dialog id="confirm-delete" role="alertdialog" aria-label="Delete this item?":
        button "Cancel" commandfor="confirm-delete" command="close"
        button "Delete" press=remove commandfor="confirm-delete" command="close" destructive=true
      text (deleted ? "Deleted" : "Kept")
```

This works in the menus of the web, iOS, macOS, Android and Linux. If the app decides whether to ask, call `showModal("confirm-delete")` in the item's `press` action instead, and close the menu with `popovertarget` and `popovertargetaction="hide"`.

### Keep an iOS menu open for several choices

On iOS, a menu of filters can stay open while a person turns several on or off. Give the item `role="menuitemcheckbox"` or `role="menuitemradio"`, `aria-checked` and `press`, and leave out both `popovertarget` and `popovertargetaction`:

```contract
component App:
  state unseen = false
  state learning = false
  action toggleUnseen:
    unseen = !unseen
  action toggleLearning:
    learning = !learning
  action clear:
    unseen = false
    learning = false
  view:
    column:
      button "Filters" popovertarget="filters"
      column id="filters" popover="auto" role="menu":
        button "Unseen" role="menuitemcheckbox" aria-checked=unseen press=toggleUnseen
        button "Learning" role="menuitemcheckbox" aria-checked=learning press=toggleLearning
        button "Reset" press=clear popovertarget="filters" popovertargetaction="hide"
```

On iOS, the checkmark follows the state after each tap. Reset closes the menu, and so does a tap outside it.

- On iOS this works at the top level of a menu, including its sections, when a page button opens the menu with `popovertarget`. In a submenu, a navigation bar's menu, a tab's menu or a menu named by `contextPopover`, give each item `popovertargetaction="hide"` with the menu's ID in `popovertarget`.
- On macOS this example passes `exact check macos`, but its menu closes after each choice. A context menu, the menu of a status item and their submenus close too, and there `exact check macos` refuses a checkable item without `popovertarget`. Give it the same two attributes.
- To keep the choices open on macOS, use an ordinary `popover="auto"` without `role="menu"`, opened by a page button. Fill it with checkbox buttons, such as `button "Unseen" role="checkbox" aria-checked=unseen press=toggleUnseen`.

### Title and group an iOS menu

On iOS, the `aria-label` of a menu is the title above its rows. A `column role="group"` inside the menu is a section with its own title:

```contract
component Library:
  state by = "title"
  action sort(v: string):
    by = v
  view:
    column gap=8:
      button "Sort" popovertarget="sort-books" menuOrder="fixed"
      column id="sort-books" popover="auto" role="menu" aria-label="Sort books":
        column role="group" aria-labelledby="sort-library":
          text "Library" id="sort-library"
          button "Title" press=sort("title") popovertarget="sort-books" popovertargetaction="hide"
          button "Date" press=sort("date") popovertarget="sort-books" popovertargetaction="hide"
      text `Sorted by ${by}`
```

- Name a section with `aria-labelledby` and a `text` inside it, as here. iOS shows that text as the section title. The web, Android and Mac popovers draw it above the rows. You can also omit the `text` and put `aria-label` on the column. iOS still shows the title. On macOS 14 and later, context menus, menus opened from the menu bar and a page button’s native pull-down also show that label as a section title. A status item menu omits it.
- Put only items, `hr` separators and the naming text in a section. iOS refuses any other text there, and a group inside another group.
- Set `menuOrder` on the button or link that opens the menu. `"fixed"` keeps the rows as written and `"priority"` puts the first row nearest the finger. `"automatic"`, the default, lets iOS choose.

The web, macOS and Android ignore `menuOrder` and keep the written order. Linux refuses `menuOrder` and `aria-labelledby`. For that host, leave out `menuOrder` and name the group with `aria-label` instead of `aria-labelledby` and the `text`, which shows no title there. Windows refuses this menu because it opens only status menus.

### Show menu choices as a row of symbols

On iOS 17 and later, a `row role="group"` of two or more `menuitemradio` buttons becomes a row of symbols in a native menu. Give each button a `symbol:` image and a text:

```contract
component App:
  state align = "left"
  action pick(value: string):
    align = value
  view:
    column:
      button "Format" popovertarget="format"
      column id="format" popover="auto" role="menu":
        row role="group" aria-label="Alignment":
          button role="menuitemradio" aria-checked=(align == "left") press=pick("left") popovertarget="format" popovertargetaction="hide":
            image "symbol:sf/text.alignleft" alt=""
            text "Left"
          button role="menuitemradio" aria-checked=(align == "center") press=pick("center") popovertarget="format" popovertargetaction="hide":
            image "symbol:sf/text.aligncenter" alt=""
            text "Center"
        button "Reset" press=pick("left") popovertarget="format" popovertargetaction="hide"
```

- Keep other actions, such as Reset, outside the group. With another kind of item in the group, its choices are ordinary rows.
- The choices are also ordinary rows with their texts if a symbol is missing, on an earlier iOS version, or in a `column role="group"`.
- On macOS 14 and later, the same group becomes a row of symbols in a page button’s native pull-down, as above, in a context menu (`contextPopover`) and in a status item menu (`-exact-menu="status"`). When a page button opens [a popover instead of a pull-down](#open-a-submenu), it shows the group as page content.
- `exact check` refuses these two `symbol:sf/` names on the web and Linux, and Android leaves them blank. For an app that also ships on those hosts, use a [role or an icon of your own](styles.md#icons-and-symbols). Windows refuses this menu because it opens only status menus.

### A menu on selectable text

On macOS and the web, let the reader select one character and save the whole sentence. On Android, a right click opens the same menu but clears the selection. Pass the sentence ID to `contextmenu` and name the menu in `contextPopover`.

```contract
component App:
  state target = ""
  state saved = ""
  action aim(id: string):
    target = id
  action save:
    saved = target
  view:
    column:
      text "今日も本を読む。" user-select="text" contextmenu=aim("first") contextPopover="actions"
      column id="actions" popover="auto" role="menu":
        button "Save sentence" press=save popovertarget="actions" popovertargetaction="hide"
      text saved
```

Select 本 and right-click it. **Save sentence** saves `"first"`. On macOS, a right-click or Control-click anywhere in the paragraph keeps 本 selected while the menu is open and after it closes. Press ⌘C or choose **Edit ▸ Copy** to copy 本.

An element with a `contextmenu` action can lie inside another one. Only the action closest to the pointer runs, and the closest `contextPopover` names the menu. A paragraph can therefore say which sentence it is while a row around it holds the menu.

Without a bound menu, macOS runs the `contextmenu` action of the text itself and offers the system text menu with Look Up and Translate. What the reader has selected in the paragraph stays selected, and the menu is for that text. To suppress that menu, call `preventDefault()` before any branch in the action. AppKit needs the decision before the action can run, even when you name a popover that might be absent.

On macOS, selectable text without a `contextmenu` action of its own runs the closest one around it, such as that of its row. Selectable text without a `contextPopover` of its own opens the closest menu named around it. When the action comes from an element around the text, the system text menu stays closed, even without a bound menu or `preventDefault()`. When neither the text nor anything around it has an action or a bound menu, the system text menu opens.

On Linux, a right click on selectable text runs the closest `contextmenu` action and opens the bound menu. Without a bound menu, the text menu with **Copy** opens for the selected words, unless the action calls `preventDefault()`. A text field keeps its own edit menu unless the field itself has a `contextmenu` action or names a menu. An app with live activities, signed updates, server regions or a game cannot use `contextmenu` or `contextPopover`. Put the actions on buttons there. An app with [live Rust queries](rust-data.md#live-queries) needs presenters that you install with the `context-menus` Cargo feature.

On iOS, a long press on selectable text opens the text selection menu. Keep `user-select="text"` and put **Save sentence** on a separate button. On any other element, a long press or the secondary button of a trackpad runs the nearest `contextmenu` action. It does not press a button under the finger. As in a browser, a long press gives `button` -1, `buttons` 0 and `pointerType` `"touch"`.

On Android, a long press runs the closest `contextmenu` action, with the same numbers as on iOS, and opens the closest menu at the finger. It does not press a button under the finger. A scroll that begins first ends it. A right click does the same without the wait. Selectable text and an element with a `long-press(…)` gesture keep their own long press, and there only a right click opens the menu. TalkBack offers the long press under **Actions**, with the menu's `aria-label` as its name. A menu opened from TalkBack stands at the middle of the element. The Menu key and Shift+F10 open nothing, because buttons and rows cannot hold the keyboard focus on Android.

### Add an action to the selection menu

On iOS and macOS, `-exact-menu="selection"` adds a button to the menu that the system shows for selected text in a field. The button also stays in the page:

```contract
component App:
  state word = "library"
  state asked = ""
  action ask(range: TextRange):
    asked = `${range.start} to ${range.end}`
  view:
    column gap=8:
      input id="word" bind=word aria-label="Word"
      button "Look Up" aria-controls="word" -exact-menu="selection" press=ask
      text asked
```

- Write the button directly after its `input` or `textarea`. Give the field a literal `id` and name it in the button's `aria-controls`. Several buttons can follow one field.
- The menu offers the action for one unbroken selection while no input method is composing text. Choosing it does nothing if the text or the selection has changed since the menu opened.
- The action can take the selection as a `TextRange`, with `start` and `end`, and [replace that text later](contract-grammar.md#replace-a-range-later). A press on the button in the page gives the field's current selection, which can be empty.
- Search fields, password fields, an `input` with `multiple` and an `input` whose `type` is not a literal cannot have a selection action. Put an ordinary button beside them.

To show the action in that menu alone, write `selection only`, as in `button "Look Up" aria-controls="word" -exact-menu="selection only" press=ask`:

- The page has no button and no gap for it. Tab and VoiceOver do not find one there.
- A shortcut in the button's `aria-keyshortcuts` still runs the action.
- To leave the action out of the menu, give the button a `display` that is `"none"` at the time. Its shortcut does nothing then. Any other value brings the action back. The field keeps its focus, selection and Undo history.
- To dim the action in the menu instead, set `disabled`.
- An `if` around the button alone is refused, because the field has to come directly before it.

This card offers **Edit Reading** only while the selection stays inside the first two characters, 東京:

```contract
component App:
  state line = "東京に行く"
  state last = 0
  state asked = ""
  action select(e: InputEvent):
    last = e.selectionEnd
  action ask(range: TextRange):
    asked = `${range.start} to ${range.end}`
  view:
    column gap=8:
      textarea id="line" bind=line selectionchange=select aria-label="Line"
      button "Edit Reading" aria-controls="line" -exact-menu="selection only" display=(last <= 2 ? "flex" : "none") press=ask
      text asked
```

With `-exact-menu="selection"`, a button that `display="none"` hides is not in the menu either.

The web, Android, Linux and Windows refuse both values. For an app that also runs there, put the field and its button under `if page.platform == "ios" || page.platform == "macos":`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md), and a field with an ordinary button in the `else`. A build for each platform has only its own branch. An action that takes a `TextRange` goes with the branch if nothing else in the app starts it.

### External links on macOS

On macOS, a link to a website or a `mailto:` address has the usual Mac link actions without a menu of your own:

- A middle click opens a website link. It does nothing on a `mailto:` link.
- Dragging the link into another app drops its full URL, including `mailto:` for an email link.
- A right-click or Control-click offers **Copy Link**, or **Copy Email Address** for a `mailto:` link. The copied email address leaves out the subject and other headers.

A link with `draggable=true` and a `dataTransfer` [drags that data](#drag-and-drop) instead of its URL. A link that handles `pan`, `pointerdown`, `pointermove` or `pointerup` keeps that gesture and does not start a URL drag.

If the link or an element around it handles `contextmenu`, that handler replaces the copy command. In a sheet, a link still shows the copy command and the handler does not run.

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

A [hint that `interestfor` names](../../@main/web/INTERACTIONS.md#show-a-tooltip) is an exception. On iOS it can be inside a `for` or an `if`, unless a button or an action also opens it there. It still needs a literal `id`. iOS does not show it on hover. With `aria-describedby`, VoiceOver reads its text as the control's hint.

| `popover` | A press outside | Use it for |
| --- | --- | --- |
| `auto` | Closes it | Details, pickers and menus |
| `manual` | Leaves it open | A message that stays until you close it |

For content that can be taller than the panel, set a limit such as `max-height=320` on the popover. The panel then scrolls, and the page behind it keeps its layout. To cut the content off instead, add `overflow="hidden"`.

On the web, iOS and macOS, an action can open and close a popover too. `showPopover("details", source="details-button")` opens it beside the element with that `id`, and `hidePopover("details")` closes it. `togglePopover` opens a closed popover and closes an open one. On iOS, the `source` also needs a constant `id` outside any `for` or `if`.

On the web, iOS, macOS and Android, a `dialog` with `popover` can open two ways. If you open it with `showModal` or `command="show-modal"`, popover commands leave it open. If you open it as a popover, `close(id)`, `command="close"` and `command="request-close"` leave it open. Use `command="hide-popover"` or `popovertargetaction="hide"` to dismiss it. Dismissing a popover fires neither `cancel` nor `close`.

**Point at a word in an image or a native view.** On iOS, iPadOS and macOS, pass `sourceRect` to `showPopover` or `togglePopover` with the ID of the view in `source`. Measure the rectangle in points from the view's top left, with y increasing downwards. A web page in an `iframe` works too.

```contract
component App:
  state entry = ""
  action define(word: string, x: number, y: number):
    entry = word
    showPopover("definition", source="page", sourceRect=DOMRect(x=x, y=y, width=48, height=20))
  view:
    column:
      box id="page" height=300:
        button "Define" press=define("tide", 40, 120)
      column id="definition" popover="auto":
        text entry
```

The arrow follows the visible part of the rectangle when a sidebar or the window changes size. If the view scrolls its own content, call `showPopover` again with the new rectangle. The panel moves without closing. A compact iOS window shows a sheet.

A rectangle must be finite, have positive width and height and be visible at least in part. Otherwise the panel stays closed. If a resize hides the rectangle while the panel is open, it keeps its last position until the rectangle reappears. Removing the source or making it inert closes the panel.

**Point at words in a text field.** On iOS, iPadOS and macOS, pass `selectionStart` and `selectionEnd` to `showPopover` with the ID of an `input` or `textarea` in `source`. Offsets 4 through 7 cover "tide". Pass 8 as the end, just past the last letter.

```contract
component App:
  action point:
    showPopover("reading", source="sentence", selectionStart=4, selectionEnd=8)
  view:
    column:
      textarea id="sentence" aria-label="Sentence" value="The tide is low"
      button "Point" press=point
      column id="reading" popover="auto":
        text "Reading"
```

- The offsets count UTF-16 units from zero and must be whole numbers. The start must be less than the end, and the end can be at most the length of the text. Neither offset can split a surrogate pair, such as the two units of 😀.
- The field needs a unique constant `id` outside any `for`. On iOS it must also be outside any `if`. Password and search fields, Markdown fields and fields with `atoms` are refused.
- The arrow follows the first visible part of the range as the text scrolls or wraps. If the range becomes invalid or scrolls entirely out of view, the panel closes. It cannot open while the range is invalid or hidden.
- `togglePopover` does not take the offsets.
- The web, Android, Linux and Windows refuse the offsets. On the web, keep `source` and leave the offsets out. On Android, open the panel from a button with `popovertarget`.

**Appearance.** Without a `background`, `border` or `box-shadow` of its own, the panel gets the platform's look: the browser's default, a bubble with an arrow on iOS, an `NSPopover` on macOS, and a rounded panel on Android. Set your own to replace it. On iOS and iPadOS, a `manual` popover with a background stays where the layout puts it, which suits a banner. A banner cannot take `sourceRect`. Remove the background from the popover itself to give it an arrow.

**Anchor a calendar to the whole field.** Give the field an `anchor-name` and use the same `position-anchor` on the popover. The button still opens and closes it. This works on the web, iOS, macOS and Android, and for menus on Linux. Windows refuses both names.

```contract
component App:
  state date = ""
  view:
    column:
      row anchor-name="--field":
        input bind=date aria-label="Date"
        button "Choose" popovertarget="calendar"
      column id="calendar" popover="auto" position-anchor="--field" position-area="block-end span-inline-end" margin=0:
        text "Calendar"
```

Use one literal name starting with `--` on each side. The compiler checks that the name exists. Inside a `for`, wrap each field and its popover in one row or column. The popover looks there first, then outside that iteration. If the named box is off screen when the calendar opens, the button takes its place. On iOS, macOS, Linux and Android, an open popover also moves to the button when the box leaves the page. If the button does not show either, an Apple or Android panel moves to the middle of the window. An iOS menu always opens from its button, because UIKit chooses its place. On macOS, a page button’s [native pull-down](#open-a-submenu) also ignores `position-anchor`. It opens below the button, or above it if there is too little room below. Development builds for the web log a missing anchor.

On iOS, add `navigationDetent="auto"` to a named popover to let it open as a standard sheet in a compact window. For example, write `column id="word" popover="auto" position-area="inline-end" navigationDetent="auto":` for a definition. When the window widens, the same definition returns to its anchor. To choose the sheet heights, use `navigationDetent="medium large"`. For a palette that should stay a popover at every width, omit `navigationDetent` and anchor it to the whole element.

**Position.** Use `position-area="inline-end"` to open a definition beside a word on the web, iPad and Mac. It prefers the right in a left-to-right layout and the left in a right-to-left layout. Use `position-area="right"` to keep the same preference in both. An Apple popover reads the [preferred side](contract-grammar.md#popover-position-area) each time it opens, so you can switch sides with `position-area=(right ? "right" : "left")`. If the panel won’t fit there, it tries the opposite side, then lets the system choose. On Mac the panel can extend beyond the window to the edge of the screen. A panel that adapts to a sheet in a compact window keeps its sheet placement. Android reads both words of `position-area`, which must be a literal. A panel with only a `position-anchor` opens below the box, and one with neither attribute in the middle of the screen. A `role="alertdialog"` popover is always there, as a system alert, and takes no `position-anchor`.

On the web, use `position-try-fallbacks="flip-block, flip-inline"` to allow both flips. Native hosts refuse `position-try-fallbacks`. Apple popovers already try the opposite side automatically.

`exact test` keeps a popover's content in the page while it is closed, so a test cannot check that one closed.

## Scrolling

On iOS and the web, `scroll-behavior="smooth"` on a `scroll` animates changes to
`scrollLeft` and `scrollTop`. The initial position and `"auto"` apply the offset
immediately, as Reduce Motion does on iOS. To reveal a mounted date by its id,
call `scrollIntoView("week-2", block="nearest", inline="start", behavior="smooth")`.

In a right-to-left layout, a sideways `scroll` starts at its right edge and continues to the left. `scrollLeft` is 0 at the start and counts down, as in a browser: `scrollLeft=(-240)` opens 240 pixels further on. A `scroll` action receives the same values. Content that arrives later leaves the reader in place.

When a keyed row arrives, leaves or changes height above the top edge of a vertical `scroll`, what the person reads stays in place on iOS, Android and the web, in Safari from version 27. On iOS and Android this needs a scroll at rest: during a drag or a glide the rows move. A reader at the very start sees the new row. macOS, Linux and Windows keep the distance from the top instead, so there the rows move by the height of the new one. On macOS, use a [virtualized list](#long-and-grouped-lists).

A browser scrolls a page that is taller than its window. On iOS, Android and macOS the page stays still, so put one that can grow in `scroll width="100%" height="100%":`. `exact check ios`, `android` or `macos` warns when a `for` can make a page taller than its window and nothing around it scrolls. Ignore the warning if the rows always fit the smallest window. A list that ends in `.slice(0, 5)`, or fewer, has no warning.

A `scroll` element scrolls its content. Its `scroll` event calls an action with the horizontal and vertical offsets, and `scrollend` fires when scrolling stops, except on Linux and Windows. `scrollIntoView("id")` scrolls an element into view.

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

- Every host except Windows sends `scroll`. Windows refuses both `scroll` and `scrollend`. To load more rows there, use `reachend` on a [virtualized list](#long-and-grouped-lists).
- On Linux, `scrollend` does not wait until scrolling stops. With a `scroll` action on the same element, it runs on each offset change. Without one it can miss the movement, so bind both. An app that shows a [module's view](../../@main/modules/AUTHORING.md#build-a-widget) gets no `scrollend` there.
- On iOS, macOS, Android and Linux, a virtualized list reports movement along its list axis. For other scrollers, `scroll` follows the only axis that can scroll. If the content can scroll both ways, the action receives [one offset and zero for the other](geometry.md#is-there-more-below).
- `scroll` runs each time the reported position changes, whatever moved it: a finger, `scrollIntoView`, content that became too short, or rows that changed height above the visible ones in a virtualized list. A page that comes back at the position it had sends nothing. To react to a person alone, see [Follow until a person scrolls](#follow-until-a-person-scrolls).
- Use `scrollIntoView("end")` for the last element in this example. For a virtualized row, use `scrollIntoView("list-id", key)`. Windows refuses the keyed form. The Android presenter handles both. Without `block` and `inline`, the element's top moves to the top of its scroller, and a sideways scroller moves only as far as it must. On Linux, `behavior="smooth"` animates the element form, and the keyed form moves at once. An app that draws its own Wayland window ignores `inline` and `behavior`. Windows always moves at once.
- When two screens that stay mounted use the same `id`, `scrollIntoView` takes the one on the open screen.
- A `testId` does not replace the `id`, except on Linux and Windows. `exact check` warns when `scrollIntoView`, `focus` or `showModal` names an `id` that nothing in the app has.
- If no element on the screen has the `id`, nothing moves. A development build says so on the web in the browser console, on macOS in the terminal and on iOS in the device log.
- Only standalone iOS and macOS apps support `flashScrollIndicators`. Call `flashScrollIndicators("details")` in the action that expands the content of `scroll id="details"`. After layout, the system decides how to show the indicators. The command leaves the offset unchanged and sends no `scrollend`. It does nothing if the content fits or the relevant indicators are hidden.
- On iPhone, in an app without a `canvas` drawer, tapping the status bar scrolls one `scroll`, `list` or `textarea` of the page to the top. To choose it, set [`navigationScroll`](navigation.md#what-a-header-becomes) on the route's outer element to the `id` of a `scroll` or `list`. If the route names none, or the named one is hidden or its content fits, the tap goes to the visible one with the tallest box whose content overflows vertically. A `textarea` moves only if no visible `scroll` or `list` can scroll vertically.
- `scrollBy("id", x, y)` moves one scroller by a distance and stops at its ends. A person's fling on it stops, and the scrollers inside it stay where they are. It works on the web, iOS, Android, macOS, Linux and Windows.
- On iOS, Android, macOS, Linux and Windows, `scrollBy(x, y)` without an `id` moves the `scroll document` of the open screen. A screen without one moves nothing, and the host logs why in development builds and in all Linux builds, but not on Windows. A scroller that is `inert` or under another screen stays where it is, also when `scrollBy` names it. On the web, `scrollBy(x, y)` without an `id` moves the page itself and leaves the scrollers inside it alone. An app that another page embeds names a scroller of its own, unless it is built with `--history document`.
- On iOS and macOS, both forms work in apps with a local or account collection. Canvas on iOS refuses the two-argument form.
- On every host, [`scrollMetrics("id")`](geometry.md#is-there-more-below) tells an action where a scroller is and how much it holds.
- On iOS, the vertical offset of a `scroll` goes below 0 while the content bounces at the top and past the end while it bounces at the bottom. For a value that must stay in range, such as a progress bar, clamp it: `max(0, min(y, e.scrollHeight - e.clientHeight))`, where `e` is the action's [`ScrollEvent`](contract-grammar.md#scrolling-and-layout).
- There is no `scrollTo`.

A helper can move the page without knowing its scroller’s `id`. Here each press moves the page down 120 points until it reaches the end. The button stays in place.

```contract
component App:
  action down:
    scrollBy(0, 120)
  view:
    column:
      button "Down" press=down
      scroll document height=300:
        for i in range(10) key=i:
          text `Row ${i}` height=100 flex-shrink=0
```

On macOS, scrollbars follow the system setting. A legacy scrollbar takes space away from the rows. To keep the full width of a compact pane, write `scroll height=300 -exact-scroller-style="overlay"`. Omit the attribute or set it to `"system"` to follow the system again.

To test either layout, launch the development app’s executable with `--exact-scroller-style legacy` or `--exact-scroller-style overlay`. Use `--exact-scroller-style system` to test the system preference even on a view that requests overlays. The argument applies to every window, including views mounted later. Taking a snapshot keeps the same style.

On iOS, a right safe area can put the vertical scroll indicator over the last column of data. To draw it at the window edge, set `viewport-fit="cover"` on the root. Put `padding-right="env(safe-area-inset-right)"` and `overflow-x="hidden"` on the `scroll` itself. The padding narrows the rows while the scroll view, its document and its touch area span the window.

With `screen` from [`exactViewport()`](styles.md), set `-exact-scroll-indicator-adjustment=(screen.safeAreaRight > 0 ? "none" : "auto")` on that scroller. This restores automatic adjustment when the right inset disappears. While adjustment is off, supply any clearance you need for both tracks with `-exact-scroll-vertical-indicator-insets` and `-exact-scroll-horizontal-indicator-insets`.

### Center a short answer and keep the first line in reach

Write `justify-content="safe center"` on the `scroll`. It centers the content while it fits, and starts it at the top once it is taller than the card.

```contract
component App:
  view:
    scroll display="flex" flex-direction="column" height=300 justify-content="safe center":
      column flex-shrink=0:
        text "A short answer" font="-exact-body"
```

`flex-shrink=0` keeps the column at its full height. If an explanation or a [larger font](styles.md#font-sizes) makes the column taller than the card, you can scroll from its first line to its last. The answer centers again as soon as it fits. Plain `center` can put the first line above the scrollable area.

`justify-content`, `align-items`, `align-self`, `align-content` and `justify-items` take `safe` before `center`, `end`, `flex-end`, `start` and `flex-start`. They take `unsafe` too, which lets the content pass the start edge.

### Keep the last row and scroll indicator above a bottom bar on iOS

Let the rows scroll behind the bar. Measure the bar with [`exactGeometry`](geometry.md) and bind both bottom insets to its height. The content inset lets the last row scroll clear of the bar. The indicator inset shortens the track by the same amount.

A standalone iOS app names the `edge` data and the `scroll-edge-bar` hatch in `app.json`. On iOS 26 and later, UIKit draws the scroll edge at the panel. The [route](navigation.md) names the list with `navigationScroll="books"`. Keep the panel outside that list in the same pane.

```json app.json
{
  "app": { "id": "com.example.library", "name": "Library" },
  "data": ["edge"],
  "hatches": { "scroll-edge-bar": ["ios"] }
}
```

```contract
type Size = { height: number }
type Panel = { size: Size? }

routes nav:
  library "/"

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationScroll="books" position="absolute" inset=0:
          header:
            h1 "Library"
          Library()

component Library:
  resource review = exactGeometry("review") as shape Panel
  derive depth = match review.size { case some(s) => s.height, case none => 0 }
  derive margin = `0 0 ${depth}px`
  view:
    column position="relative" height="100%" interactive-widget="resizes-content":
      list id="books" listStyle="plain" flex=1 min-height=0:
        -exact-scroll-content-inset=margin
        -exact-scroll-vertical-indicator-insets=margin
        section:
          for n in range(40) key=n:
            row:
              text `Book ${n}`
      column id="review" position="absolute" left=0 right=0 bottom=0 padding=12 hatch="scroll-edge-bar" data-edge="bottom":
        text "Review your selection before checking out"
```

If the label wraps, both insets follow the new height. For a 60-point bar, `0 0 60px` sets only the bottom inset. The three values mean top, both sides and bottom. The same insets work on a `scroll`.

Count only the bar. With `-exact-scroll-inset-adjustment="automatic"`, UIKit accounts for the safe area where the scroller extends under system bars. Exact credits that adjustment and matching content padding. The indicator adjusts separately (`-exact-scroll-indicator-adjustment="auto"`).

With the default safe area and `resizes-content`, the pane already ends above the docked keyboard. Adding the keyboard height would leave a gap. To keep the last row in view when the keyboard opens while you’re at the end, use a [virtualized list](#long-and-grouped-lists) with `scrollFollowEnd=true`.

For an opaque bar, replace the hatch and `data-edge` with `background-color="-exact-secondary-background"`. On iOS 26 and later, `-exact-scroll-edge-effect-style="bottom soft"` on the list requests a soft blur and `-exact-scroll-edge-effect-hidden="top"` hides the top effect. Styling an edge reserves no space.

### Hold new rows while a finger drags a list

To pause adjustments as soon as a finger rests on a card in a standalone iOS app, read `scroll.phase` from [geometry](geometry.md). A stationary touch goes from `tracking` to `idle` without a scroll event. A drag enters `interacting` and may coast in `decelerating`. An animated offset change or smooth reveal reports `animating` until it settles.

```contract
type Port = { phase: string }
type Card = { scroll: Port? }
component App:
  resource card = exactGeometry("card") as shape Card
  view:
    scroll id="card" height=160:
      text (card.scroll?.phase ?? "none")
```

On Android and in standalone iOS apps, `scrolldragstart` runs when a finger begins to drag a `scroll` or `list`, and `scrolldragend` runs once when it lets go or the system takes the touch away. To keep a refresh from replacing the rows under the finger, publish it after the drag or after the momentum that follows.

```contract
component Photos:
  state photos = ["Harbor", "Forest"]
  state moving = false
  state waiting = false
  action publish:
    photos = ["Sunrise", "Harbor", "Forest"]
    waiting = false
  action refreshed:
    if moving:
      waiting = true
    else:
      publish()
  action grabbed:
    moving = true
  action released(e: ScrollDragEvent):
    moving = e.settling
    if waiting && !e.settling:
      publish()
  action settled:
    moving = false
    if waiting:
      publish()
  view:
    column:
      button "Refresh" press=refreshed
      list height=300 scrolldragstart=grabbed scrolldragend=released scrollend=settled:
        for photo in photos key=photo:
          text photo height=200
```

- `e.settling` is `true` when the list moves on, by momentum or to a snap position. A `scrollend` follows once it stops. When `settling` is `false`, you can publish immediately. If you moved the list and held it still before lifting, `scrollend` can run immediately after `scrolldragend`.
- `e.velocityX` and `e.velocityY` are in CSS pixels per millisecond, positive as the offsets grow. `e.targetLeft` and `e.targetTop` give the projected stop. A second drag can interrupt that motion and has its own start and end.
- A drag that the system cancels has no velocity, and `settling` is `false`.
- A finger that rests on the list without moving it is not a drag. A finger that stops partway through a drag still holds the list.
- On Android and iOS a mouse wheel and a keyboard send neither event. On every host, `scrollIntoView`, a write to `scrollTop` and a change of layout send neither event.
- If the list leaves the page during the drag, no `scrolldragend` runs.

On macOS, a trackpad gesture, a mouse wheel or a scroll bar drag sends `scrolldragstart` before the first `scroll` on the view that moves. In a nested list, the outer view starts only when it takes the input and moves. A key counts when AppKit starts a live scroll. In a selectable list, Home, End, Page Up and Page Down also count when they move the list.

On macOS, `scrolldragend` runs once on release or when a wheel without phases comes to rest. Both velocity fields are zero. During momentum, `e.settling` is true and `e.targetLeft` and `e.targetTop` give the position at release because the destination is unknown. For a snap without momentum, the target is the stop. Only a glide there sets `e.settling` to true. A list that jumps straight to the stop is already at rest.

The web, Linux and Windows send neither drag event.

- `exact check web` warns at each drag handler, and fails only with `--strict`. The web build leaves both handlers out of the page, so you can share the view with native apps.
- `exact check linux` refuses both attributes. Use `scroll` to follow movement.
- `exact check windows` refuses both attributes, and also `scroll` and `scrollend`. To load more rows, use `reachend` on a virtualized `list`.

In an app that also runs on Linux or Windows, put the list with these handlers under `if page.platform == "ios" || page.platform == "android" || page.platform == "macos":` and a list without them under `else:`. Get `page` from [`exactPage()`](../../@main/modules/BUILTINS.md).

### Follow until a person scrolls

A transcript that moves with the sound should stop moving once a person scrolls it. `scroll` cannot tell the two apart. On Android, macOS and standalone iOS, use `scrolldragstart` to stop following as soon as the reader takes over.

```contract
component Transcript:
  state line = 0
  state following = true
  action jump(to: number):
    scrollIntoView("lines", to, block="center")
  action show(next: number):
    line = next
    if following:
      jump(next)
  action grabbed:
    following = false
  action follow:
    following = true
    jump(line)
  view:
    column height=400:
      button "Next line" press=show(line + 1)
      button "Follow" press=follow disabled=following
      list id="lines" virtualized=true flex=1 min-height=0 scrolldragstart=grabbed:
        for n in range(200) key=n:
          text `Line ${n}` font-weight=(n == line ? 700 : 400)
```

On the web, set a state before `scrollIntoView`, clear it in `scrollend`, and take a `scroll` that runs while it is clear as the person's. If the element is already in place, nothing moves and no `scrollend` runs, so the state stays set until the next scroll ends.

### How a reveal ended

Name an action with `then=` to learn how a `scrollIntoView` ended:

```contract
component Card:
  state hint = true
  action finished(outcome: string):
    hint = outcome == "interrupted"
  action learnMore:
    hint = false
    scrollIntoView("examples", block="nearest", behavior="smooth", then=finished)
  view:
    scroll height=200:
      button "Learn more" press=learnMore
      column height=400
      text "Examples" id="examples"
      if hint:
        text "Scroll down for examples"
```

The action runs once for each call. Its last parameter is one of these words:

| Outcome | Meaning |
| --- | --- |
| `"arrived"` | The element is where the call put it. |
| `"unchanged"` | The element was already there. Nothing moved. |
| `"interrupted"` | A person scrolled, or something else ended the scroll first. |
| `"superseded"` | A later `scrollIntoView` moved one of the same scrollers. |
| `"removed"` | The element is not shown, is behind a dialog, or left the screen on the way. |

To tell calls apart, pass values: `then=finished(ticket)` calls `action finished(ticket: number, outcome: string)` with the `ticket` of that call, even if the state has changed since. The action has to declare the types of its parameters. If a component passes `then=` an action from its props, a text value written where the prop is set, as in `Card(done=finished("intro"))`, counts as a `string`, so declare that parameter `string` and not an enum. When an element is inside several scrollers, the action runs after the last one stops. An action that uses the state of its component does not run if the component is gone by then.

This works on the web, iOS, macOS and Android. Linux and Windows refuse `then=`. On the web, an action cannot name itself with `then=`: start the next `scrollIntoView` from a `task` whose `key` the action changes.

### Keep a gesture inside a nested scroll

On the web and macOS, a vertical wheel or trackpad gesture that starts at the top or bottom edge of a nested `scroll` can move the view around it. To keep the gesture in the inner view, set `overscroll-behavior-y="contain"` on it:

```contract
component Notes:
  view:
    scroll height=200:
      column gap=8:
        text "Page" height=120
        scroll height=120 overscroll-behavior-y="contain":
          column:
            for n in range(20) key=n:
              text `Note ${n}`
        text "End of page" height=120
```

- `"contain"` keeps vertical gestures in the inner view. On macOS it does so even when that view has nothing to scroll. Horizontal gestures can still move the view around it.
- `"none"` does the same and turns off the inner view's vertical bounce.
- `"auto"` is the default and lets the gesture move the view around it.

You can also set it on a `list`. The web and macOS accept `overscroll-behavior-y`. iOS, Android, Linux and Windows refuse it, so leave it out for those hosts. macOS refuses `overscroll-behavior-x` and the `overscroll-behavior` shorthand, so write the `-y` property there. The web accepts all three.

### Rest on a card or a page

Put `scroll-snap-type` on a `scroll` and `scroll-snap-align` on each element it can rest on. A flick through this row ends with a card in the middle:

```contract
component Days:
  view:
    scroll display="flex" flex-direction="row" gap=12 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" aria-label="Days":
      for name in ["Monday", "Tuesday", "Wednesday"] key=name:
        column width="80%" height=160 flex-shrink=0 padding=16 background-color="-exact-fill" scroll-snap-align="center":
          text name
```

`mandatory` always rests on an element. `scroll-snap-type="x"` does so only when the scroll ends near one. With `mandatory` on iOS, macOS and Android, a quick flick or trackpad swipe moves on to the next element even when it is short, and a strong one can pass several. A finger that stops before it lifts leaves the scroller at the nearest element. On the web, iOS, Android and macOS, a scroller that rests on an element stays on it when the window changes size or content arrives in front of it. For pages, give each child `width="100%"` and `scroll-snap-align="start"`. On iOS such pages run from edge to edge, also beside a camera. Keep their content clear of it with `padding-left="env(safe-area-inset-left)"` and `padding-right="env(safe-area-inset-right)"`. All hosts take these two attributes on a `scroll`.

On the web, iOS, macOS and Android, set `scroll-snap-stop="always"` on each card to advance one card per flick. On macOS, the trackpad can carry the rail past a card during momentum. When momentum ends, the rail settles on the first marked card it crossed. Other hosts refuse the attribute at `exact check`.

### Know which card a scroll rests on

On the web, in standalone iOS apps, on macOS and on Android, `scrollsnapchange` runs once when a scroll with `scroll-snap-type` comes to rest on another element. Its action can take a `SnapEvent`, which names that element by its own `id` and by the key of the innermost `for` around it:

```contract
component Shelf:
  state books = ["Dune", "Emma", "Ulysses"]
  state current = "Dune"
  action settled(e: SnapEvent):
    current = e.snapTargetInline?.id ?? ""
  view:
    column gap=8:
      text `Now showing ${current}`
      scroll height=120 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=settled aria-label="Books":
        row gap=12:
          for name in books key=name:
            column id=name width="9rem" height=100 flex-shrink=0 scroll-snap-align="center":
              text name
```

- `e.snapTargetInline` is the element on the horizontal axis and `e.snapTargetBlock` the one on the vertical axis. Each is `none` when nothing is snapped on that axis.
- `id` is empty when the element has none. Put `id=` on the element that has `scroll-snap-align`. `key` is `none` outside a `for`, and text for a number: `"7"`.
- The event runs before `scrollend`. The element at the start is not reported, so give the state its first value yourself.
- A scroll that ends on the same element sends no event. Neither does a book that arrives before the one shown.
- When the element at rest is removed, a browser can report the next one at once. iOS, macOS and Android report it when the next scroll ends.
- In a browser without the event, Exact finds the element from the layout at `scrollend`.

Linux and Windows do not send it yet, and `exact check` refuses it there by name.

### Show the shadows of a row of cards

A `scroll` cuts its content at its edges, and with it the shadow below a card. On iOS, macOS, Android and the web, `-exact-scroll-clip-margin=8` shows 8 more points above and below a sideways `scroll`:

```contract
component Shelf:
  view:
    scroll display="flex" flex-direction="row" gap=12 height=120 overflow-x="scroll" overflow-y="hidden" scrollbar-width="none" scroll-snap-type="x mandatory" -exact-scroll-clip-margin=8 aria-label="Shelf":
      for name in ["Tea", "Coffee", "Cocoa"] key=name:
        column width="11rem" height=120 flex-shrink=0 padding=16 border-radius=16 background-color="-exact-background" box-shadow="0 4px 4px rgba(0, 0, 0, 0.2)" scroll-snap-align="start":
          text name
```

- The shelf is still 120 high, and what follows it stays where it was. The cards rest where they did.
- A touch on a shadow outside the shelf goes to the page, so a drag there scrolls the page.
- A box around the shelf that clips still cuts the shadow at its own edge.
- Write a number from 0 to 64. The `scroll` must move along one axis and have square corners.
- On the web, make the cards the scroll's own children, as above, and write `scrollbar-width="none"`. Put a background, a border or a shadow of the shelf itself on a box around it. The build refuses what the browser cannot do and says what to write.
- Linux, Windows, tvOS and the terminal refuse it. For those hosts leave the room inside the scroll, such as `padding-top=8 padding-bottom=8`, which makes it 16 higher.

On iOS, macOS and Android it also works on a vertical `scroll`, where it shows more at the left and right.

### Zoom a photo

On the web, Android, iOS and macOS, set `-exact-max-zoom` on a `scroll` to let people zoom its child. The number is the most that the child grows, so this photo zooms up to four times its size:

```contract
component App:
  state photo = "https://picsum.photos/id/10/1200/800"
  view:
    scroll height=300 -exact-max-zoom=4:
      image photo width="100%" height="100%" object-fit="contain" alt="A lake between hills"
```

- A pinch zooms around the fingers. A double tap doubles the size around the tapped point, up to the limit. Another double tap returns to full view. With Reduce Motion the double tap changes the size at once. On macOS you can also double-click to zoom and drag the enlarged photo. In a browser, Control with the wheel and a pinch on a trackpad zoom too.
- The `scroll` moves over the enlarged photo. While the photo is smaller than the `scroll`, it stays in the middle.
- In a [row of pages](#rest-on-a-card-or-a-page), a swipe turns the page. On an enlarged photo, a swipe moves the photo first, and a swipe that begins at its edge turns the page.
- Put one element in the `scroll`. To zoom a photo together with its caption, put both in a `column`. The `scroll` moves and scales that element, so give it no `transform`, `translate`, `rotate`, `scale` or `gesture`.
- A new image source starts again at the full size.
- Two taps on a button, a link or a field inside press it and do not zoom. To turn the double tap off everywhere, set `touch-action="manipulation"` on the `scroll`.
- TalkBack offers "Zoom in" and "Zoom out" as actions of the photo. On iOS 17 and later, VoiceOver can zoom the `scroll` in and out.
- On Android a `scroll` action receives positions within the size before the zoom.

`exact check` refuses `-exact-max-zoom` for Linux and Windows. On those hosts, let a button give the photo a larger `width` and `height`.

### Open a sideways scroll at its end

On the web, iOS, macOS and Android, set `scroll-start="end"` on a sideways `scroll` to open it at its trailing edge. The newest week comes last in this chart, and the chart opens there:

```contract
component App:
  state weeks = [4, 7, 3, 8, 5, 6, 9, 2]
  view:
    scroll overflow-x="scroll" overflow-y="hidden" scroll-start="end" width=300 height=120 aria-label="Weeks":
      row gap=8 align-items="flex-end" height=100:
        for n in weeks key=n:
          view width=80 height=(n * 10) flex-shrink=0 background-color="AccentColor"
```

- If the content loads later, the scroll moves to its end once the content is wider than the box. After that, new content leaves the reader where they are. If the content shrinks to fit the box and then outgrows it again, the scroll returns to its end.
- The scroll must move sideways only, so write both `overflow-x="scroll"` and `overflow-y="hidden"`. For a vertical transcript, use a [virtualized list](#long-and-grouped-lists).
- Leave out `scrollLeft` and `scrollTop`, which also say where the scroll opens. The compiler refuses either one beside `scroll-start` (`lower-scroll-start`).
- In a right-to-left layout the trailing edge is the left one, and the scroll opens there.
- Linux and Windows refuse `scroll-start` on a `scroll`. For those hosts, leave it out and put the newest item first.

### Know when an element comes into view

`intersect` tells an action whether an element is in view, on any element. Use it to load an image late, to count what people have seen, or to mark the current slide:

```contract
component Slides:
  state current = 0
  action middle(i: number, e: IntersectionObserverEntry):
    if e.isIntersecting:
      current = i
  view:
    column gap=8:
      scroll width="18rem" height="6rem" overflow-x="scroll" overflow-y="hidden":
        row:
          for i in range(4) key=i:
            text `Slide ${i + 1}` width="18rem" height="6rem" flex-shrink=0 intersect=middle(i) intersect-margin="0px -50%"
      text `${current + 1} of 4`
```

- The action runs once soon after the element appears, in view or not. It runs again every time the element comes into view and every time it leaves, so check `e.isIntersecting`. To act only the first time, remember it in state.
- It does not run while the visible part of the element grows or shrinks. `e.intersectionRatio` is the part that was visible when the action ran, from 0 to 1.
- "In view" means inside the nearest scroller around the element, or inside the window when there is none. A box with `overflow="hidden"` counts as a scroller.
- `intersect-margin` makes that area larger or smaller, with one to four px or % lengths. `"200px 0px"` reports an element 200 pixels early. `"0px -50%"` leaves only the vertical line in the middle, so the slide on that line is the current one. The value is written out in the app and cannot follow state.
- An element that only touches the edge of the area is in view, with a ratio of 0. Slides that are as wide as their scroller always touch it, so give them a margin as above.
- The web, macOS, Linux and iOS send `intersect`. Linux does not count a `transform`: the element counts where the layout put it. `exact check` refuses `intersect` for Android and Windows, and for an iOS app with a `canvas` drawer, `surfaces` or `worlds`. For the rows of a list on Android, [read their keys](#know-which-rows-show). `exact test` accepts it and never runs its action.

### Pull to refresh

On iOS, Android, macOS and the web, set `refresh=reload` on a `list` or `scroll` to run `reload` when someone pulls down from the top and releases. Use a trackpad on macOS or a touch screen on the web. iOS and macOS 27 show the refresh control of the system. Android shows its circular indicator, in the `accent-color`. Set `refreshing` to `true` while the request runs and clear it on success or failure.

On Android the pull starts with one finger, when the list and any scroller inside it under the finger are at their top. TalkBack offers it as the "Refresh" action of the list.

For a screen shared with Linux or Windows, omit both attributes and use a button such as `button "Refresh" press=reload`.

## Long and grouped lists

A `list virtualized=true` builds the rows in and near the visible area. Give the list a bounded height and one direct `for` with a `key`. A list needs a height for each item before it measures it. It takes the numeric `height`, `min-height` and `max-height` of the element under the `for`, combined as CSS combines them. When the content decides the height, write a typical one as `estimated-item-height`, which the list uses instead. `reachend` calls an action as the person nears the end, which suits [loading the next page](contract.md#load-more-pages).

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
    list virtualized=true height=400 reachend=more:
      for i in items key=i.id:
        row height=48:
          text i.title
```

For a grid of squares, make each row of the list a `row` of squares and compute the side from the width of the window:

```contract
type Viewport = {
  width: number,
}

component Album:
  resource size = exactViewport() as shape Viewport
  state photos = range(1000)
  derive side = floor((size.width - 8) / 3)
  derive lines = range(ceil(photos.length / 3))
  view:
    list virtualized=true height=400 estimated-item-height=124:
      for line in lines key=line:
        row gap=4 padding=0 height=(side + 4):
          for photo in photos.slice(line * 3, line * 3 + 3) key=photo:
            box width=side height=side background-color="#8888AA"
```

On macOS, a scrollbar that always shows takes its width from the squares. A height that can only be a number may be computed. Put a longer calculation in a `derive`, and write a number from a record as `photo.height + 0`. On iOS, macOS and Android, an element inside a `row` can take a percentage as its height only if that `row` has a height.

On the web, iOS and macOS, `keep-mounted` on a virtualized list keeps the rows with the given keys mounted outside the visible area. This list keeps the row that a person is editing. The web keeps the row that has focus even without the attribute.

```contract
component App:
  state rows: number[] = range(100)
  state editing = -1
  action begin(id: number):
    editing = id
  action done:
    editing = -1
  view:
    list virtualized=true keep-mounted=[editing] height=320:
      for id in rows key=id:
        row height=40:
          input focus=begin(id) blur=done aria-label=`Field ${id + 1}` placeholder="Note"
```

- Repeated keys, missing rows and `none` add no rows. On iOS and macOS, a request for more than 64 distinct keys fails.
- Put the `input` inside a `row`, as here. On the web, a list with a bare `input` as each row mounts every row.
- On iOS, the field keeps its marked text and selection while the row is offscreen. If the app inserts a row above it, both are still there when you scroll back. The macOS test verifies the same behavior in an offscreen window.
- On macOS, pressing a button to insert the row confirms the marked text first, even with `retainFocus=true`.
- On iOS and macOS, deleting the edited row ends the edit without transferring focus or text to another field. Clear `editing` in the action that deletes the row, since the removed input receives no `blur`.
- On iOS, run `exact dev ios` with a CLI built from an Exact checkout, which [links the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout), or build a [standalone app](platforms/ios.md#build-a-standalone-simulator-app). iOS refuses the attribute in an app with a Canvas drawer, `surfaces` or `worlds`.
- `exact check` refuses the attribute for Android, Linux and Windows. For a short list there, put the keyed `for` in a `scroll`, which keeps every row mounted.

In a native app, a row of a virtualized list whose outermost element has no horizontal padding gets the inset of a system list row, 16 points on each side. The web adds none. To get the same rows everywhere, write the padding on the row's outermost element, where `padding=0` makes a row as wide as the list, or write `listStyle="none"` on the list.

On the web, in Linux apps, in standalone iOS, macOS and Android apps and in `exact test`, a list can scroll sideways and build only the cards near the visible area. Set `display="flex"` and give the list a height in points. Use the same number for the card width and `estimated-item-width` so the list can place cards it hasn't measured yet.

```contract
component App:
  state w = 100
  action wider:
    w = 150
  view:
    column width=390:
      button "Wider" press=wider
      list id="shelf" virtualized=true display="flex" height=(w * 1.3) gap=14 estimated-item-width=w overflow-x="scroll" overflow-y="hidden":
        for i in range(2000) key=i:
          view width=w flex-shrink=0:
            text `Card ${i}`
```

Press **Wider** partway along the strip. The first visible card stays in place as the cards grow from 100 to 150 points wide and the list grows from 130 to 195 points high. The 14-point gap goes between cards. Like `height` and `estimated-item-width`, `gap` can be a computed number.

`scrollIntoView("shelf", 40, inline="start")` brings the card with key 40 to the left edge. `reachstart`, `reachend` and `scroll-start="end"` work as in a vertical list on the same platform. On hosts that support `keep-mounted`, use it to keep a field in a card alive while it scrolls out of view.

On the web, `scroll-snap-type` works too, and `width="100%"` on the items makes a pager. For a list that snaps, give every item the same width: a number, `100%`, or a computed number that `estimated-item-width` repeats. Put `scroll-snap-align` on the item itself, and use `gap` instead of a margin. An item with horizontal padding or a border also needs `box-sizing="border-box"`, which counts them in its width.

```contract
component Pages:
  view:
    list id="pages" virtualized=true height=320 display="flex" gap=8 scroll-snap-type="x mandatory":
      for i in range(2000) key=i:
        view width="100%" height="100%" scroll-snap-align="start" scroll-snap-stop="always":
          text `Page ${i + 1}`
```

The page still holds every item of any other list that snaps, and of one whose items have another percentage as their width, an `order` or an automatic margin. There the browser lays out only the items near the visible area, and with a wrong estimate they can shift when someone scrolls back over them.

On iOS, build a [standalone app](platforms/ios.md#build-a-standalone-simulator-app) without a Canvas drawer, `surfaces`, `worlds` or an origin. The resident and dynamic hosts used by `exact dev ios` refuse a virtualized strip.

To snap to cards outside the window on iOS, Android and Linux, use `scroll-snap-type="x mandatory"` on the strip and `scroll-snap-align="start"` on each card. With `both mandatory`, only mounted cards supply snap targets.

On macOS, build a standalone app without an origin. Linux refuses a virtualized strip with `reorderdrop`, and Windows refuses every virtualized strip.

[Reorderable strips](#drag-and-drop) on iOS and macOS can run in either direction. For other strips, iOS, macOS, Android and Linux report `list.window-axis` if anything in the app can run from right to left or wrap backwards. On the web and in `exact test`, the list then builds every item. Any of these is enough, even outside the list:

- A [strings table](contract.md#translated-text) for a language that reads right to left, such as Arabic.
- A `direction` on any element that can be something other than `"ltr"`.
- A `flex-wrap` on any element that can be `"wrap-reverse"`.

On the list itself, use `direction="rtl"` only with `reorderdrop` on iOS or macOS. Every virtualized strip requires `flex-wrap="nowrap"`, the default.

To build such an app with an ordinary strip for iOS, macOS, Android or Linux, omit `virtualized=true` from the sideways list. Also remove what only a virtualized list accepts, such as `estimated-item-width`, `keep-mounted`, `reachend`, `scroll-start` and `scrollIntoView` calls with a key. The list then builds every item, so keep it short.

On iOS and macOS, bind a virtualized list to the keys you want to use in a batch action. Keep the keys in an optional list to switch between opening a row and selecting it. With `none`, tapping a card opens it. Assign `some([])` to start selecting and `none` to finish.

```contract
component Cards:
  state cards: string[100] = ["A", "B", "C"]
  state selected: string[100]? = none
  state opened = ""
  action choose:
    selected = some([])
  action finish:
    selected = none
  action open(id: string):
    opened = id
  view:
    column:
      button "Select" press=choose
      button "Done" press=finish
      list virtualized=true bind=selected height=200:
        for card in cards key=card:
          button card press=open(card) height=48
```

On iOS, tap a row or its circle to toggle selection. A two-finger drag can start selection and select several rows at once. Hold the fingers near the top or bottom edge to scroll on and keep selecting. The keys belong to the component that declares the state, so each visit to a page has its own selection. They stay in collection order. Scrolling a row offscreen keeps its key selected. Removing it from the collection drops its key. To tell the system which items are selected, [map the keys to App Entities](../../@main/modules/AUTHORING.md#tell-the-system-which-rows-are-selected).

On macOS the list selects as a system table does. A click on a row gives the list the keys, and Tab reaches it too:

| Click or key | What it does |
| --- | --- |
| Click | Selects only that row |
| Command-click | Adds the row or takes it away |
| Shift-click | Selects the range from the row that was chosen before |
| Up, Down | Selects the next row, or the first or last one if you add Option |
| Shift-Up, Shift-Down | Grows or shrinks the selection |
| Command-A, Edit > Select All | Selects every row |
| Delete, Forward Delete, Edit > Delete | Runs the `delete` action of the list |
| Home, End, Page Up, Page Down | Scrolls and selects nothing |

Disabled rows are left out. The row that an arrow key reaches scrolls into view. A selection longer than the bound of the state, such as `string[100]`, changes nothing. A text field that has the focus keeps its own keys. An app's `keydown` action hears the arrow keys, the four keys that scroll and the two Delete keys before the list answers them. If your action handles such a key itself, call `preventDefault()` in it. Command-A is a command of the Edit menu and does not reach `keydown`.

The list has no use for Space, so your `keydown` action can open [a Quick Look preview of the selected row](platforms/macos.md#preview-a-document) with it.

To offer Edit > Delete and its two keys, give the list a `delete` action. It runs once for the whole selection, and it reads the keys from the state:

```contract
component Notes:
  state notes: string[100] = ["A", "B", "C"]
  state selected: string[100] = []
  action ask:
    showModal("confirm")
  action remove:
    notes = notes.filter(note => !selected.includes(note))
  view:
    column:
      list virtualized=true bind=selected delete=ask height=200:
        for note in notes key=note:
          button note height=48
      dialog id="confirm" role="alertdialog" aria-label="Delete the selected notes?":
        text "This cannot be undone."
        button "Delete" press=remove destructive=true commandfor="confirm" command="close"
        button "Cancel" commandfor="confirm" command="close"
```

The list keeps the focus, so a second Delete works when the action selects another row. Without a selection the menu item is disabled. Edit > Delete is in the menu only if a list of the app has `delete`. iOS accepts `delete` on a list and has no command that runs it. A `delete` on a row stays the swipe of that one row.

On iOS and macOS, a context menu can act on the selected rows too. Name the menu in `contextPopover` on the list and give its button a `ListActionEvent` handler. In this example, hold B on iOS or right-click B on macOS to see `A,B,C`. Try D to see just `D`.

```contract
component App:
  state cards: string[4] = ["A", "B", "C", "D"]
  state selected: string[] = ["C", "A", "B"]
  state pending: string[4] = []
  state locked = false
  action toggleLock():
    locked = !locked
  action clear:
    selected = []
  state saved = "-"
  action archive(e: ListActionEvent):
    saved = e.keys.slice(0, 4).join(",")
  action ask(e: ListActionEvent):
    pending = e.keys.slice(0, 4)
    showModal("confirm")
  action remove:
    cards = cards.filter(card => !pending.includes(card))
  view:
    column padding=24:
      text `Archived [${saved}]`
      button "Lock" press=toggleLock
      button "Clear" press=clear
      column id="actions" role="menu" popover="auto":
        button id="archive" disabled=locked press=archive -exact-menu="edit" popovertarget="actions" popovertargetaction="hide":
          image "symbol:sf/archivebox" alt=""
          text "Archive"
        button "Delete" id="delete" destructive=true disabled=locked press=ask popovertarget="actions" popovertargetaction="hide"
      list virtualized=true bind=selected contextPopover="actions" height=240 estimated-item-height=56:
        for card in cards key=card:
          scroll width="100%" height=56 swipeContent="body" swipeLeading=SwipeActions(ids=["delete"]) swipeTrailing=SwipeActions(ids=["archive"]):
            row id="body" width="100%" height=56 flex-shrink=0 scroll-snap-align="start":
              text card
      dialog id="confirm" role="alertdialog" aria-label=`Delete ${pending.join(",")}?`:
        text "This cannot be undone."
        button "Delete" press=remove destructive=true commandfor="confirm" command="close"
        button "Cancel" commandfor="confirm" command="close"
```

- Opening the menu on a selected row captures the selected keys in list order. Opening it on another row captures only that key and leaves the selection intact.
- Use string keys and give each list its own menu. Leave out `contextmenu` on the list and its rows. Write `contextPopover` on the list alone.
- On iOS, the button names the menu it closes with `popovertarget` and `popovertargetaction="hide"`. A long press opens the menu on a row.
- On iOS and macOS, swipe B to the left to reveal Archive, then tap it to see `B`. A swipe always acts on one row. Set `allowsFullSwipe=true` in `SwipeActions` to run Archive on a full swipe. Lock disables both the menu item and the swipe button.
- VoiceOver offers each enabled menu button with a `ListActionEvent` handler once on the row. Delete uses the same keys as the context menu, even when you also offer it on a swipe. A separate swipe button keeps its own action. Ordinary commands and submenu openers stay in the menu.
- Press Clear to empty the selection, then focus B with VoiceOver and choose Delete from the Actions rotor. The alert asks “Delete B?” once. Cancel returns to B. Confirming moves to C, or to the preceding row if you delete the last one. Save `e.keys` when you open the alert so the confirmation acts on the rows it names.
- Put the `scroll` directly inside the list’s `for`. Each ID in `SwipeActions` names a button beside the content or, if none matches, a direct child of the list’s menu. Give that menu button a literal ID, a title, an optional symbol and a `ListActionEvent` handler. The web, Android, Linux and Windows do not support this bound list.
- Keep the shared button outside groups and conditions. It can follow a `let` or sit inside `with style`. Use component state or props for its values. The swipe cannot read a local name from a `let`, `match` or `for` inside or around the menu. Keep the menu outside a `fieldset` with `disabled` and put the condition on the button itself. `destructive=true` gives the swipe button the colours of Delete.
- On macOS, `-exact-menu="edit"` puts Archive in the Edit menu too. It acts on the selection of the focused list and is disabled there while the list has no focus or no selected row.

On macOS and iPad, use `aria-keyshortcuts="Meta+C"` for **Edit > Copy** and `aria-keyshortcuts="Meta+X"` for **Edit > Cut**. Put each shortcut on a button in the list’s `contextPopover` menu and leave off `-exact-menu`. Command-C and Command-X run the same actions as the Edit menu. Each command needs an enabled button and a selection in the focused list. Its `ListActionEvent` handler gets the selected keys in list order. A sheet’s list gets its own keys while the list behind it gets none. A field in a row keeps Copy, Cut and Paste while it has focus.

To try two decks, add `"@exact/clipboard"` to `packages` and `"clipboard.write"` to `grants` in `app.json`. Click or tap below the two selected cards in the first list. Press Command-C to copy them or Command-X to cut them. Focus the empty list and press Command-V to see both cards in order. Cut saves the keys at the time of the command, so it can remove just those cards when the write succeeds.

```contract
use writeItems, ClipboardItem from "@exact/clipboard"

component App:
  state source: ClipboardItem[2] = [
    ClipboardItem(text="One = 1", type="x-exact/card", data="One:1"),
    ClipboardItem(text="Two = 2", type="x-exact/card", data="Two:2")
  ]
  state chosen: string[2] = ["Two:2", "One:1"]
  state cutting: string[2] = []
  state selected: string[256] = []
  state deck: ClipboardItem[256] = []
  state note = ""
  mutation copied as shape bool
  mutation cut as shape bool then finish
  action copyCards(e: ListActionEvent):
    let keys = e.keys.slice(0, 2)
    send copied = writeItems(items=source.filter(card => keys.includes(card.data)))
  action cutCards(e: ListActionEvent):
    let keys = e.keys.slice(0, 2)
    cutting = keys
    send cut = writeItems(items=source.filter(card => keys.includes(card.data)))
  action finish:
    if cut ?? false:
      source = source.filter(card => !cutting.includes(card.data))
  action receive(e: ClipboardEvent):
    let cards = e.items.slice(0, 256).filter(item => item.type == "x-exact/card")
    if cards.length > 0:
      deck = cards
      selected = []
      note = ""
    else:
      note = e.text
  view:
    column padding=24:
      column id="actions" role="menu" popover="auto":
        button "Copy Cards" press=copyCards aria-keyshortcuts="Meta+C" popovertarget="actions" popovertargetaction="hide"
        button "Cut Cards" press=cutCards aria-keyshortcuts="Meta+X" popovertarget="actions" popovertargetaction="hide"
      list virtualized=true bind=chosen contextPopover="actions" height=160 estimated-item-height=56:
        for card in source key=card.data:
          button card.text height=56
      list virtualized=true bind=selected paste=receive height=160 estimated-item-height=56:
        for card in deck key=card.data:
          button card.text height=56
      text note
```

Each [clipboard item](../../@main/modules/PACKAGES.md) gives other apps readable `text`. Only the session that called `writeItems` can receive the original `type` and `data` through `e.items`. After another copy, even of identical text, the list gets an empty `e.items` and the public text in `e.text`. Handle that case to accept text from another app.

To select one row at a time, such as the destination of a move, bind an optional key instead of a list. A click, a tap or an arrow key replaces the key, and `none` clears it. A key that names no row selects nothing. A removed row clears the state. The rows have no circles on iOS, and a tap on the selected row keeps it. Show the selection in the row's own style:

```contract
component Move:
  state decks: string[100] = ["Biology", "Chemistry", "History"]
  state destination: string? = none
  view:
    column:
      list virtualized=true bind=destination height=200:
        for deck in decks key=deck:
          button deck height=48 background-color=(destination == some(deck) ? "-exact-fill" : "transparent")
      button "Move" disabled=(destination == none)
```

In both forms a tap or a click on a row selects it and does not run its `press`. With an optional list this holds only while the list is `some`. While it is `none`, Tab passes the list by on macOS, and the arrow keys and Command-A leave its rows alone. The web, Android, Linux and Windows refuse `bind` on a list.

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
- On iOS, macOS, Android and the web, the rows on screen stay in place when keyed rows arrive or leave above them, also during a scroll. A reader at the very start sees new first rows instead. With `reachstart` the list has asked for those rows, so the reader stays there too. The [long list recipe](../../@main/contract/reference/docs/recipes/long-lists.md) pages in both directions.
- On the web, on Android and in standalone iOS and macOS apps, `scroll-start="end"` opens a virtualized list at its last row. Add `scrollFollowEnd=true` to keep a reader who is at the end there as rows arrive, as in `list virtualized=true scroll-start="end" scrollFollowEnd=true height=400`. On its own, `scrollFollowEnd` does not need a standalone app. A reader who scrolls away stays where they are until they return to the end. The [chat thread recipe](../../@main/contract/reference/docs/recipes/chat-thread.md) uses both.
- Write `scrollFollowEnd` as `true` or `false`. Only macOS also takes an expression.
- On the web, a list with either setting needs a limited height of its own, such as `height=400`, or `flex=1 min-height=0` in a parent with a height. The build refuses both settings on a list that grows with its page or that keeps every row mounted.
- Linux and Windows refuse both settings on a virtualized list. On Linux, call `scrollIntoView` with the list's `id` and the last row's key in an action. Windows refuses that call too, so put the newest row first there.
- iOS, macOS and Android draw swipe to delete, and their screen readers offer Delete as an action of the row. The web, Linux and Windows refuse it.
- A web list can use a `link`, `image` or `button` as the whole row. Each starts a new line by default. Give images a width and height to reserve their space while they load. If every image fails and the rows collapse, they stay mounted. You can retry with new image addresses and keep the same row keys.
- The web measures the list, so its `height` or `max-height` can be computed, as in `height=max(180, screen.height - 200)`, or a percentage of a parent that has a height. If the parent has no height, a percentage sets no limit and every row stays mounted.
- The web keeps every row mounted if the list snaps or the row starts with a field, a video or an absolutely positioned element. A negative or computed `margin-block` also keeps every row mounted.
- To window rows with `min-height` or `max-height`, use literal pixel values. For a height cap, set `overflow="hidden"` if clipping is acceptable. Images can use a cap on their own. If you set `height`, use literal pixels too. A plain view or text row can also vary in height when it has no vertical margins or height limits and the list has no vertical border. Avoid percentage heights because a windowed row cannot size itself against the list.

### Know which rows show

On iOS, macOS, Android, Linux, Windows and the web, `exactGeometry` reports the keys of the rows that show in a virtualized list. Use it to mark messages as read or to fetch the details of the rows on the screen:

```contract
type Port = { visibleKeys: string[] }
type Seen = { scroll: Port? }

component Words:
  state words = ["apple", "bread", "cheese", "dates"]
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
  view:
    column gap=8:
      text (seen.scroll?.visibleKeys ?? []).join(", ")
      list id="words" virtualized=true height=120 estimated-item-height=40:
        for word in words key=word:
          text word
```

- The first argument is the `id` of the list. `threshold` is the share of a row's area that has to show, a number from 0 to 1 written in place. Without it, any part of a row counts.
- The keys are in the order of the list. They change when a row comes into view or leaves it, by a scroll, an edit or a change of size. The first keys come with the first layout, and `scroll` is `none` until then and while the list is not in the view.
- A row shows where neither the list nor a scroller or a clipping box around it cuts it off. A row without height never shows, and neither does one that the list only holds ready.
- Native hosts measure the row where layout put it. They ignore a `transform` on the row, the list or a box around it.
- Declare `visibleKeys` as `string[]`, or as `number[]` for a `for` with number keys. `exact check` compares the two if the `id` of the list is written in place. If the `id` is computed, keys of the other type are left out, and a development build on the web or Android logs a warning. Read other fields of `scroll` with a second resource.
- `exact test` has no layout. `scroll` is `none` there.
- Linux and Windows support `exactGeometry` for this reading alone. Declare only `scroll` in the shape and only `visibleKeys` in its port.

### Restore a virtualized list after opening a row

A list under a [pushed screen](navigation.md) stays mounted and keeps its position. A list that an `if` removes starts again at the top. To bring it back to the same row, save the key of the first visible row and the offset within it. The key still names that row when others arrive above it.

```contract
component Entries:
  state keys: string[100] = range(24).map(i => `entry-${i + 1}`)
  state inserted = 0
  state detail = ""
  state anchor = ""
  state within = 0
  state restoring = false

  action remember(x: number, y: number, e: ScrollEvent):
    if !restoring:
      anchor = e.firstVisibleKey ?? ""
      within = e.firstVisibleOffset

  action openEntry(key: string):
    detail = key

  action back:
    let next = inserted + 1
    inserted = next
    keys = [`new-${next}`].concat(keys).slice(0, 100)
    restoring = true
    detail = ""

  action restore(width: number, height: number):
    if restoring && height > 0:
      if keys.includes(anchor):
        scrollIntoView("entries", anchor, block="start", offset=within, behavior="instant")
      restoring = false

  view:
    column:
      if detail == "":
        list id="entries" virtualized=true listStyle="none" height=240 estimated-item-height=40 scroll=remember resize=restore:
          for key in keys key=key:
            button key height=40 press=openEntry(key)
      else:
        text detail
        button "Back and add a row" press=back
```

- The new list has a height when `resize` runs, so `restore` can place the row there.
- While `restoring` is true, a scroll event of the new list does not replace the saved row. The event of `scrollIntoView` itself comes later and saves the same row again.
- If the saved row is gone, or nobody has scrolled, the list opens at its start.
- `exact check linux` accepts this example, but on Linux the list opens at its start.
- `exact check windows` refuses it. On iOS, `resize` has [limits](contract-grammar.md#scrolling-and-layout).

### Let people swipe a card to delete it

`delete` also works on a card in a page of your own layout. The card keeps its place, its spacing and its corners:

```contract
component Queue:
  state shown = ["A short story", "An essay"]
  action remove(title: string):
    shown = shown.filter(t => t != title)
  view:
    scroll flex=1:
      column gap=16 padding=16:
        text "Reading queue" role="heading" aria-level=2
        for title in shown key=title:
          column delete=remove(title) padding=16 border-radius=16 background-color="-exact-secondary-background":
            text title
            text "5 min"
```

- iOS, macOS and Android draw the swipe. The web, Linux and Windows refuse `delete` on a card, so give it a visible Delete button there instead.
- Swipe a card a little to show Delete. Showing Delete on one card closes the other. On iOS and macOS, a full swipe deletes. VoiceOver and TalkBack offer Delete as an action of the card, without a swipe.
- Put the card in a `column`, a `scroll` or another box whose children go down the page. In a `row` or a grid, `exact check` warns that `delete` does nothing.
- A `width` or `height` of the card includes its padding, as with `box-sizing="border-box"`.
- `disabled=true` beside `delete` turns only Delete off.
- The swipe clips the card. Its own `box-shadow` still shows, but the outer shadow of a state such as `:hover` does not.

### Give a row swipe actions of your own

On iOS, macOS and the web, a `scroll` can hold a row and the buttons that a swipe shows. `swipeContent` names the row by its `id`, and `swipeTrailing` names the buttons:

```contract
component App:
  state words: string[64] = ["Apple", "Pear"]
  state picked = ""
  action pick(word: string):
    picked = word
  action archive(word: string):
    words = words.filter(w => w != word)
  view:
    scroll width="100%" height="100%":
      column:
        text `Picked: ${picked}`
        for word in words key=word:
          scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"]):
            button id="word" width="100%" height=52 flex-shrink=0 press=pick(word):
              text word
            button id="archive" width="5rem" flex-shrink=0 press=archive(word):
              text "Archive"
```

- Write each `id` as literal text and give every action button a `press`. The next row can use the same names. The first name in `ids` is the outermost button.
- On iOS and macOS, `swipeLeading` names buttons for the other side. With `SwipeActions(ids=["archive"], allowsFullSwipe=true)`, a full swipe presses the outermost button if it is enabled. Without it, a full swipe only shows the buttons.
- The web takes only `swipeTrailing`. A full swipe there shows the buttons and presses none, and `exact check web` refuses `allowsFullSwipe=true`.
- Android, Linux and Windows refuse `SwipeActions`. Give the row visible buttons there.

### Know when a row shows Delete

On iOS, Android and macOS, `toggle` on a row or card with `delete` runs an action when Delete opens and again when it has closed. `newState` says which:

```contract
component App:
  state items = ["Milk", "Eggs"]
  state open = ""
  action remove(item: string):
    items = items.filter(i => i != item)
  action swiped(item: string, event: ToggleEvent):
    open = event.newState == "open" ? item : open == item ? "" : open
  view:
    list listStyle="inset-grouped" flex=1:
      section:
        for item in items key=item:
          row delete=remove(item) toggle=swiped(item):
            text item
            if open != item:
              image "symbol:mail" alt="Unread" width=18 height=18
```

- The action runs once the row rests, not while the finger moves it. A drag that opens nothing runs nothing.
- A row that leaves while it is open says that it closed, so `open` does not keep the name of a row that is gone.
- On iOS and macOS the same `toggle` works on a `scroll` with `swipeLeading` or `swipeTrailing` actions of your own. It does not say which side opened.
- On the web it works on a `scroll` with `swipeTrailing=SwipeActions(ids=[…])`. The web has no `swipeLeading`, `allowsFullSwipe=true` or `delete=`, and `exact check web` refuses them. A tap anywhere, a choice, another row that opens and keyboard focus that leaves the row all close it. Scrolling the page leaves it open.
- On iOS and macOS, scrolling the enclosing page, tapping elsewhere, choosing an action or opening another row closes a card or a row with actions of your own. A layout change that closes the actions sends `toggle` alone. Delete in a list stays open until the person drags the row back, the app closes it or the row leaves. In a grouped list on iOS the next sideways drag closes it too.
- On Android a row closes when the person drags it back, drags another row or taps elsewhere, when the app closes it or when it leaves. A tap on its Delete leaves it open until the row leaves or the app closes it.
- Linux and Windows have no swipe actions and refuse this `toggle` in `exact check`.

### Lay out a row's title and value

A row with a title and a value, each a direct `text` child, gets the platform's layout. The value stands at the far edge. When the two do not fit on one line, it moves below the title. On iOS it is always there at the accessibility text sizes. macOS keeps the two side by side.

A symbol or a view of your own without text, such as an icon tile, can stand before the title. Give it a `width`, which it then keeps at every text size:

```contract
component App:
  view:
    list listStyle="inset-grouped":
      section:
        row requires="value-row":
          column width=30 height=30 aria-hidden=true border-radius=7 background-color="-exact-fill" align-items="center" justify-content="center":
            image "symbol:settings" width=18 height=18
          text "Language"
          text "English"
```

A wrapper around the title or the value turns the row into a layout of your own, and so does a `width` on both texts, a `flex` on both, or `flex=0` on the title. Add `requires="value-row"` to be told when a refactor does that. `exact check` then names the child that no longer fits. An `if` can still show the value. The attribute checks the layout only and adds nothing to the app.

```contract
component App:
  view:
    list listStyle="inset-grouped":
      section:
        Setting(name="Meaning", value="Cat")

component Setting(name: string, value: string):
  view:
    row requires="value-row":
      text name
      text value
```

To say in the source that two texts are a label and its value, write a `dl` with one `dt` and one `dd`. The row gets the same layout. Beside a value with `line-clamp=1`, the title keeps its full width. Put a `link` around the `dl` to open an editor. The link covers the whole row and gets the platform's disclosure chevron, unless you write an accessory of your own.

```contract
routes nav:
  settings "/":
    meaning "/meaning"

component App:
  state preview = "A small animal with fur"
  view:
    list listStyle="inset-grouped":
      section:
        dl:
          dt:
            text "Language"
          dd:
            text "English"
        link href="/meaning":
          dl:
            dt:
              text "Meaning"
            dd:
              text preview line-clamp=1
```

In an app, a screen reader stops once on the row and reads the title and the current value, such as "Language, English". A link reads both as its name, and the chevron is silent. On the web the list keeps its HTML elements. A symbol can stand before the `dl` in a `link` or a `row`. A `dl` with several terms, or with a `display` of its own, keeps your layout.

For a long grouped list, set `virtualized=true` and repeat one `section` per key. Each section loads near the screen with its header, its rows and any footer. In an app for iOS, macOS, Android, Linux or Windows, a section with more than 16 rows loads only the rows near the screen. The rows can come from several keyed `for`s, also inside an `if` or a component, with other content between them. The web loads every row of the section. `scrollIntoView` takes the key of a section and, in an app, also the key of a row inside one. Estimate the height of a whole section, including the space between cards.

```contract
component App:
  view:
    list listStyle="inset-grouped" virtualized=true estimated-item-height=190 height=500:
      for day in range(60) key=day:
        section:
          header:
            text `Day ${day + 1}`
          for meal in ["Breakfast", "Lunch", "Dinner"] key=meal:
            row:
              text meal
```

To keep a title and a source line above the card, put a column of text
labels in the section header. Each label can have its own font and colour.
For a picture beside a label, put one `text` and its images in a `row`.

```text
section:
  header:
    column:
      text "Title"
      text "Source" font-weight=400 font-size="0.875rem"
  row:
    text "Amount"
```

To put a count beside a section title, use a `row` inside the `header`.
An empty `box flex=1` pushes the count to the trailing edge.

```text
section:
  header:
    row align-items="baseline" gap=8:
      text "Books" aria-level=3
      box flex=1
      text "3 of 8" font-size=11
  row:
    text "The Old Man and the Sea"
```

The title inherits the section font and has `role="heading"` by default.
A `role` you set on the title wins, even when it changes. You can replace
the count with one `select` or `button`. A button beside the title keeps
its own action and gets no section disclosure indicator. To show or hide
the whole row, put it inside an `if` without an `else`.

To let a heading open and close its section, make one `button` with both
`aria-expanded` and `press` the only item in the `header`. Show the rows with
the same state. Here `toggleFavorites` sets `favorites = !favorites`:

```text
section:
  header:
    button "Favorites" aria-expanded=favorites press=toggleFavorites
  if favorites:
    link "Birds" href=path("deck", "birds")
```

iOS and macOS draw the system's disclosure indicator at the end of the
heading. The web, Android, Linux and Windows draw no indicator. If your app
runs there, change the button's text with the state, as in
`button (favorites ? "Hide favorites" : "Show favorites")`.

A section's `header` and `footer` can come and go while its rows stay.
Put the `if` inside each one, around its `text`:

```text
section:
  header:
    if name != "":
      text "Deck details"
  row:
    input value=name input=edit aria-label="Deck name"
  footer:
    if name == "":
      text "Enter a deck name"
```

Typing a name shows the title and removes the hint. Clearing the field
restores the hint and the spacing of a section without a header. The same
field keeps focus throughout. The section reads the header's condition to
choose its top margin. Keep that condition outside a component with its own
`state`, `resource` or `mutation`, or set a fixed `margin-top` on the section.
When an authored margin evaluates to `none`, the section chooses its usual
spacing for the current header.

In a `virtualized=true` grouped or inset-grouped list, the first section
chooses its opening gap from the current header. If both the header and
footer can disappear, set a fixed `margin-top` or `margin-bottom` on the
section so adjacent sections can share the gap.

In a `compact` list without virtualization that starts with a loop or
condition, the list sets its own opening gap. Give the header text in
every case, as in `text (busy ? "Saving" : "Details")`.

A `virtualized=true` list takes a conditional footer too, and each section keeps
the platform's space with and without it. A condition inside a component that has
a `state`, `resource` or `mutation` of its own cannot decide it there
(`lower-grouped-list`). Move that condition to the `footer`, or set a fixed
`margin-bottom` on the section. The footer and its text take no
`margin-bottom` there. Use `padding-bottom` in the footer.

### Show a count on a link

`Count` shows how many things wait behind a `link` in a grouped list, such as unread notes. Write it directly in the `link`, after the title. The row puts the number at its far edge, before the chevron that a link with one title gets by itself:

```contract
use Count from "exact:content"

routes nav:
  home "/" render=build
  notes "/notes" render=build
  tasks "/tasks" render=build

component App:
  state unread = 128
  state open = 0
  view:
    main:
      list listStyle="inset-grouped":
        section:
          link href="/notes":
            text "Notes"
            Count(value=unread)
          link href="/tasks":
            text "Tasks"
            Count(value=open)
```

- `Count` works on all six hosts. The web, Android, iOS and macOS show plain digits in the secondary colour. Linux and Windows show the badge of their own sidebars: a grey one as in libadwaita, and an accent one as WinUI's info badge. A Windows contrast theme shows the digits without the fill.
- `Count` can stand in an `if` or a `match` whose other arm is empty or has a `Count` too.
- Zero takes no space and is not spoken.
- In a narrow list the title is cut with an ellipsis and the number keeps every digit.
- The accessible name of the link is the title and the number. An `aria-label` on the link replaces both.
- To show a zero, or a label in a colour of your own, use [`Badge`](controls.md#content-helpers).

### Confirm before removing a row

Bind one `dialog` to an optional item. Put it beside the container of repeated rows so removing a row keeps the dialog mounted. Setting `pending = some(id)` opens the dialog. Its title and its close action read the same ID even if the selection changes.

```contract
component Orders:
  state orders: string[64] = ["A12", "B34"]
  state pending: string? = none
  derive target = match pending { case some(id) => id, case none => "" }
  action ask(id: string):
    pending = some(id)
  action finish(choice: string?):
    if choice == some("remove"):
      orders = orders.filter(id => id != target)
  view:
    column:
      column:
        for id in orders key=id:
          button `Remove order ${id}` press=ask(id)
      dialog id="remove" role="alertdialog" bind=pending close=finish aria-label=`Remove order ${target}?`:
        text "You cannot undo this."
        button "Cancel" commandfor="remove" command="close"
        button "Remove" value="remove" destructive=true commandfor="remove" command="close"
```

When the dialog closes, including on Cancel or Escape, Exact clears `pending` and runs `finish` in one turn. `finish` still reads the opening item. If that order is already gone, the filter removes nothing. Calling `preventDefault()` in a `cancel` action keeps the dialog open and preserves `pending`.

The `value` of the button that closed the dialog is the argument of `finish`. With several buttons, such as Archive and Always Archive, give each its own `value`. The parameter is optional: Cancel, Escape and `close("remove")` pass `none`. To let `exact check` catch a misspelled value, declare `enum Choice = *"once" | "always"` and `choice: Choice?`. A `value` needs `command="close"` and takes the place of `press`. A dialog without `bind` passes none.

Assigning a different item closes the first dialog and opens a fresh one, which starts without a value. `finish` can also assign a different item to ask a second question. An action can assign `pending` once, and `pending` cannot use `persist`.

To close the dialog from an action, write `pending = none`. That runs no `finish`, because no item is left to act on.

This works on the web, iOS, macOS, Android, Linux and Windows and in [terminal apps](platforms/terminal.md). On iOS, macOS and Android, `role="alertdialog"` shows the system's own alert.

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

### Compact sections and prominent headings

Write a word after the style in `listStyle` to change the space of the whole list. Put a `strong` in a section's `header` to make that heading stand out from the others:

```contract
component Stats:
  view:
    list listStyle="inset-grouped compact" flex=1:
      section:
        header:
          strong "This week"
        row:
          text "Pages"
          text "42"
      section:
        header:
          text "Data source"
        row:
          text "Library"
```

- `compact` goes after `inset-grouped` or `grouped`. It leaves less space between sections. The space above the first card, the space around a header or footer and the height of the rows stay as they are. A `margin-top` or `margin-bottom` of your own on a section wins. macOS has no compact spacing, so the list keeps its ordinary spacing there.
- `readable` goes after `plain`. On iOS and iPadOS, the text of the rows, headers and footers keeps to a width that is comfortable to read, and the lines between the rows start and end with it. The rows still reach across the list, so the highlight, a press and a swipe do too. The margins follow the list's own width and the text size, and are never less than a row's ordinary margin. The web, Android, Linux, Windows and macOS have no readable margins, so the list keeps its ordinary margins there.
- A `strong` heading uses a larger title style and the color of a label. On iOS and iPadOS it uses semibold Title 3. It follows the text size and keeps the alignment of the list. A `plain` list keeps the ordinary header size and color. On macOS, grouped forms already use bold body text for both headings.

### Lines between rows

The platform draws the line between two rows of a grouped list. When a picture or a drawn box comes first in a row, the line starts at the title after it. The title is a `text`, or a `column` with a `text` in it. To hide one line, write `border-bottom-width=0` on the row above it or `border-top-width=0` on the row below:

```contract
component Decks:
  state editing = false
  action edit:
    editing = !editing
  view:
    list listStyle="inset-grouped":
      section:
        button press=edit border-bottom-width=(editing ? 0 : none):
          view width=36 height=36 border-radius=8 background-color="AccentColor"
          text "Vocabulary"
        if editing:
          row:
            text "New cards per day"
            text "20"
        row:
          view width=36 height=36 border-radius=8 background-color="AccentColor"
          column:
            text "Grammar"
            text "12 cards"
```

While the editor is open, no line stands between it and its deck. The other lines stay, and no row moves.

- The line follows the title when the picture changes its width, and in right-to-left layouts. You write no inset.
- A box with both a `width` and a `height` counts as a picture, so the line does not start at the initials in an avatar. A box that holds a control does not.
- `none` leaves the line to the platform, as if you had not written the border.
- With a `button`, an `input` or another control before the title, the line starts where the row's content does.
- On the web, a row with a `position` of its own keeps its line at the start of the row's content. So does a row whose absolutely positioned child belongs to a box around the row.
- On macOS, the line starts at the title in a `"plain"` list. In an `"inset-grouped"` or `"grouped"` list it has the same space at both ends, as in the system's own forms.
- Android and Windows draw no lines between rows.

## Drag and drop

A `link` with `draggable=true` and a `dataTransfer` is a drag source. A `drop` action marks a target. On iOS, a target without `dropAccept` takes any typed item dragged within the same session. Add `dropAccept="x-exact/card"` to take only cards. A bare `drop` takes files on the web. Both Apple hosts require an explicit file target such as `dropAccept="x-exact/file"` on a view. iOS, macOS and Linux carry drags from source to target. The web refuses drag sources, but an element there can take files, text and links from outside the page. Android accepts both but does not start a drag yet. `exact check windows` refuses both, but an app with its own Windows host can [offer text to other apps](https://github.com/expo/exact/blob/main/host/windows/README.md#drag-text-to-an-editor).

To drag files out of the app, give the link `files` and a name for each of them. This link gives another app a copy of a file that `app.ts` [saved](typescript.md#save-a-reply-to-an-app-file):

```contract
component App:
  view:
    link href="/report" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/a81f.pdf"], names=["Report.pdf"]):
      text "Report.pdf"
```

- On macOS, iOS and Linux, `files` takes paths below `app:/data/`. Add a line such as `fs.read app:/data/mail` to the `grants` export of `app.ts`. On Linux the app must use `exact:http`.
- On macOS and iOS you can also drag files below `app:/tmp/` without a grant. A `dropAccept="x-exact/file"` target in the same app can take copies from `app:/data/` and `app:/tmp/`.
- Write each path exactly, without `..`, `%` or `\`. A computed path works too. One drag carries at most 20 app files. All files in the drag, including bundled pictures, share a 512 MiB limit.
- All three hosts also take JPEG and PNG pictures below `assets/`. On macOS these go to other apps as file promises. A file target in the same Mac app cannot take a drag that includes one.
- On Linux, a picture below `assets/` can have 32 MiB, and all of them 64 MiB. The build leaves out one that is larger, damaged or a symbolic link, and names it in a warning. It stops if Contract names the picture. A drag that computes the name of such a picture does not start.
- `exact check` refuses other paths it can read in the source. Android refuses `files`.
- Give each app file its export name, including the extension. The recipient gets a copy. Omit `effectAllowed` or set it to `"copy"`.
- If a file is missing or unreadable when the drag starts, nothing is dragged. The app logs the path.

On Linux, an app with drags needs [presenters with the `transfers` feature](platforms/linux.md#install-the-tools). It can have an `app.ts`, but no collection, native modules, gestures, transitions, animations or transforms.

On Linux the drop target needs a source in the same app. Give both the same literal type, such as `dataTransfer=DataTransfer(text="Peak", type="x-exact/card", data="item-41")` on the link and `dropAccept="x-exact/card"` on the target.

The `text` is public: any app can take it. On iOS, iPadOS, macOS and Linux, leave it out to keep the item in the session where the drag started. Such an item can also move. This app moves a card between two decks:

```contract
component App:
  state draws: string[60] = ["Oak", "Elm"]
  state keeps: string[60] = []
  state status = ""
  action keep(e: DragEvent):
    draws = draws.filter((card) => !e.items.some((item) => item.data == card))
    keeps = keeps.concat(e.items.map((item) => item.data))
  action finish(e: DragEvent):
    status = (e.dropEffect == "none" ? "The card stays where it was" : "")
  view:
    column gap=12:
      for card in draws key=card:
        link href="/" draggable=true dataTransfer=DataTransfer(type="x-exact/card", data=card, effectAllowed="move") dragend=finish:
          text card
      column padding=24 dropAccept="x-exact/card" dropReject=keeps drop=keep:
        text "Move here"
        for card in keeps key=card:
          text card
      text status
```

- `effectAllowed` is `"copy"`, the default, or `"move"`. The pointer shows that operation over a target that accepts the item. An item with `text`, `html` or `files` can only be copied.
- Change both decks in the `drop` action. It runs once for each drop.
- `dragend` can take a `DragEvent`. Its `dropEffect` is `"move"` or `"copy"` after a drop, and `"none"` after a drag that was cancelled or refused. Do not remove the card there. If the drop has already removed the link, `dragend` does not run.
- Another app cannot read the item or its type.

`exact check` refuses such an item, and a `dragend` action that takes a `DragEvent`, on the other hosts. There, add `text` for a copy that other apps can also take, or offer a Move button.

On macOS, use `dropAccept` to receive regular files from Finder. Give the target the same file types as the Open button. Each file must match at least one entry. For example, `text/csv,.csv` takes a file with the CSV media type or a name ending in `.csv` in any case. A CSV and an EPUB together leave the target alone.

```contract
component App:
  state over = false
  state status = "Drop CSV files here"
  action hover:
    over = true
  action leave:
    over = false
  action receive(e: DragEvent):
    over = false
    status = (e.files.length == 1 ? "Received 1 file" : `Received ${e.files.length} files`)
  action failed(reason: string):
    over = false
    status = "Could not import the files. Try again."
  view:
    column padding=24 dropAccept="text/csv,.csv" dragover=hover dragleave=leave drop=receive error=failed:
      text (over ? "Release to import" : status)
```

Use `files`, `*/*` or `x-exact/file` to take any regular file. To import into a row, pass its key to the action with `drop=receive(deck.id)` and declare `action receive(id: string, e: DragEvent)`. Scrolling during the copy keeps the original row as long as it stays mounted and accepts the drop. The [file input](contract-grammar.md#records-and-lists) and the drop target can share the same `error` action.

[Drag, drop and reorder](contract-grammar.md#drag-drop-and-reorder) describes the records in `e.files` and the selections that macOS refuses. In a standalone iOS app without Canvas or an origin collection, use the same filter on a view to take files from Files. Omit the Mac example’s `error` binding. Native iOS tab bar items take only local drags.

On both Apple hosts, `dropAccept="files"` takes any regular file. To take pictures and CSV files, write `dropAccept="image/*, .csv"`. During a drag, iOS checks the suggested names and types the source offers. A file with no name can still light up a target that accepts an extension. If any delivered file fails the filter, the target hears `dragleave` and receives no files.

Text files such as `.txt`, `.csv`, `.json` and `.md` count too. Exact accepts a local file URL or a file representation. For text, the source must offer an attachment, allow opening in place or suggest a filename with an extension. A link or an inline selection of text or HTML does not count.

Dropping two books calls `receive` once with both entries in `e.files`, in order. Pass each `path` to the [same Swift importer as the file picker](../../@main/modules/AUTHORING.md#read-a-picked-file-in-place). The shelf stays highlighted while files copy. A new drag ends the previous hover without cancelling the copy. If any file fails to copy or the target disappears, the app gets no drop and the copies are discarded. If the app calls no module that requires `fs.read` or `fs.write`, the action can read the metadata and Exact deletes the copies after dispatch. Otherwise Exact removes any remaining copies when the session ends.

Linux does not receive files dropped from other apps. To let a person choose files instead, use a [file input](controls.md#which-control-each-host-draws) on Android, iOS, macOS or Linux. `exact check macos` refuses a file input in an app with an `origin` collection.

On the web, an element with a `drop` action takes files of any type. To take only some, list them in `dropAccept` as in the `accept` of a [file input](controls.md#which-control-each-host-draws). To show where the files can be dropped, bind `dragenter` and `dragleave`:

```contract
component App:
  state over = false
  state got: Picked[] = []
  action enter:
    over = true
  action leave:
    over = false
  action receive(e: DragEvent):
    over = false
    got = e.files
  view:
    column padding=24 dropAccept="image/*, .csv" dragenter=enter dragleave=leave drop=receive:
      text (over ? "Drop it here" : "Drag pictures or tables here")
      for file in got key=file.path:
        text `${file.name}: ${file.size} B`
```

An action that reads the files needs a `pickFiles` function in a [trusted browser module](../../@main/web/DATA.md#trusted-browser-sources). The other words in `dropAccept` are `files` for any file, and `text/plain` and `text/uri-list` for text and links, whose data arrives in `e.items`. The web refuses `dragover` and the types of your own app. On macOS, Android and Linux, name one type of your app for an in-app drag.

An element hears only a drag that it takes, and the pointer shows whether it does. The list must match every file. Moving over the element’s own children sends nothing. If two targets are nested, the inner one decides, and the outer one does not take what the inner one refuses. When the inner target takes the drop, it receives `drop` and the outer one receives `dragleave`.

A browser tells the types of the files during a drag, but their names only at the drop. A file with another ending can therefore look accepted by `.csv` until then. The element receives `dragleave` instead of `drop`.

In an app with a target for files, a file that is dropped anywhere else does nothing. Without a target, the browser opens the file and leaves the app. A file input still takes files, and text and links keep the browser’s behavior.

To reorder rows in a vertical virtualized list, use a stable string key for each row. Give each row a grip with `reorderFor` naming the list, `touch-action="none"` and an accessible name. In the list’s `reorderdrop` action, move the first key before the second key, or to the end if the second key is `none`.

The web, iOS, Android, Linux and macOS support reordering within a vertical list. On iOS, Android and the web, a small collection can use a fully mounted wrapping grid instead. On macOS, leave `reorderGroup` unset. Drag a grip toward either edge to scroll. Escape cancels the drag. On macOS, with the grip focused, press Command+Option+Up or Command+Option+Down to move one row. VoiceOver offers Move up and Move down where those moves are available.

On the web, focus the grip and press Space or Enter to lift the row. Up and Down move it, and the list scrolls with it. Left and Right move it to the list before or after it in the same `reorderGroup`; in a grid, each arrow moves the tile that way. Space or Enter drops the row. Escape or Tab puts it back. Exact takes Space and Enter on a grip, so a `keydown` on the grip does not receive them. A screen reader says nothing about the place of the row while it moves. In the `reorderdrop` action, write the new place to a [live region](accessibility.md#announce-a-result).

In a standalone iOS or macOS app, use the same action to reorder a [sideways list](#long-and-grouped-lists). Give each clip its own width. The estimate is for clips the list has yet to measure.

```text
list id="strip" virtualized=true display="flex" flex-direction="row" height=72 width=220 gap=8 estimated-item-width=90 reorderdrop=moved:
  for clip in clips key=clip:
    column width=(clip == "A" ? 60 : clip == "C" ? 140 : 90) height=72:
      box reorderFor="strip" touch-action="none" width=36 height=30 aria-label=`Move ${clip}` background-color="#1166aa"
      text clip
```

Drag the grip to either edge to scroll. A swipe elsewhere scrolls without moving a clip. With `direction="rtl"`, the first clip starts on the right. As you scroll left, `scrollLeft` becomes negative. The scroll event still counts `firstVisibleOffset` from the leading edge of the first visible clip. In either direction, dropping A before D calls `moved("A", "D")` once. Cancelling leaves the order alone. VoiceOver offers Move left and Move right where possible. On macOS, use Command+Option+Left or Right on the focused grip.

Keep the move within one list and omit `reorderGroup`. The preview, `exact dev ios`, web, Android, Linux and Windows cannot reorder a virtualized strip.

On macOS, use a virtualized list without a reorder group. Add `dataTransfer=DataTransfer(effectAllowed="copyMove")` to the grip to let Option-drag copy a row. Take a third parameter in the action, as in `action drop(key: string, before: string?, e: ReorderEvent)`. When `e.dropEffect == "copy"`, keep the original and insert a copy with a fresh key at the indicated position. Otherwise `e.dropEffect` is `"move"`. You can press or release Option while the pointer rests. The cursor shows which operation will run when you release the mouse button.

`exact check` refuses `effectAllowed="copyMove"` on a grip for the web, iOS, Android, Linux and Windows. In an app that also runs on the web, iOS, Android or Linux, write the grip twice, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md). The grip then copies or moves on macOS and only moves elsewhere:

```text
if page.platform == "macos":
  box reorderFor="steps" touch-action="none" aria-label="Move" dataTransfer=DataTransfer(effectAllowed="copyMove") width=40 height=40
else:
  box reorderFor="steps" touch-action="none" aria-label="Move" width=40 height=40
```

Windows also refuses `reorderFor` and `reorderdrop`, with or without `dataTransfer`.

If you mix move-only and copy-enabled grips, check the source key in your action. Once the source row is recycled, the list accepts a copy if any mounted grip allows it.

On iOS and macOS, a grip can move all the selected rows of a virtualized list. Bind the selection with `bind`, and take the keys as `string[]` in the action:

```text
action move(keys: string[], before: string?):
  let rest = rows.filter(row => !keys.includes(row))
  let at = match before { case some(row) => rest.indexOf(row), case none => rest.length }
  rows = rest.slice(0, at).concat(keys).concat(rest.slice(at, rest.length))

list id="rows" virtualized=true bind=selected reorderdrop=move height=400:
  for row in rows key=row:
    row height=44:
      box reorderFor="rows" width=44 height=44 touch-action="none" aria-label=`Move ${row}`
      text row
```

The grip of a selected row lifts the selection, also the rows that are scrolled out of view, and one gap shows the room they take. The grip of another row moves that row alone. The action runs once for each drop. `keys` holds the moved rows in the order of the list, and `before` is a row that stays, or `none` for the end. The keyboard and VoiceOver moves carry the selection too. The rows of one drop come from one list, and a list whose action takes `string` accepts one row at a time.

On iOS and the web, a `grouped` or `inset-grouped` settings list can reorder one section. Give that section a loop over distinct strings, with the string itself as the key, or over records, with a distinct string field such as `item.id` as the key. Each section can start with a text header.

A `row`, `button` or `link` without a grip keeps its place. It can stand before or after the loop, like “Add…” here, or in another section.

```text
list id="choices" height=360 listStyle="inset-grouped" reorderdrop=drop:
  section:
    header:
      text "Agents"
    for name in rows key=name:
      row height=60:
        box reorderFor="choices" width=44 height=44 touch-action="none" aria-label=`Reorder ${name}`:
          image "symbol:reorder" width=18 height=18
        text name
    button "Add…" press=add
```

Set the list and row heights to at least 44. Put the 44 by 44 grip first and the text second. You can omit the icon. If the label is missing or blank, the grip’s name is “Reorder” followed by the key. Set `aria-disabled=true` to prevent dragging that row.

The action receives `none` after the last row with a grip, even when “Add…” or another section follows. Both `from` and `to` are `"choices"`. Leave `virtualized` and `reorderGroup` unset.

### Drop on a tab

A tab with `dropAccept` and `drop` takes a drag from the same app in a [native tab bar or sidebar](navigation.md#tabs) of iOS and macOS. Add `dropAccept="x-exact/card" drop=receive` to the **Review** tab of the [example above](#open-a-menu-from-a-tab) and a card can be dropped on it.

The action gets the same `DragEvent` as from any other target, and runs once. A drag that leaves the tab or is cancelled runs no `drop`. If a tab disappears under a drag, move the pointer out of its old row and onto the new target before releasing. Releasing alone cannot redirect the drop.

- On iPadOS 18 or later, the system opens a tab when a drag rests on it. The tab’s `press` action runs once and the drop still arrives.
- The **More** button takes no drop for the tabs it lists. On iOS 16 the native tab bar receives no drag events. `exact check ios` warns even if a tab listens only for `dragenter`, `dragover` or `dragleave`.

### Reorder a grid of tiles

On iOS, Android and the web, people can drag a tile to another place in a grid. The other hosts refuse the grid when you check the app.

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

On the web, focus a handle and press Space to lift, use the arrows to move, then press Enter to drop or Escape to cancel. VoiceOver on iOS and TalkBack on Android offer “Move earlier” and “Move later” in list order.

## Gestures and pointer events

| Event | Calls its action | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- | --- |
| `longpress` | After a long press | Yes | Yes | Yes | Yes | Yes |
| `dblclick` | After a double click or tap | Yes | Yes | Yes | Yes | Yes |
| `swipeleft`, `swiperight` | On release after a sideways drag of at least 64 points by default | Yes | Yes | Yes | Yes | Yes |
| `hover` | With `true` and `false` as the pointer enters and leaves | Yes | Yes | Yes | With a `PointerEvent` | Yes |
| `pan` | With the distance moved | Yes | Yes | Yes | Yes | Refused |
| `pointerdown`, `pointerup` | With a `PointerEvent` | Yes | [Yes](#track-one-hold) | Yes | [Yes](#track-one-hold) | [Yes](#track-one-hold) |
| `pointermove` | With a `PointerEvent` | Yes | [Yes](#track-one-hold) | Yes | [While held](#track-one-hold) | [Yes](#track-one-hold) |
| `pointercancel` | With a `PointerEvent`, when the system takes the pointer | Yes | Yes | Yes | [Yes](#track-one-hold) | [Yes](#track-one-hold) |
| `wheel` | With a `WheelEvent` | Yes | Refused | Yes | Refused | Refused |

"Not yet" means that `exact check` accepts the event, but the host does not send it yet.

Windows sends `hover`, `pointerdown`, `pointermove`, `pointerup` and `pointercancel`, and refuses the other events in this table.

For a short tip, set `title` on the element. On a Mac, AppKit shows it. On an iPad, rest a mouse or trackpad pointer over the element for about two thirds of a second. Move to the next day to see its title. A press, a scroll or leaving the element hides the tip.

```contract
component App:
  state open = false
  action openDay:
    open = true
  view:
    column:
      row:
        button "12" width=48 height=48 title="Tuesday, 12 May · 18 minutes" press=openDay
        text "13" width=48 height=48 title="Wednesday, 13 May · No activity"
      if open:
        text "18 minutes on Tuesday"
```

Only the first day needs a `press` action. One tap opens it. On iPad the tip works on page elements with their own box, including plain text. It does not appear for a run inside a paragraph, on iPhone or on touch. For VoiceOver on iPad, use [`aria-description`](accessibility.md) on the control. Keep information everyone needs visible.

Declare the gesture on the element that handles it. For a left swipe, use `gesture="swipe(left)" swipeleft=remove`. Linux refuses `touch-action="pan-y"` but accepts this gesture. On Linux, `longpress` works as the first step of a hold and drag (`gesture="long-press(duration=0.35); pan; sequence(0, 1)"`), and `dblclick` works on a photo with `gesture="photo-transform(min-scale=0.6, max-scale=3.0); tap(taps=2); simultaneous(0, 1)"`.

On macOS, `gesture="long-press" longpress=open` uses the system hold duration. To choose the delay in seconds, use `gesture="long-press(duration=0.6)"`. The action runs while the mouse button is down. Releasing it after the action runs skips `press`.

On macOS, `dblclick` needs no `gesture`. If the element has a `gesture` for another event, add `tap(taps=2)` to it. Each click runs `press` at once, so one click can select a card and a double-click can edit it:

```contract
component App:
  state selected = false
  state edits = 0
  action select:
    selected = true
  action edit:
    edits = edits + 1
  view:
    column:
      button "Travel" press=select dblclick=edit aria-pressed=selected
      text `Edits: ${edits}`
```

A button, a box, a text, an image and an SVG can take `dblclick` there. `exact check` refuses it on every other element, such as a field, a list, a scroll view or a video. Menu, toolbar and status items do not send it. macOS also refuses a `dblclick` action that takes a `TapEvent`. To read where the click was, take a `MouseEvent` in `press`. Its `detail` is 2 on the second click.

See [Motion and gestures](motion.md#gestures) for the gesture clauses, their defaults and examples of drag handles.

### Start a pan at one side

On iOS, macOS, Android and the web, `-exact-pan-start` limits where the `pan` of an element can start. Give a side and a distance in pixels, such as `"inline-start 24px"`. The sides are `left`, `right`, `top`, `bottom`, `inline-start` and `inline-end`. This page opens a drawer from its leading edge, and closes it from anywhere:

```contract
component App:
  state shift = 0
  action pull(dx: number, dy: number):
    shift = max(0, min(280, shift + dx))
  action settle(vx: number, vy: number):
    shift = shift + vx * 0.2 > 140 ? 280 : 0
  view:
    column width="100%" height="100%" touch-action="pan-y" translate=`${shift}px 0px`
      pan=pull
      panrelease=settle
      -exact-pan-start=(shift > 0 ? "auto" : "inline-start 24px")
      text "Inbox"
```

The distance is measured from the element's own box, where it is on the screen when the finger lands. `inline-start` is the left side in left-to-right text and the right side in right-to-left text. A pan that has started continues outside the strip. A drag that starts elsewhere runs no pan handler of this element, and a `pan` on an element around it can take the drag. `auto`, the default, starts the pan anywhere. Write each value as a literal, on the element with `pan` and without a `gesture`.

Changing the band during a drag affects the next contact. On iOS, a swipe from the edge of a pushed page still gives the system Back gesture priority.

### Turn a pan off

On the web, iOS and macOS, `pan=(off ? none : action)` turns the `pan` of an element off while the condition is true. This card stops taking grading drags while its owner draws on it, and the button in it still works:

```contract
component App:
  state drawing = false
  state shift = 0
  state grade = "none"
  action move(dx: number, dy: number):
    shift = shift + dx
  action release(vx: number, vy: number):
    grade = shift > 80 ? "good" : "again"
    shift = 0
  action cancel:
    shift = 0
  action mode:
    drawing = !drawing
  view:
    column height=200 touch-action="pan-y" translate=`${shift}px 0px`
      pan=(drawing ? none : move)
      panrelease=release
      pancancel=cancel
      button "Draw" press=mode aria-pressed=drawing
      text `Grade: ${grade}`
```

Turning the pan off ends a drag at once. The element gets one `pancancel` and no `panrelease`. Without a `pancancel` handler, it gets one `panrelease` with a velocity of zero. A contact that has not become a drag ends without an event. The element and its children stay the same, so a field keeps its text and a canvas its drawing.

While the pan is off, a drag can go to a `pan` on an element around it. A pan that is turned on again starts with the next contact. Write `none` on either side of the choice. `touch-action` does not depend on the condition. Only `pan` takes one.

`exact check` refuses the condition on Android. There, name one action in `pan=` and draw the content in a box without `pan` while the pan is off.

### Place a card beside the hovered element

On the web, iOS, macOS, Android and Linux, take a `PointerEvent` to tell which pointer entered or left a toolbar item. The offsets start inside the item's border.

```contract
component App:
  state report = ""
  action over(inside: bool, e: PointerEvent):
    report = `${inside} ${e.pointerType} ${e.offsetX},${e.offsetY} ${e.shiftKey}`
  view:
    column:
      box id="pad" width=160 height=80 hover=over
      text report
```

On Android, take both arguments on the canvas. A handler that takes only the boolean can receive events from a module’s native view, but the canvas won’t call it. Android refuses the pointer on text fields, `iframe` elements, native views and inline text. For a word in a paragraph, put `hover` on the outer `text`.

A mouse click on the item keeps it hovered. If the item becomes disabled or covered, it gets one leave. A removed item gets no event. If an item moves under a resting pointer, it gets its entry on the next pointer event.

On the web, iOS, macOS and Linux, read `e.target` to identify the row.

```contract
component App:
  state log = ""
  action over(inside: bool, e: PointerEvent):
    log = `${inside} ${e.target} ${e.offsetX},${e.offsetY} ${e.shiftKey}`
  view:
    column:
      box id="row" height=60 hover=over:
        text "Row"
      text log
```

The offsets start just inside the row's border. The target is the row's ID, even over its label. A leave without a position gives zero for both offsets and both client coordinates. The [pointer fields](contract-grammar.md#pointer) describe what each host sends.

On iOS, if a touch handler saves its event in state, read `e.target` directly in the hover action because `exact check ios` can reject a read through a local copy of `e`.

On iPadOS, when an inline `text` wraps, the offsets start inside the border on the line under the pointer. Where the border stops at a line break, the next line starts at offset zero. Over a letter, `e.characterRange` counts from the start of the paragraph, even when the word has its own `press` action.

On the web, iOS, macOS and Linux, an action for `hover` can take a `HoverEvent` after the boolean. `x`, `y`, `width` and `height` are the element's box, measured from the viewport. An element inside a paragraph can wrap, so its box is the part in the line under the pointer. When the pointer leaves, the four numbers are zero.

```contract
component Task:
  state open = false
  state left = 0
  state top = 0
  action point(inside: bool, e: HoverEvent):
    open = inside
    if inside:
      left = e.x
      top = e.y + e.height + 4
  view:
    main width="100%" height="100%" position="relative":
      text:
        text "Waits for "
        text "Review" padding="0 6px" border="1px solid -exact-separator" border-radius=6 hover=point
      if open:
        text "Two people have it open." position="absolute" left=left top=top
```

### Give a button its own hit shape

A button takes a press anywhere in its box. To keep the corners out, put the button in a box with a `border-radius` and `overflow="hidden"`. On the web, iOS, Android and macOS, a press outside the rounded edge then goes to what lies below. The clip would also cut off a shadow, so draw the shadow on a box around it. That box is square, so give it `pointer-events="none"`, and give the button `pointer-events="auto"`.

```contract
component App:
  state sent = 0
  action send:
    sent = sent + 1
  view:
    column gap=24 padding=40:
      column width="4rem" height="4rem" border-radius="2rem" pointer-events="none" box-shadow="0 4px 8px rgba(0,0,0,0.3)":
        box width="4rem" height="4rem" border-radius="2rem" overflow="hidden" background-color="AccentColor":
          button "Go" appearance="none" pointer-events="auto" width="4rem" height="4rem" press=send
      button appearance="none" width="100%" display="flex" flex-direction="row" justify-content="space-between" press=send:
        text "Sent"
        text `${sent}`
```

The second button does the opposite. It fills its row, so the empty space between its two texts takes the press too. For a capsule, set `border-radius` to half the shorter side. Linux and Windows refuse `box-shadow`, so leave it out there.

### Track one hold

On the web, iOS and Android, Exact sends `pointerdown`, `pointermove` and `pointerup` only for the primary pointer. With two fingers down, lifting the first ends the hold. The second finger doesn't take over. On iOS and Android, `e.isPrimary` is therefore true in these three handlers. On the web, an action that reads `e.isPrimary` hears every finger instead, and the field is true only for the first one. Use `e.pointerId` to tell the others apart.

An element with `pointerdown` and `pointerup` hears a press of the primary button and, once, the end of that press. On the web it hears the end wherever the pointer is by then, also when the browser cancels the press. These two handlers don't take the pointer: text inside can be selected, the controls inside keep their `press`, and the elements inside and around it hear the pointer too. To keep a press from the elements around this one, call `stopPropagation()` in the `pointerdown` action. On macOS, a button and the boxes around it can all hear the press. Unless a drag takes the pointer, an element under the release also hears `pointerup`. A listener on both paths hears it once. On iOS, Windows, Android and Linux, only the innermost element with a pointer handler hears a press.

To make an element that can be dragged, bind `pointermove` on it as well. On the web, a drag begins when the pointer has moved more than four CSS pixels. From then on the element captures the pointer: it keeps receiving moves and the release outside its bounds, the other elements hear no moves, and the drag ends without a `press`. An element around it that heard the press still hears its end. Save `e.pointerId` on `pointerdown` and handle only the moves and release that match it.

Use `pointerup` to clear the hold and `press` to activate the button. A tap sends `pointerup` followed by `press`. If the browser interrupts a captured touch, the button gets `pointerup` without `press`. In both cases, `e.buttons` is zero on `pointerup`.

To tell an interruption from a release, add `pointercancel`. The element then hears one of the two at the end of each press: `pointerup` for a release and `pointercancel` for an interruption. Without a `pointercancel` handler it hears `pointerup` for both.

On macOS and Windows, the same pattern works with the mouse. If the window loses focus during a hold, the button gets the end of the press once and no `press`. On Windows, the element that hears the press also hears the release, wherever it happens. If it has `pointermove`, it receives every move until then, also outside its bounds, and moving more than four layout pixels ends the hold without a `press`. A press on a slider, a scroll bar or a text field stays with that control, so the elements around it do not hear it. A slider sends the events of its own press.

On iOS, a button, box, range or text follows the first contact until it lifts or UIKit cancels it. Each new contact gets a new `pointerId`. A finger reports `"touch"`, Apple Pencil reports `"pen"` and a trackpad reports `"mouse"`. Moves report the last point of the frame. A scroll or a sheet that takes the touch cancels the hold without a `press`. Set `touch-action="none"` on the element to keep the page still while drawing.

For handwriting on the web and iOS, bind the four handlers on the drawing pad.

```contract
component App:
  state contact = -1
  state points: PointerSample[512] = []
  state strokes = 0
  action start(e: PointerEvent):
    contact = e.pointerId
    points = e.samples.slice(0, 512)
  action move(e: PointerEvent):
    if contact == e.pointerId:
      points = points.concat(e.samples.slice(0, 512)).slice(0, 512)
  action finish(e: PointerEvent):
    if contact == e.pointerId:
      strokes = strokes + 1
      contact = -1
  action discard:
    points = []
    contact = -1
  view:
    column gap=12:
      view aria-label="Pad" width=280 height=240 touch-action="none" pointerdown=start pointermove=move pointerup=finish pointercancel=discard
      text `${strokes} strokes, ${points.length} points in the last one`
```

Read `e.samples` in an action that takes `e: PointerEvent`. Each `PointerSample` gives `offsetX` and `offsetY` from the pad's inner border and `timeStamp` in milliseconds on the host's clock. A move gives all the measured points in order, including the latest one. Append the list once. A browser without coalesced events gives just the current point.

Start a fresh list on `pointerdown` and keep the event's `pointerId` until that contact ends. A press and a normal lift each give one sample. For a path, keep the first point in each run of identical positions. The pen can pause at a corner or lift at its last position. Commit on lift and clear the unfinished path on cancellation. A cancellation gives an empty list, even when it goes to `pointerup` because the pad has no `pointercancel` handler. The [drawing pad](../../@main/apple/tool/tests/gestures/strokes/app.contract) shows a complete example.

On Android, an element with one of the four events hears a finger, a pen or the main button of a mouse. It keeps the pointer until the end, also outside its bounds. `e.pointerType` is `"touch"`, `"pen"` or `"mouse"`, and `e.pressure` is 0.5 on a screen that can't measure it. `pointermove` comes only during a hold, when the point has changed. Android gathers the moves of a frame, so you usually get one for each frame, with its last point.

A hold on Android ends with `pointercancel`, and no `press` follows, when:

- The finger moves more than a few points, in any direction, and the page or a list around the element can scroll. To keep a finger that moves sideways, set `touch-action="pan-y"` on the element. To keep every finger and hold the page still, set `touch-action="none"`.
- A dialog or a sheet opens, or the person leaves the app or goes back.
- A long press opens a `contextmenu` or selects text.
- The app disables or hides the element, or another page covers it.

As on the web, a `pan` or a `gesture` shares the finger with the elements in it: a drag ends their hold with `pointerup` and without a `press`.

An element that an `if` removes during a hold hears nothing more, so end the hold in the action that removes it. A text field, an `iframe`, a native view and a `text` inside another `text` send no pointer events on iOS or Android, and `exact check` refuses the handlers on them. TalkBack and a keyboard send only `press`.

On Linux, an element with one of the four events hears the main button of a mouse, the first finger or a pen, and keeps it until the end, also outside its bounds. `e.pointerId` is always 1. With `pointermove`, it also hears a mouse that moves over it with no button down, and a drag of more than four CSS pixels ends without a `press`. When a page or a list scrolls with the finger, or a `gesture` takes the drag, the hold ends with `pointercancel`. To keep the finger from a scroller, set `touch-action="none"` on the element. Linux refuses other values there. A dialog that opens also ends the hold with `pointercancel`, and so does the app when it disables the element. A text field, a `select`, a checkbox, a switch, a slider, a scroll bar or a date, time, color or file input inside the element keeps its own press. As in a browser, a finger on a `scroll` or a list inside the element scrolls it, whatever the `touch-action` of the element, and ends the hold with `pointercancel`. To hold a `scroll` still, set `touch-action="none"` and a pointer handler on the `scroll` itself. A `dialog` also hears a press on its backdrop. As on the web, `offsetX` and `offsetY` are then measured from the dialog and can be negative.

On Linux, `exact check` refuses the four events on a text field, an `iframe`, a native view, a `text` inside another `text`, and an element inside a button or a link. An app with Rust queries, local reminders, live activities, signed updates, server regions or a game can't use them on Linux yet. An app with native modules or [`copyText()`](../../@main/modules/BUILTINS.md#copy-text) and no collection can use them if it does not call `openWindow()`.

This button records while it is held. A finger that scrolls away discards the recording, and a tap opens the chat. It works on every host:

```contract
component Record:
  state recording = false
  state status = "Hold to talk"
  action start(e: PointerEvent):
    recording = true
    status = "Recording"
  action send(e: PointerEvent):
    recording = false
    status = "Sent"
  action discard(e: PointerEvent):
    recording = false
    status = "Discarded"
  action openChat:
    status = "Chat open"
  view:
    column:
      button "Talk" pointerdown=start pointerup=send pointercancel=discard press=openChat
      text status
```

The next example follows a finger or mouse and uses the same cleanup for release and cancellation.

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

On macOS it plays one of the trackpad's three [feedback patterns](motion.md#press-feedback). A Mac without a haptic trackpad does nothing.

On Android the active view requests [touch feedback](https://developer.android.com/develop/ui/views/haptics/haptic-feedback) without the `VIBRATE` permission. The device and the user's touch feedback settings determine what plays.

On the web the command uses `navigator.vibrate` when available. Selection and impacts request one pulse, success and warning request two, and error requests three. The browser and device decide whether to vibrate.

To replace an iOS cue with your own pattern, see [Core Haptics patterns on iOS](ios-haptics.md).
