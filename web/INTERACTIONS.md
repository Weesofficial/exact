<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Browser interactions

## Pull to refresh

Set `refresh=reload` on the scroll container and bind `refreshing` to
the state that tracks the request. At the top, pull down at least 64 CSS
pixels with one finger and release. A line marks the threshold. Set
`refreshing` to true when the request starts and clear it on success
or failure to allow another pull. Keep a refresh button for keyboard
and mouse users.

## Float a video

Give a URL-backed `video` an `id` and call `requestPictureInPicture(id)` from a press. Keep the player mounted. The browser uses that same video in the floating window.

```contract
type Page = { pictureInPictureEnabled: bool }

component App:
  resource page = exactPage() as shape Page
  state status = "Inline"
  action start:
    requestPictureInPicture("clip")
  action stop:
    exitPictureInPicture()
  action entered:
    status = "Floating"
  action left:
    status = "Inline"
  action refused(reason: string):
    status = reason
  view:
    column:
      video "/clip.webm" id="clip" controls=true playsinline=true enterpictureinpicture=entered leavepictureinpicture=left pictureinpictureerror=refused
      if page.pictureInPictureEnabled:
        button "Float video" press=start
        button "Return to page" press=stop
      text status
```

`pictureInPictureEnabled` tells you whether the browser offers the API. A request can still fail if the video has no metadata yet or the browser requires a fresh press. Use the enter and leave events to update the readout even when the viewer uses the browser's own controls.

Pass the ID of one mounted video to `requestPictureInPicture`. If the ID is missing or ambiguous, or the video or an ancestor is inert or marked `aria-hidden="true"`, Exact skips the request.

The video's `pictureinpictureerror` handler receives the browser's error name, `NotSupportedError` for a missing API or `UnknownError` for a failure without a valid name. If you remove a video with a pending request, Exact waits for the outcome and asks the browser to close any resulting window before releasing the source. The original handler can still receive events while that page is active.

Omit `disablepictureinpicture` to allow a request. Set it to `true` to ask the browser to prevent one.

### Float a video in an app

The same commands, events and `disablepictureinpicture` work in Android apps and in standalone iOS and macOS apps.

`pictureinpictureerror` receives one of these names:

| Name | Reason |
| --- | --- |
| `InvalidStateError` | The video has not loaded or has `disablepictureinpicture=true` |
| `NotSupportedError` | The device has no floating windows. An iPhone in the simulator is one |
| `NotAllowedError` | The system opened no window. iOS and macOS wait two seconds for it. On Android, a person can turn picture in picture off for each app |
| `UnknownError` | The window failed to open |

Linux and Windows apps read `false` for the capability and must leave out the commands and events.

#### iOS and macOS

On iOS, the film plays on behind other apps, so add the `audio` background mode to `app.json`. The commands, events and automatic entry all need this mode.

```json
{ "host": { "ios": { "backgroundModes": ["audio"] } } }
```

On iOS, set `canStartPictureInPictureAutomaticallyFromInline=true` on the main video to let it float when the viewer goes Home. This works with or without controls. The video must be visible and playing, and the viewer must allow automatic entry. macOS has no automatic entry from inline video. Omit the attribute there and on the web.

The system's own button appears on a video with `controls=true`, unless you set `disablepictureinpicture=true`. On iOS it needs the background mode above. On macOS it needs one of the commands or events in the app, or `disablepictureinpicture=false` on the video.

- The window stays open when the person goes to another page, also when the video's page leaves the stack. Its return button brings back a page that others cover, unless one of them handles Back itself with `navigationBack`. Call `exitPictureInPicture()` from any page to close it.
- If your app removes the video from a page that stays, the window closes.
- The person's close button also pauses the film.
- On macOS, the controls leave the page while a window from `requestPictureInPicture` is open.

#### Android

Android shrinks the whole app to the small window. Exact shows only the video there and hides the rest of the page, so you write nothing for it. The page keeps its size and its scroll position.

- The build declares picture in picture in the Android manifest when the app uses one of the commands or events, or sets `canStartPictureInPictureAutomaticallyFromInline=true` on a video. `app.json` needs no setting.
- With that attribute, a visible, playing video also floats when the person leaves the app, for example with Home. [Play video and audio](../modules/BUILTINS.md#play-video-and-audio) has an example and covers dialogs and several videos.
- The video plays on while the person uses another app. Your app can still pause it, change its source or go to another page.
- The window has a Play or Pause button. A video that the person pauses there stays paused when they return to the page, whether they expand or close the window.
- When the person expands the window, the page returns with the video in it. If your app has gone to another page, the video stops and keeps its place.
- When the person closes the window, the app goes to the background and its player closes. When they come back, the video is at the same place and resumes if it was playing.
- `exitPictureInPicture()`, `disablepictureinpicture=true` and removing the video close the window in the same way.
- `pictureInPictureEnabled` is `false` on a device without picture in picture.
- A video with `alpha="stacked"` cannot float and reports `InvalidStateError`.

## Early input

A person can type, tick a checkbox or press a button before a page's script runs. By default, Exact records early input on admitted pages and delivers it once the script runs. When an admitted page has a `press` or `submit` and its script is part of the page, edits and actions are delivered in order, and an action sees the values the controls showed at the time. Other pages still build and work. Exact leaves their controls alone until the script runs, and keeps early edits and presses only as the next paragraphs describe.

A release page can show its buttons before its script has arrived. If the page is not admitted, it keeps each press on a `button`, and on a `label` element with a `press`, and runs the actions in order once the script has run. An action then reads the state of that moment. A field's `input` action receives the draft that was on screen when you pressed Save. Its `change` action receives each committed value, even if you return to the field and type again before the script loads. A press on a label around a checkbox runs the label's action once, although the browser clicks the checkbox too. Exact skips a press if its button has been removed, disabled or made inert by then, or if its element has become another button, for example because a `persist` state shows other content. Some buttons wait for the script, and an early press on them runs no action: those with another event handler, a label around a control with its own `press`, and those whose action needs more than the state that the page shows, such as a command (`copyText`, `showModal`), a call to a module, a `persist` state, a state that a timer or a loaded image sets, loaded data or the viewport. An action can use `focus` and `selectText`, but the focus stays where a person has moved it since. An action can also move to another page or read the route. Its early press counts only if the page opens at the address it was published for, without a fragment or a query that the app reads, and not after a reload or a return by Back that restores more visits. A button in a loop, an `if`, a `match` or a component with several uses also waits if any loop, key or condition of the app depends on one of these or on what a field edits. Its early press counts only if no other press ran before it, because that press can have changed the item. Some pages keep no presses: a page of an app in which the action of an image, a player, an edit or a focus event calls a module or runs a command that can open or close something or change a field, such as `showModal`, a visit restored after a reload or a return by Back in an app that draws several visits of a tab, several tabs, or pages that keep their state, and any page of an app with a root that captures keys.

Such a page also keeps the choices made in a `select`, a checkbox, a switch, or a range, colour, date or time field with an `input` or `change` action. Once the script has run, each `input` and `change` action of a control runs once with its last choice, before the next press, and in the order in which the controls and the text fields were last used. A choice that the browser restores after a reload or a return by Back runs nothing. A choice in a loop, an `if`, a `match` or a component is not kept if a loop, key or condition of the app depends on more than the state that the page shows. The exceptions for whole pages named above also apply, except that a command in another action does not matter.

Some release pages fetch their script from `regions/` on first interaction. Others use `<script defer>`, which four or more pages can share. These pages keep `submit` events and button presses even when the page is outside admission. A page with a shared script records presses from the first control, while the rest of the markup is still arriving.

These pages also keep clicks on widgets such as `text "Apple" role="option" press=pick` and on marks such as `text "▸" aria-hidden=true press=open`. Give the same action to a named control because screen readers skip the mark. Exact skips clicks inside links when recording presses.

When the script runs, Exact replays the events. It skips a press if the pressed element has been removed, disabled or made inert. A replayed press also opens the popover or dialog that its button names.

A replayed action can read a field's latest value. For example, if a field contains `a` when you press Save and `ab` when the script runs, Save can read `ab`. If Save clears the field, the next replayed action can read an empty string.

A page is admitted only when every control and every button on it is plain. A control is plain when: (1) its `value` or `checked` reads one state directly, that state is the page's own (a state of the root component, or of a component placed once and not inside a `for`), and no other control reads it; (2) its `input` or `change` action only stores its argument in that state, with no branch, call or second assignment, nothing else assigns that state, and a text field has an `input` action, not `change` alone; (3) nothing else about it reads a state that a control or a press changes: not `disabled` or any other attribute or style, not an option or child, not an `if`, `match` or `for` around it, not an element around it, and not the route when a press navigates; (4) it is not inside a `for`. A `button`, and a checkbox, range or `select` with a `press`, is plain by (3), and its action reads controls' states directly, not through a `derive`. A `press` on a text field or another element is not plain, nor is a checkbox, range or `select` with a reader on a page with no `press` or `submit`.

Before the page's script runs, Exact records image, video and audio events that have an action. For frames it records `load`, and [previews keep their messages](#preview-another-app). It delivers these events in order once the script runs. Each action receives the time, duration or error from the moment of the event. On an admitted page, presses and edits keep their place among these events.

If an action replaces a source, Exact drops pending events from the old load. A seek also supersedes any remaining recorded `timeupdate` events for that player. On a page that records media events, replaying an earlier action preserves a later play, pause or seek made with the player's controls. This also applies when the action belongs to another element. When several early presses start and stop the same player, the last press wins. If the page's initial `paused` setting cancels an automatic start, the app receives neither the start nor the stop.

After `pass: Built N files`, the build says what early presses do on the pages that are not admitted, carry their own script and have a button or label with an action. For a page that keeps presses it names up to five actions that wait for the script, with their file, line and column in the Contract. The note asks for no change. For the full list, run the build with `--json` and read each page in `result.control_needs`: `early_presses` lists the buttons that wait, `early_input` gives the condition that keeps the page from admission, and `early_input_source` gives its place in the Contract file when there is one.

## Keyboard focus in groups

Use `button role="tab"` in a `tablist`, `button role="radio"` directly inside a `radiogroup`, or buttons inside a `menu`. Arrows move focus within the group and skip disabled members. Radio arrows press the new radio, so bind its `press` action to update `aria-checked`. In a menu, Up and Down move focus. Home and Page Up focus the first available item, End and Page Down the last. These keys do not activate a command. A tab list takes Left and Right, or Up and Down with `aria-orientation="vertical"`. A key handler on the group or one of its members takes over navigation.

When a `role="menu"` with `popover="auto"` opens from its button, focus moves to its first available button or link. Press Enter or Down on the button to start there, or Up to start at the last one. An item with `autofocus`, or focus that your app sets elsewhere, takes precedence. If the items load later, the menu takes focus when one becomes available.

On the web, a `keydown` action around the menu button hears each arrow once, after the button handles it. To cancel opening, call `preventDefault()` in a `keydown` action on the button itself. A key handler on the menu or one of its items turns off automatic focus, so move focus yourself.

A tab list, radio group or menu that uses Up and Down or has a key handler keeps those arrows. So does a grid or vertical toolbar with built-in keys, or with a `keydown`, `keycapture` or `keyup` action on it or on an element between it and the button. A `keyup` action on the button or on any toolbar around it also reserves both arrows. Only the nearest group counts, so a button in a horizontal toolbar inside a grid still opens its menu. So does one in a dialog or popover inside the grid, unless the grid has a `keydown` action. Elsewhere, such as in a horizontal toolbar, a `keycapture` action that uses an arrow needs `preventDefault()` to keep the menu closed.

A `role="menu"` with `popover="auto"` closes when Tab or Shift+Tab moves focus out of it. The menu stays open when focus moves into a popover opened from it. To keep the menu open and focus in place, call `preventDefault()` for the `Tab` key in a `keydown` action. Put that action on an element around the menu to keep the built-in arrow keys.

Give each tab button or link `role="tab"`. Set `aria-controls` to the ID of its `role="tabpanel"` and mark the selected tab with `aria-selected=true`. On first entry, Tab focuses the selected tab or the first available tab. Arrows move focus without changing selection. Enter activates the focused tab. Tab leaves the list for the next control.

On a page with only fixed tab lists, each list linked to a panel gets one Tab stop. When focus leaves the list, that stop follows the selected tab. Use literal IDs and roles or choose among literal values. If a panel appears conditionally, set `"web_mounted_references": true` in `app.json`. The list returns to native Tab order whenever none of its tabs names a mounted panel. Empty references and links to tooltips do not count.

Radio groups without key handlers keep one Tab stop, and on pages that already use focus recovery, all tab lists without key handlers do too. When focus leaves one of these groups, its stop moves to the selected tab or checked radio. If no available member is selected or checked, the stop stays on the last focused one.

Lists whose tabs can disappear or become disabled also keep one Tab stop. When you replace a focused tab, give both buttons the same `aria-controls` value naming one panel. The replacement takes the focus if it is available and no other tab names that panel before or after the change. The panel can mount later.

Otherwise, removing or disabling the focused tab moves focus to the next enabled tab, or back one at the end. An explicit `focus(id)` in the action that removes or disables the tab takes precedence. An embedded tab list also respects focus moved outside its shadow root.

On the web, macOS and Linux, a `role="toolbar"` and a `role="grid"` each get [one Tab stop and arrow keys](../docs/site/pages/controls.md#toolbars-and-grids). All three move focus within the group when the focused control is removed or disabled. In a web toolbar with built-in keys, focus moves to the next available control in the previous order, or the preceding one at the end. A new button gets focus only if no previous member is available.

On iPad with a keyboard, a `role="grid"` also gets one Tab stop, arrow keys and focus recovery. Put each line of cells in a `role="row"` and give each cell `role="gridcell"`. iOS refuses `role="toolbar"` unless it has `toolbarPlacement="bottom"`. For a row of buttons in the page, use `role="group"` there. Exact adds no arrow keys to that group.

On the web, macOS, Linux and iOS, a `keydown`, `keycapture` or `keyup` action on a toolbar or grid with built-in keys, or on an element inside it other than a text field, turns those keys off. A text field in the group keeps its own keys and Tab stop.

On Android, each control in a toolbar or grid keeps its own Tab stop. Exact supplies no arrow keys. A focused button, link, checkbox or switch sends no `keydown` to itself or the group. If that control disappears or becomes disabled, keyboard focus moves to a nearby available control in the group.

To handle a web toolbar’s keys yourself, use a `keydown` action, bind the `tabindex` of its buttons and keep the index in state within the bounds of the list. If the focused button disappears or becomes disabled, an available button you mark with `tabindex=0` takes precedence over a neighbour.

## Show selected words

Double-click **west** in “The west gate” and the [selection app](tests/app-data-browser.test.mjs) shows `Selected: west`. This also works if you select the word before the module loads.

- In Contract, declare `resource selection = exactSurface("selection") as shape Pick`, where `Pick` has a `words: string` field.
- When your linked `app-sources` module starts and on each `selectionchange`, call `globalThis.exact?.surfaceRecord("selection", JSON.stringify({words: String(document.getSelection())}))`. Pass `null` to clear it. The `?.` lets the module also run on a page that does not read a record.

The page keeps its last value if you send bad JSON or exceed 16 MiB in UTF-8. If you send a number for `words`, Contract reports `failed(selection)` until you fix or clear the record.

Use this on live standalone pages with no canvas, declared worlds or account sign-in. To read a game’s state, [name its surface](AUTHORING.md#package-a-game-and-its-contract-hud).

## Find the width of a visible pane

To let the browser measure visits, set `web_routes.report_visible_visits` to `true` in `app.json`. Read the record in your routed app.

The page must have a pane for a visit. Use a named page in an `outlet`, or an element with `navigationKey` in a root that has a `navigationKey` too. A URL router that only switches the text in its view gives the browser no pane to measure.

```contract
type Pane = { id: string, interactive: bool, width: number }
type Visible = { entries: Pane[] }
component PaneSizes:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    text panes.entries.map(pane => `Visit ${pane.id} is ${pane.width} px wide`).join(", ")
```

Leave the setting off if your host already supplies `exact.navigation`. When it is on, calls to `surfaceRecord` cannot replace or clear the browser’s measurement. Your host can still supply other records.

Entries are in stack order. The width is the pane’s full width in CSS pixels. When a sheet opens, the pane behind it can still be visible and report its width while `interactive` is false. A `fullscreen` presentation starts a layer. Earlier visits are left out of the record until that layer closes, even if its background is transparent.

The first measurement arrives after layout. Match its ID to the visit you want to measure. An entry marked `interactive` can still contain a disabled button.

In the [Home and Detail example](tests/support/route-allocations.contract), opening Detail in a phone-sized window leaves only Detail in the list. Widen the window to see both visits. The same [host requirements](#show-selected-words) apply.

## Declare editor shortcuts

Use `keycapture` on the page’s outermost element for a shortcut such as `/` that should work before a control has focus. The handler also receives keys from focused descendants outside modal dialogs. Put shortcuts for a modal on the dialog or its children. A key that closes the dialog cannot also trigger a page shortcut or dismiss the sheet beneath it. Check the keyboard event’s `isComposing` flag before acting on Enter so a person can confirm an input method candidate without submitting the form.

For a standalone page, add `"web_shortcuts": {}` to the manifest and give a button or link `aria-keyshortcuts="Mod+K"`. The browser sets the attribute to `Meta+K` on Apple devices and `Control+K` elsewhere. Separate alternatives with spaces, as in `"Mod+K /"`. The document dispatches a matching chord to the first visible, enabled button or link in the active modal or app. A button reached by Tab keeps its native Space and Enter activation. An element with a widget role and `press` keeps its activation keys too. A pointer-focused toolbar button lets the app claim Space. A game receives unclaimed keys.

Plain Escape dismisses an open automatic or hint popover first. Once those popovers are closed, Escape can activate a shortcut. A manual popover leaves the Escape shortcut available. A shortcut such as `Shift+Escape` still works with any popover open.

While a text field has the focus, it keeps the keys that type or edit. These are every key without Command or Control, and with either of them A, C, V, X, Y, Z, the arrows, Home, End, Page Up, Page Down, Backspace, Delete and Insert. Any other chord, such as `Mod+Enter`, reaches its button. To take one of the field's keys, or to act on repeated keydown, list the chord's exact authored spelling in the manifest, for example `"web_shortcuts": {"in_editors":["Alt+K"],"repeat":["ArrowRight"]}`. Composition and keys already claimed by another handler pass through.

To keep a mounted action available while its toolbar is collapsed, list the button’s Contract `id` in `web_shortcuts.when_hidden`, for example `["next-frame","previous-frame"]`. Visible matches take priority. The same modal, disabled, repeat and editing rules apply.

With `web_routes.client_shell`, an unfocused page sends body key events to the single visible, active element with a `navigate` handler. An open modal blocks this fallback. The capture handler can stop the key before it reaches the bubble handler. On a same-origin link with a `press` handler, that action owns plain clicks. A `target` that is empty or `_self` (in any letter case) counts as no target. Modified clicks, downloads and other link targets keep the browser default unless the action cancels it.

## Reference a dynamic target

Set `"web_mounted_references": true` in the manifest if an invoker, ARIA reference or dialog command names an ID that changes or mounts conditionally. This requires JavaScript. A keyed row keeps the authored DOM ID while it is the only copy. If more copies mount, each gets its own row ID. The browser sets the reference when it finds one matching element in the mount or keyed row. It removes the reference if that target disappears or becomes ambiguous. With this option, `showModal` and `close` look for a unique dialog after the turn commits. A missing or ambiguous target leaves the turn's state changes in place. If a component with a `dialog bind=` mounts more than once, each copy opens and closes its own dialog. An action that calls `showModal` or `close` means the dialog of the component that declares the action, also when you pass the action to another component.

## Dismiss a dialog

Name the dialog so a screen reader announces its purpose when it opens. For a visible heading, give the heading `id="dialog-title"` and the dialog `aria-labelledby="dialog-title"`. Otherwise set `aria-label` on the dialog. The browser also accepts `title` as a fallback name. Both `aria-label` and `title` can read state.

Bind `close=dismissed` on the `dialog` to handle Escape, light dismissal with `closedby="any"`, and a native `command="close"` button. To keep the modal open, bind `cancel` and call `preventDefault()` in that action. After a successful save, call `close("dialog-id")` from the mutation’s completion action. If two dialogs share a selection slot, clear it in the close handler only when it still identifies that dialog.

In a dialog with `bind`, a `button` with a `value` and `command="close"` gives that value to the close action. See [Confirm before removing a row](../docs/site/pages/interactions.md#confirm-before-removing-a-row).

## Ask before leaving a page

Bind `beforeunload=leave` on the editor and call `preventDefault()` in `leave` only while edits are unsaved. The listener goes away when the editor unmounts. The [browser decides whether to ask for confirmation](https://html.spec.whatwg.org/multipage/browsing-the-web.html#steps-to-fire-beforeunload) and can skip the prompt if the user has yet to interact with the page.

## Show a tooltip

Put `interestfor` on a button or link. Give its popover a matching literal `id` in the same component, branch and row. You can reuse the same id in every copy of a component and every keyed row.

```text
component App:
  view:
    column:
      for label in ["Draft", "Report"] key=label:
        row:
          button label interestfor="tip" aria-describedby="tip"
          text ("Save " + label) id="tip" role="tooltip" popover="hint"
```

Android shows the text in a system tooltip beside the button on mouse hover or a long press. The tooltip stays for a moment after the finger lifts. If a long press already opens a menu or runs a gesture, hover still shows the hint. A tap runs the action. Android uses the system delay and ignores `web_tooltips`. Use text alone for a hint shared with Android or Windows. Android skips text hidden by `display="none"` or `opacity=0`. Put a context menu on the button or link, outside the hint.

Keep both attributes on iPhone and iPad. `aria-describedby` gives VoiceOver the row’s text as the control’s accessibility hint. UIKit draws no tooltip, even with an iPad pointer, and ignores `web_tooltips`. A tap still runs the action. If a button or action also opens the popover explicitly, UIKit keeps it as a panel. A `hint` panel dismisses automatically and a `manual` panel stays open until you close it.

On iOS, macOS and Android, the description follows changes to the text inside a box or row. Separate text elements contribute a space between them. Inline runs keep the spacing you write. If a text element’s `aria-label` becomes empty, its text supplies the description. On macOS, a visual hint can stand alone. To use a picture or a `for` loop as a description, put an `aria-label` on the popover.

On iOS, keep state and mutations outside a hint that opens only on hover. Pass their values in so the component that owns them stays in the scene. If you use `hidePopover("tip")`, give the panel an opener such as `popovertarget="tip"`. Use a unique id for a panel that an action opens from another component.

On the web and desktop, hovering or focusing the button from the keyboard opens the row’s hint above the scrolling content. Leaving the button, moving focus away or pressing Escape dismisses it. Pressing the button with Enter or Space cancels the delay or closes the hint and runs the usual action. Touch does not start a hover timer.

Set `web_tooltips.hover_delay_ms` and `web_tooltips.focus_delay_ms` in `app.json` to choose each delay. Both accept whole milliseconds from 0 through 65535. For each setting you omit, macOS uses its system tooltip delay. Linux and Windows wait 500 ms. On Linux the delays come with the installed app, and a live update does not change them. The other `web_tooltips` options below apply only on the web.

On the web you can also give the hint `id="hint" role="tooltip" popover="manual"` and reference it from the control with `aria-describedby="hint"`. Inside a dialog, put both elements in that dialog. In a keyed list, give each row its own pair. The browser shows the hint near the pointer after 380 ms or centered on a keyboard-focused control after 180 ms.

By default, Escape dismisses a visible hint and keeps focus on the control. During the delay, Escape cancels the hint and can still close a dialog or menu. Opening an automatic popover (`popover="auto"`) cancels a pending hint or dismisses a visible one. Opening another manual popover leaves the hint alone.

After Tab, moving the pointer inside another control replaces the pending or visible keyboard tooltip with that control’s delayed hint. A dialog that reopens under a stationary pointer keeps its keyboard hint centered on the focused control.

Use `aria-controls="hint"` when the hint repeats the button's accessible name. Use `aria-describedby` for additional help. To show the current platform’s shortcut, give the button `aria-keyshortcuts="Mod+Z"` and set `web_tooltips.show_shortcuts` in the manifest. A hint opened with `interestfor` or `aria-controls` shows ⌘Z on Apple platforms and Ctrl+Z elsewhere. With `interestfor`, a `popover="hint"` can show the shortcut without `role="tooltip"` and takes precedence over separate `aria-describedby` help.

```json
{"web_tooltips":{"dismiss_on_keydown":true,"placement":"below","viewport_inset":12,"show_shortcuts":true}}
```

With these settings, any key dismisses a pending or open hint and continues to its usual handler. Escape closes the active dialog, and shortcuts can still activate their buttons. A below-first hint flips above when space runs out. The inset reserves space on all four sides, in CSS pixels. A long hint wraps to its available width and fits within the available height.

Set `web_tooltips.ignore_drags` to `true` to prevent hover hints from opening as you drag across controls. Set `web_tooltips.dismiss_on_background_move` to `true` to cancel a pending or visible keyboard hint when the pointer moves over the page background. Keyboard focus stays on the control. Both settings default to `false`.

With `follow_on_resize: true`, a focused or hovered hint follows its target while the viewport or target resizes. Set `pointer_center_max_width: 160` to center pointer hints on controls up to 160 CSS pixels wide. Wider controls use the pointer’s entry position.

## Preview another app

A fixed preview needs only its URL, sandbox and title.

```contract
iframe src="https://preview.example.org/" sandbox="allow-scripts" title="Phone preview" width=320 height=480
```

To fit a hosted message with guest scripts disabled, leave `height` unset and use `max-height` to limit the frame.

```contract
iframe src="https://preview.example.org/message" sandbox="" title="Message" width="100%" frame-sizing="content-height" max-height=240
```

In the message’s initial HTML, [allow the embedding page’s origin](https://developer.chrome.com/blog/responsive-iframes).
For a reader at `https://reader.example.org`, include
`<meta name="responsive-embedded-sizing" content="allow-origins=https://reader.example.org">`.
Without permission or browser support, the frame keeps its usual sizing, as with `frame-sizing="auto"`.
Both values are literals. For local testing, a loopback HTTP URL works too.
Android accepts the same declaration and needs no permission from the message.

Exact adds the sizing permission to a local `data:text/html` document. This frame shows a received message with its scripts off.

```contract
iframe src=message sandbox="" title="Message" width="100%" frame-sizing="content-height" max-height=240
```

Here `message` is text such as `data:text/html,<p>Hello</p>`. For a bound `src`, set `"web_previews": {"origin": "data:"}` in `app.json`, or add `"data:"` to `origins` beside your servers. A literal document needs no setting. A local document on the web requires `sandbox=""`. Use a hosted preview if it needs scripts.

To preview a page on the same site, use a path from the site root.

```contract
iframe src="/embed/card" sandbox="allow-scripts" title="Card preview"
```

A literal path works without a manifest setting. For a bound path, set `"web_previews": {"origin": "'self'"}` in `app.json`. If you already list preview servers, add `"'self'"` to `origins` for either kind of path. Omit `allow-same-origin` on every frame because the page's frame policy applies to all of them.

For a bound server URL or a frame with `allow-same-origin`, declare the preview server in `app.json`, for example `"web_previews": {"origin": "http://localhost:4911"}`. For multiple servers, use `"web_previews": {"origins": ["http://localhost:4911", "http://localhost:4912"]}`. Publish again to change the list.

Serve the editor on a different port. Use HTTPS in deployment. An HTTP preview that retains its origin also needs an HTTP editor.

```contract
iframe src=previewUrl sandbox="allow-scripts allow-same-origin" title="Phone preview" load=loaded message=ready
```

The preview document replies through the port the editor sends on load. Compare the sender with the configured editor origin and parent window.

```js
window.addEventListener("message", event => {
  if (event.origin === editorOrigin && event.source === parent &&
      event.data === "exact-preview-connect" && event.ports[0]) {
    event.ports[0].postMessage("ready");
  }
});
```

The Contract `ready` action receives the string from that frame. Navigating to a new URL or removing a frame retires its previous document.

A preview can finish loading before the page's script runs. Exact then keeps the frame's messages and delivers them in order once the `message` action is attached, after `load`. It keeps the latest 32 messages of a frame, up to 64 KiB of text in all, so it drops a longer message. A development build reports in the console how many it dropped. A frame that navigates, changes its `src` or leaves the page loses the messages kept for it.
