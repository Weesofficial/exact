# Motion and gestures

A style value is the target, and motion says how the view reaches it. `transition` animates a change from one value to the next, `keyframes` play a sequence of values, and `gesture` lets a finger move a view directly.

In the host tables (which leave out Windows, where `exact check` refuses motion), "Yes" means the host plays it, "Refused" means `exact check` refuses it, and "Not yet" means that `exact check` accepts it but the host does not play it yet. [Contract elements and styles on the web](../../@main/web/ELEMENTS-AND-STYLES.md) lists what the web prints for each style.

## Animate a change with `transition`

`transition` takes the CSS shorthand: a property, a duration, an easing and an optional delay, with a comma between entries. When `picked` changes, the box fades and grows to its new values over 200 ms.

```contract
component Card:
  state picked = false
  action toggle:
    picked = !picked
  view:
    column padding=16 gap=12:
      button "Pick" press=toggle
      box width=80 height=80 border-radius=12 background-color="AccentColor"
        opacity=(picked ? 1 : 0.4)
        scale=(picked ? 1.2 : 1)
        transition="opacity 200ms ease, scale 200ms ease"
```

- **Properties:** `translate`, `scale`, `rotate`, `transform`, `opacity`, [`visibility`](#hide-a-panel-after-it-has-closed), `color`, `background-color`, `border-color` and each side, `-exact-tint-color`, `box-shadow`, a numeric `height`, and the SVG properties `fill`, `stroke`, `stroke-dashoffset`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry` and `d`. Layout properties such as `width`, `margin` and `gap` are refused with `lower-attr-value`: use `-exact-layout-transition` for them.
- **Easings:** `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`, `step-start`, `step-end`, `cubic-bezier()`, `steps()`, `linear()` and `-exact-spring()`.
- A node takes at most 8 transitions, each with its own duration, easing and delay. Interrupting and reversing one follow the CSS Transitions rules.
- A bound value, such as `transition=(still ? "none" : "opacity 200ms ease")`, turns a transition on and off.
- Duration and easing tokens from `app.forma` can stand in for durations and easings here and in `animation` (see [Design tokens with Forma](forma.md)).

| Transition | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `scale` | Yes | Yes | Yes | Yes | Yes |
| `opacity` | Yes | Yes | Yes | Yes | Yes |
| `background-color` | Yes | Yes | Yes | Not yet | Yes |
| `translate` | Yes | Yes | Yes | Yes | Yes |
| `transform` | Yes | Yes | Yes | Refused | Yes |
| `visibility` | Yes | Refused | Refused | Refused | Yes |
| `height` | Yes | Yes | Yes | Not yet | On a [sheet](#resize-a-sheet) |
| A bound `rotate` | Yes | Yes | Yes | Yes | Yes |
| `color` | Yes | Refused | Refused | Not yet | On a `text` |
| `box-shadow` | Yes | Refused | Refused | Not yet | Refused |
| SVG `stroke-dashoffset` | Yes | Yes | Refused | Yes | Refused |
| SVG `fill`, `stroke`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry` and the `height` of a `rect` | Yes | Yes | Refused | Refused | Refused |
| SVG `d` | Refused | Yes | Refused | Refused | Refused |
| `steps()`, `step-start`, `step-end` or `linear()` easing | Yes | Refused | Refused | Refused on the properties it plays | Yes |

- `scale` takes one factor for both axes, or one for each: `scale="1 0.5"` halves the height. A template computes them, as in ``scale=`${progress} 1` ``. Use one number on a box with a `gesture` and in an `:active` block. A factor of zero hides the box, and it takes no press.
- `translate` takes pixels, percentages of the box, viewport units and the `calc()`, `min()`, `max()` and `clamp()` of these, as a literal or a choice between literals. `translate="0 min(50vh, 320px)"` moves a sheet down by half the window, and by at most 320 pixels. A new window size moves the box again. The browser then plays the box's `translate` transition, as CSS defines it. Every other host moves the box at once and plays only the app's own changes. On an element with a `gesture`, put a `translate` that has a viewport unit or a calculation on a box around it.
  - Windows accepts only a literal or a choice of literals. On other hosts a computed `translate` takes pixels and percentages. On the web, compute it in pixels and write `px` after every length, also after a zero, as in ``translate=`${x}px 0px` ``. For a percentage that changes on the web, choose between literals, as in `translate=(open ? "0 0" : "0 100%")`.
- [Windows](./platforms/windows.md#what-windows-shows) applies `translate`, `rotate`, `scale` and 2D `transform` lists immediately and accepts only `transition="none"`. `exact check windows` refuses these transforms on or around a text field, a slider, a `scroll`, a list, an `iframe`, a `canvas` or an element with a sticky or fixed `position`. A `dialog` cannot have a transform. A transform on an outer box leaves the dialog and its contents unchanged.
- `transform` takes a CSS list of 2D functions. For example, `transform="skewX(-3deg) scaleY(1.06)"` combines a shear with a vertical stretch. A box takes up to 8 of `translate()`, `translateX()`, `translateY()`, `scale()`, `scaleX()`, `scaleY()`, `rotate()`, `skew()`, `skewX()`, `skewY()` and `matrix()`, as a literal or a choice between literals. They apply after the box's own `translate`, `rotate` and `scale`, around `transform-origin`. A press lands where the box is drawn. For a transition that works across hosts, give both ends the same functions in the same order, or use `none` at one end. For a percentage, a viewport unit or a calculation, use the `translate` property.
- Exact splits a list of `translate()`, `rotate()` and `scale()` into individual properties if each appears at most once and in that order. It keeps the list if the box has its own `translate`, `rotate` or `scale` or a transition or animation of `transform`. The web, iOS, macOS, Android canvas boxes and Linux draw these lists at rest, in `keyframes` and in transitions. Windows draws lists at rest on boxes the app paints.
- macOS animates `scale` when the box keeps its size, or when the same list names `rotate` or `height`. It hides the box at once when a factor becomes 0. `exact check macos` refuses a literal pair with opposite signs, such as `scale="-1 1"`, because AppKit cannot mirror a view.
- macOS turns a box about its center, also while the box moves, scales or changes size. Each property keeps its own timing, and any of them can be a spring.
- On iOS and macOS, a row directly below a box in the same container keeps its gap as the box changes `height`. On iOS the row may move to its new place at once if its own height changes too or if two boxes above it grow together. On macOS a box around them also grows with them.
- Android plays `opacity`, `rotate`, `scale`, `transform` and `translate` transitions. A property such as `color` or an easing such as `steps()` prevents the whole list from playing.
- On iOS and Android, a box with a `gesture` uses the timing that `transition` gives `translate`, `scale` and `rotate`, both when the app writes a value and when the finger lets go. The same rule applies to `translate` and `scale` on a photo moved by `transformDragFor`. A property that the list does not name moves on the gesture's spring, and a bound `"none"` moves all three at once if another choice times one of them. On Android a constant `transition="none"` also applies changes immediately.
- On macOS a swipe uses the box’s `translate` transition on release. The same timing applies if the app moves the card while it is still displaced. At its authored position the card follows the usual rules for a box.
- On Android, a `rotate` turns a box with everything inside it around its center, and a press lands where the button is drawn. `exact check android` refuses it on a box that holds a text field, a control such as a `select`, or a scroller.
- `exact check ios` and `exact check android` follow the condition of a `rotate` such as `rotate=(open ? "90deg" : "0deg")` if it compares states. They refuse one that calls a function such as `includes()`, reads a `length`, or reads a prop or an injected value in a component that is used outside a keyed `for`. Write `if` and `else` around two elements there, each with a literal `rotate`.
- Android moves native text fields with a sliding or scaling panel. You can keep typing during the transition.
- On Android, a box fading to zero stops accepting new touches at once. Video and native views take their final opacity immediately, even inside a fading box. They appear or disappear as soon as the value changes, including during a delay. A separate panel fading in over a video hides it only when the panel becomes opaque.
- On Android, the last transition that matches each property wins, including `all`. The change in `transition="opacity 1s, opacity 0s"` is immediate. `exact check android` refuses a transition of `visibility` that takes time or starts after a delay. For example, `transition="all 200ms"` fails even on a plain box.
- Android also refuses `opacity` transitions on a box with a `gesture`. On a photo moved by `transformDragFor`, it refuses `opacity` and `rotate` transitions, and `translate` transitions that use percentages. For a `translate` transition beside `transform-origin`, the box needs a [`transform` list](#play-a-sequence-with-keyframes) at rest or in every choice of `animation`.
- Linux draws a moving box where it is, and a press lands on it there. A `transform` list that leaves the box no area, such as `scaleX(0)`, hides it. `exact check linux` refuses `scale` in a `:hover`, `:active` or `:focus-visible` block of a box with a `transform` list, keyframes of `transform` or a `transform-origin`: put them on a box around that one. `exact check linux` refuses a transition of any other property by name, and a `rotate` about another axis than z. A `color` moves on the `text` itself, in a `transition` or in `keyframes`: a text that only inherits a changing color changes at once. A text inside it with a `color` of its own keeps that color. The check also refuses motion on a popover, except [its `visibility`](#hide-a-panel-after-it-has-closed), and on a sticky box, a row that a drag reorders, an `svg` and its shapes, text inside a paragraph and a box with a `gesture`: put it on a box inside or around that one. A `dialog` itself plays only `opacity`, from a `transition` or from the keyframes of its `animation`, which start each time it opens. It blocks the page from the first frame of the fade. Put other motion on a box inside the dialog.
- On Linux, a row or another box of an app with a device-local collection moves like any other box. An app with an account, a collection and `app.ts`, Rust packages or queries, live activities, build facts, signed updates, server regions or a game cannot move its boxes yet. `exact check linux` names the part that prevents it. The window of a collection takes no gesture.

This awning hangs from its top edge. Halfway through the change, the box has a shear of −1.5° and a vertical scale of 1.03. Press Swing again at that point and the awning returns to rest in 150 ms.

```contract
component App:
  state tilted = false
  action swing:
    tilted = !tilted
  view:
    column:
      button "Swing" press=swing
      box width=200 height=80 background-color="AccentColor" transform-origin="50% 0"
        transform=(tilted ? "skewX(-3deg) scaleY(1.06)" : "none")
        transition="transform 300ms linear"
```

On Android, put the transition on a canvas box. Keep native controls outside it. Put gestures, keyframes and a separate `rotate` transition on a surrounding box. Matching functions interpolate their arguments, so the awning above moves through half the angle at halfway. When the functions differ, Android, Linux and the web interpolate the two matrices for an explicit `transform` transition.

On iOS and macOS, choose either a transition or keyframes for the list. Put a gesture or a separate animation of `translate`, `rotate` or `scale` on a surrounding `box`.

### Hide a panel after it has closed

A box with `visibility="hidden"` keeps its place, but it is not drawn and takes no press, no focus and no place in the accessibility tree. A `transition` of `visibility` changes in one step, so a delay as long as the movement keeps the panel until it has moved away:

```contract
component Drawer:
  state open = true
  action toggle:
    open = !open
  view:
    column gap=12:
      button "Menu" press=toggle
      column(width=240, visibility=(open ? "visible" : "hidden"), translate=(open ? "0 0" : "min(100px, 50%) 0"), transition=(open ? "translate 600ms" : "translate 600ms, visibility 0s 600ms")):
        button "Settings" press=toggle
```

- The list for `open` names no `visibility`, so an opening panel shows at once. Opening it again during the delay keeps it on screen.
- With a duration instead of a delay, as in `visibility 600ms`, the box is visible for the whole time in both directions. `keyframes` take `visibility` too, and show the box between a `"visible"` and a `"hidden"` step.
- The web and Linux play both. iOS, macOS, Android and Windows refuse both, and a `visibility` that changes: put the panel under an `if` there. An [exit animation](#exit-and-layout-animations) moves it away on every host except Windows.
- An element with `visibility="visible"` stays on the screen when the box around it hides. An element with its own `transition` of `visibility`, also through `all`, starts it when the box around it hides, so it leaves later.
- On Linux both need plain boxes between the element and the hidden box. A button, a list, a scroller or a hint hides all of its content at once, and `exact check linux` refuses `visibility="visible"` in one that can be hidden: write `"unset"` there, or put the element beside the hidden one. It also refuses `visibility` on three elements. Close a `dialog`, or hide a box inside it. Set the `fill` and the `stroke` of a shape inside an `svg` to `"none"`. Put text inside a paragraph under an `if`, or give it `color="transparent"` to keep its room; a screen reader still reads transparent text. A sticky box, a row that a drag reorders, an `svg` and a box with a `gesture` take `visibility`, but no transition of it.
- An open popover hides with the box around it, and by its own `visibility`. A menu stays open while it is hidden: Escape or a press outside closes it. Escape also reaches what is behind a hidden hint. The arrow keys of a menu go past an item that is hidden. A dialog that `showModal` opens shows, also from inside a hidden box.

Keyframes can hold a popover back after it opens. This menu shows 300 ms after the press, on the web and on Linux:

```contract
keyframes late:
  from visibility="hidden"
  to visibility="hidden"

component App:
  state saves = 0
  action save:
    saves = saves + 1
  view:
    column gap=12:
      button "File" popovertarget="file"
      column id="file" popover="auto" role="menu" position="absolute" animation="late 300ms":
        button "Save" role="menuitem" press=save
      text `Saves: ${saves}`
```

On Linux a popover takes `visibility`, and a `transition` and `keyframes` of it alone. Put any other motion on a box inside it.

### Skip the transitions of one update

`motion(transition="none")` in an action shows every change that the action makes at once, in every element that it changes. Here Pick and Reset animate and Restore does not. Reset animates after either of them, because Restore leaves nothing behind.

```contract
component Card:
  state picked = false
  action pick:
    picked = true
  action restore:
    motion(transition="none")
    picked = true
  action reset:
    picked = false
  view:
    column gap=12:
      button "Pick" press=pick
      button "Restore" press=restore
      button "Reset" press=reset
      box width=48 height=48 background-color="AccentColor"
        scale=(picked ? 1.2 : 1)
        transition="scale 200ms ease"
```

The web, Android, iOS and macOS run it. For the other hosts `exact check` refuses it (`command.motion`): bind `transition` to a state that each action sets, as in `transition=(still ? "none" : "scale 200ms ease")`.

- It covers `transition` and `-exact-layout-transition`. On Android it also covers the spring of a box with a `gesture`, and a [shared element](#move-an-element-to-the-next-screen), which appears in its place.
- A transition on its way to a value that the action changes ends at the new value. Any other transition goes on, and so does a drag.
- Its place in the action does not matter. An action that changes nothing, or whose update is refused, has no effect on the next one.
- It covers what the action changes itself. A reply that arrives later is another update.
- On Android, updates that come before the screen has shown the last one are shown together. If one of them skips its transitions, all of them do.
- `keyframes`, `-exact-exit-animation`, the change from one page to another and the switch of a `checkbox` still play.

### Run an action when a motion ends

`motion("card", then=advance)` in an action runs `advance` once the element with `id="card"` has finished the motion that the action starts. Here the field for the next card takes focus after the graded card slides away.

```contract
component Deck:
  state graded = false
  state draft = ""
  action edit(next: string):
    draft = next
  action advance:
    focus("next")
  action grade:
    graded = true
    motion("card", then=advance)
  action undo:
    graded = false
  view:
    column gap=12:
      box id="card" width=200 height=80 background-color="AccentColor"
        opacity=(graded ? 0 : 1)
        translate=(graded ? "240px 0px" : "0px 0px")
        transition="opacity 200ms ease, translate -exact-spring(200, 20, 1)"
      button "Good" press=grade
      button "Undo" press=undo
      input id="next" value=draft input=edit aria-label="Next card" placeholder="Next card" height=44
```

The web, Android, Linux and standalone iOS and macOS apps run it. `exact check` refuses it on Windows, in an iOS or macOS app with a `collection`, and in an iOS app with a `canvas` drawer. There, call the action directly if it can run before the motion ends.

- It waits for every `transition`, finite `animation`, layout change and exit animation that the action starts or redirects on that element, and for a spring until it rests.
- It does not wait for an animation without an end, for a motion that was already under way, or for another element.
- If nothing plays, `advance` runs right after the action. That is so when no value changes, when no element or more than one has the `id`, after `motion(transition="none")`, and for a motion that Reduce Motion leaves out.
- If a later action turns the motion around or replaces it, `advance` never runs. Above, that is a press of Undo before the card is gone.
- If the action opens a page that has an element with the `id`, it waits for that one and not for the one on the page it came from.
- `then=` can give the action values, as in `then=advance(card.id)`. They are the values at the time of the call.
- An action cannot name itself. To repeat a motion, use `keyframes` with `infinite`.

### Animate a drawing

A `transition` on an SVG element animates the values that the same element binds. This ring for iOS and Android follows `done`, and a change during the 400 ms goes on from what the ring shows.

```contract
component Ring:
  state done = 0.2
  action more:
    done = (done < 1 ? done + 0.2 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=100 height=100 viewBox="0 0 100 100" aria-label="Progress":
        circle cx=50 cy=50 r=40 fill="none" stroke="#1f6feb" stroke-width=8
          stroke-dasharray="251.3" stroke-dashoffset=(251.3 - 251.3 * done)
          transform="rotate(-90 50 50)"
          transition="stroke-dashoffset 400ms ease-out"
```

- iOS, macOS, Android, Linux and Windows draw a computed `stroke-dashoffset`, and iOS and Android move it with a transition. On Android its easing is `cubic-bezier()` or a keyword other than `step-start` and `step-end`. They also draw a computed `stroke-dasharray`, which changes at once. The web takes a choice between literals for both, such as `stroke-dashoffset=(done ? 0 : 251.3)`.
- Where a host cannot move a value, `exact check` names the property and the element, as in `a transition of r on <circle>`. Android accepts these names in the list of the `svg` itself and shows the change at once. Linux refuses every `transition` on an `svg`.
- A `fill` or `stroke` that several shapes inherit moves as the nearest element says that has a transition for it, up to the element that binds it.
- On iOS a list on an SVG element is one literal that names its properties. `all` and `color` are refused, and a change of `currentColor` or of the theme shows at once. Reduce Motion shows every change at once.
- On iOS the bound geometry of one shape moves as one outline, so its properties share one duration, easing and delay. A bound `width` cannot move, so it is refused beside geometry that does. A height or radius of 0 hides the shape, and a transition can start or end there.
- On iOS `d` moves between two paths with the same kinds of segments in the same order. Any other change shows at once. The handles of a curve turn on their way instead of moving in a line.
- On iOS a shape with both dashes and `pathLength` changes its geometry at once. `exact check ios` refuses a transition of it, because the length of a dash would change in every frame.

`pathLength` states how long the outline is in the unit of its dashes. With a length of 1, one dash of 1 covers any outline, also one that comes from data, and the offset says how much of it is still missing. This line is drawn up to `progress` on iOS, macOS, Android, Linux and Windows:

```contract
component Line:
  state line = "M10 60C10 10 50 10 50 60S90 110 90 60"
  state progress = 0.25
  action more:
    progress = (progress < 1 ? progress + 0.25 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=100 height=100 viewBox="0 0 100 100" aria-label="Line":
        path d=line fill="none" stroke="#1f6feb" stroke-width=6 stroke-linecap="round"
          pathLength=1 stroke-dasharray="1" stroke-dashoffset=(1 - progress)
```

With a length of 100, the first number of the dash list is a percentage. The same hosts draw this ring of a timer:

```contract
component Timer:
  state percent = 25
  action more:
    percent = (percent < 100 ? percent + 25 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=120 height=120 viewBox="0 0 120 120" fill="none" stroke-width=8 aria-label=`${percent} percent`:
        circle cx=60 cy=60 r=54 stroke="#d0d7de"
        circle cx=60 cy=60 r=54 stroke="#1f6feb"
          pathLength=100 stroke-dasharray=`${percent} 100`
          transform="rotate(-90 60 60)"
```

- A circle starts at 3 o'clock and runs clockwise. The `transform` moves the start to the top.
- A dash of length 0 draws nothing with `stroke-linecap="butt"`, the default. With `round` or `square` it draws a dot.
- A list with an odd number of lengths repeats itself. `none`, lengths that add up to 0 and a list that CSS refuses, such as one with a negative length, draw a solid stroke.

## Springs

`-exact-spring(stiffness, damping, mass)` is an easing for `transition`, as in `transition="scale -exact-spring(180, 12, 1)"`. With no arguments it uses `100, 10, 1`. Otherwise, give all three: stiffness and mass above 0, and damping of 0 or more.

- A spring takes no duration: its stiffness, damping and mass decide how long it runs, until its displacement and speed are both below 0.001 or 10 seconds pass. `scale 300ms -exact-spring()` is refused with `lower-attr-value`. To delay a spring, write `0s` and then the delay: `opacity 0s -exact-spring() 200ms`.
- `animation` refuses a spring (`lower-attr-value`), and `-exact-layout-transition` takes one.
- The web turns a spring into CSS `linear()` stops, and refuses a curve that needs more than 8,192 segments. iOS and macOS run a `CASpringAnimation`. Android runs springs on `opacity`, `rotate`, `scale`, `translate` and layout transitions. Linux runs them on every property that it animates.

## Play a sequence with `keyframes`

A `keyframes` block lists steps: `from`, `to`, a percentage, or a list such as `0%, 100%`, each followed by styles and an optional `animation-timing-function`. `animation` plays it with the CSS shorthand, such as `pulse 1.6s ease-in-out 200ms 3 alternate both`. A bound choice with `"none"` starts and stops it.

```contract
keyframes breathe:
  0%, 100% opacity=1
  50% opacity=0.4

component Save:
  state saving = true
  action toggle:
    saving = !saving
  view:
    column padding=16 gap=12:
      button "Save" press=toggle
      text "Saving" animation=(saving ? "breathe 1.6s ease-in-out infinite" : "none")
```

A `translate` in a keyframe takes pixels and percentages of the box. For a distance that follows the window, bind a state to the box’s `translate`.

A keyframe also takes a `transform` list. Give each stop the same functions in the same order, or `none`. Exact can split these lists into individual properties if they use only `translate()`, `rotate()` and `scale()`, each at most once and in that order. The boxes that play them must have no `transform`, `translate`, `rotate` or `scale` of their own, no `gesture` and no other animation that sets different ones. The app must also not use `reorderdrop`, `reorderFor`, `transformDragFor` or a state block that scales a named child, because each can move any box. A computed `animation`, such as a template with a duration, can name any keyframes, so an app with one keeps the list too.

The web, iOS, macOS, Android and Linux play the lists that Exact keeps. For example, `skewX()` always stays in a list. This awning hangs from its top edge and settles with a shear.

```contract
keyframes awningSway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"

component App:
  view:
    box width=200 height=80 background-color="AccentColor" transform-origin="50% 0" animation="awningSway 1500ms ease-out"
```

- On iOS and macOS, a box with a `transform` list can also have its own `translate`, `rotate` and `scale`. Give those properties to a surrounding `box` if they have keyframes of their own. The list uses the whole layer transform. On macOS, put the list on a `box` around a field, image, label or scroll view so presses follow the drawing.
- In a keyframe, `scale="0.4 0.55"` scales width to 40% and height to 55% on the web, iOS, macOS, Android and Linux. One number scales both axes. A `rotate` in the same animation turns the scaled box, as in CSS. Use one number for every other target.
- On Android, keep text fields, `select` menus, checkboxes, switches, sliders, date and time pickers (including `datetime-local`), file inputs, native views, videos and iframes outside a box that animates a `transform` list. Even one choice of `animation` that moves them this way fails `exact check android` (`host.android.animation.transform`). A `button` or `progress` can be inside. If you omit the first or last stop, the list starts or ends at the box’s resting `transform`.
- On Android, `rotate` and `scale` keyframes share the list's `transform-origin` when the box has a list at rest or in every choice of `animation`. You can also animate `translate` on that box. A choice of `"none"` supplies no list, and neither does a `transform` that Exact splits into individual properties. Without a list to carry the origin, use `transform-origin` for `scale` alone. Put `rotate` or `translate` keyframes and `translate` transitions on a surrounding box.
- On iOS, `animation="spinStep 900ms steps(9) infinite"` with `from rotate=0` and `to rotate=360` holds each angle for 100 ms. It starts at 0°, jumps to 40° at 100 ms and starts over at 900 ms. The default is `jump-end` (`end`). Use `jump-start` (`start`) for a jump at the beginning, `jump-both` for both ends or `jump-none` for neither. Native keyframes take 1 to 1,024 steps, with at least 2 for `jump-none`.
- A node takes at most 8 animations, and a rule at most 32 keyframes. A computed value, such as a delay worked out from a row's index, is refused on every host.
- Android plays `opacity`, `translate`, `scale`, `rotate`, `transform` and `background-color` tracks. A `light-dark()` colour follows the scheme of its box, also while it plays. A box that a `gesture` or `transformDragFor` moves plays no `animation`, and `exact check android` warns at it, except with `--strict`. An animation on a covered page starts when the page shows. An endless one stops drawing while its page is covered or the app is hidden, and its clock goes on. A box that keyframes hold at zero opacity takes no press, and TalkBack skips it. Video and native views take no `opacity` from keyframes.
- The web prints CSS `@keyframes` that the browser runs, so a page with only constant animations can ship no JavaScript. iOS animates `opacity`, `translate`, `scale`, `rotate`, `transform` and `background-color` tracks.
- macOS plays `opacity`, `translate`, `scale`, `transform` and planar `rotate` tracks. Scale keyframes use the center of the layer, and a view with a static scale of zero stays hidden. A view can move off its center if it changes size while `scale` keyframes play. A `scale` or layout transition can also move it off if the keyframes or the view's own `scale` give a factor for each axis. Keyframes that already play on a view go on during its `rotate` transition, and the part of the turn that is left adds to the angle of `rotate` keyframes.
- Linux plays `opacity`, `translate`, `scale`, `rotate`, `transform`, `visibility` and `background-color` tracks, and refuses an `animation` or `-exact-exit-animation` whose `keyframes` have any other.

Android check and build point to `animation` or `-exact-exit-animation` if the product cannot read every possible value. For a fixed delay, write `animation="wiggle 5000ms ease-in-out 1200ms infinite"`. To vary the delay, choose between complete strings as in the Save example.

### Animation clocks

An animation runs on the document's clock. On the web, `animation-timeline="scroll()"` ties it to the scroll position instead. iOS, macOS and the web can follow [a named scroller or an element inside it](#follow-one-scroller-or-one-element). All three can follow [a drag](#follow-a-drag), as can Android and Linux. Windows refuses `animation-timeline`.

```contract
keyframes slide:
  from translate="-100% 0"
  to translate="0 0"

component App:
  view:
    column(height=2000):
      text(
        "Slides in as you scroll",
        position="sticky",
        top=16,
        animation="slide 1s linear both",
        animation-timeline="scroll()"
      )
```

Write a duration, such as `1s`, even though the scroll position sets the pace. Without one the animation has no length, so the text shows its final position and never moves.

### Follow one scroller or one element

On the web, `scroll()` follows the nearest scroller around the animated element. On iOS, macOS and the web, give a scroller a name with `scroll-timeline` and use the name as the `animation-timeline`. The bar below fills as the article scrolls.

```contract
keyframes fill:
  from translate="-100% 0"
  to translate="0 0"

style Progress:
  animation="fill 1s linear both"
  animation-timeline="--article"
  @media (prefers-reduced-motion: reduce):
    animation="none"

component App:
  view:
    column height=400 timeline-scope="--article":
      view height=4 overflow="hidden":
        view class=Progress height=4 background-color="AccentColor"
      scroll flex=1 min-height=0 scroll-timeline="--article block":
        for n in range(40) key=n.toString():
          text `Paragraph ${n}` padding=12
```

| Attribute | Goes on | Meaning |
| --- | --- | --- |
| `scroll-timeline="--name block"` | A scroller | Names its scroll position. `block` is the direction that text flows down the page, and `inline` the other one. |
| `view-timeline="--name block 20px"` | An element inside a scroller | Names its trip through the visible area. The optional inset shrinks that area at both ends. |
| `timeline-scope="--name"` | A parent of both | Lets an element outside the scroller use the name |
| `animation-timeline` | The animated element | `scroll()`, `view()`, a `--name`, or `auto` for the document's clock |
| `animation-range` | The animated element | The part of the trip to play over, such as `entry` or `0% 50%` |

On iOS, macOS and the web, `animation-timeline="view()"` follows the element through its nearest scroller. The animation starts when the top of the element reaches the bottom of the visible area and ends when its bottom reaches the top. Each row has its own progress, even if text above it wraps onto another line. This label has opacity 0.8 when centred. It needs no scroll handler.

```contract
keyframes fade:
  from opacity=0.6
  to opacity=1

component App:
  view:
    scroll height=240:
      box height=300
      text "Example" animation="fade 1s linear both" animation-timeline="view()"
      box height=300
```

- iOS and macOS accept `scroll-timeline`, `timeline-scope`, `animation-timeline="--name"` and an `animation-range` in pixels or percentages, such as `0px 16px`. For `view()`, use `view(x)` or `view(inline)` to follow a horizontal scroller. The default is vertical (`view(y)` or `view(block)`). Both hosts refuse `scroll()` and explicit lengths or percentages inside `view()`. Pulling past either end holds the animation at its edge value.
- On iOS, macOS and the web, put `view-timeline="--card x"` on a card and `animation-timeline="--card"` on the card or a child. To animate a sibling, put `timeline-scope="--card"` on their parent. Add `view-timeline-inset="10% 20px"` to the card to move the visible start and end edges inward. The default inset, `auto`, is zero on iOS and macOS and follows the scroller’s `scroll-padding` on the web. Set both insets explicitly for the same effect on all three hosts.
- Use `animation-range="entry 0% entry 100%"` to play while the card enters, or `exit` as it leaves. The default `cover` spans the whole trip. The middle range, `contain`, lasts while the card is fully visible or fills the visible area.
- Android and Linux accept `timeline-scope`, `animation-timeline="--name"` and `animation-range` to follow [a drag](#follow-a-drag), and refuse `scroll-timeline`, `view-timeline`, `scroll()` and `view()`. Windows refuses all of them.
- A name that nothing declares passes the check, and the animation never moves.
- Use the keyframe properties the host supports, such as `opacity`, `translate`, `scale` and `rotate`. A timeline cannot change a size (`lower-timeline-row`). The bar above uses `translate` to slide into view.
- An `infinite` animation cannot follow a timeline (`lower-timeline-endless`).
- The browser does not stop the motion for a person who asks for less. Turn it off as `Progress` does. With Reduce Motion on, iOS and macOS finish the animation at once. The element keeps the last keyframe with `forwards` or `both`, and its own style otherwise.

On the other hosts, keep a header in view with `position="sticky"`, which works on every host. You can also store the offset from a [`scroll` event](interactions.md#scrolling) in state and style from it, except on Windows, which refuses the event. The web needs a choice between fixed values there, such as `opacity=(stuck ? 1 : 0)`.

### Follow a drag

On iOS, Android, macOS, Linux and the web, an animation can follow an element that a [gesture](#gestures) moves. Name the drag with `-exact-drag-timeline` on that element. As this card moves right, "Good" fades in with it, half visible at 32 points and fully visible at 64:

```contract
keyframes fade:
  from opacity=0
  to opacity=1

style Mark:
  animation="fade 1s linear both"
  animation-timeline="--grade"

component App:
  state result = ""
  action good:
    result = "Good"
  action again:
    result = "Again"
  view:
    column:
      box width="100%" height=160 gesture="swipe(both, knee=64)" swiperight=good swipeleft=again -exact-drag-timeline="--grade x":
        text "Good" class=Mark animation-range="0px 64px"
        text "Again" class=Mark animation-range="0px -64px"
      text result
```

- The value is a name and an axis, `x` or `y`. Without an axis it is `y`. The timeline reads how far the element has moved on screen, during the drag and while it springs back. No action runs until the swipe commits.
- Write `animation-range` as two lengths. A drag to the left or up is negative, so its range descends. A drag has no length to take a percentage of, and the check refuses one.
- Put the style on the element that moves along the named axis. On iOS, if a separate handle uses `transformDragFor="photo"`, put the timeline on the ancestor with `id="photo"`. Otherwise give the element its own `gesture`. A `swipe` moves along `x`, `detents(translate, ...)` along `y` and `photo-transform` along both. The check refuses the style on any other element, such as one that only takes a `tap` or `long-press`, on a drag handle for another element and beside `scroll-timeline`.
- Animate an element inside or outside the dragged one, not the dragged one itself, because its gesture already sets its `translate`, `scale`, `rotate` and `opacity`. To fade the whole card, put its look and the animation on a `box` inside it.
- Give a drag timeline a different name from any `scroll-timeline` or `view-timeline`. The check refuses a shared name anywhere in the app.
- An element outside the card can use the name if a parent of both has `timeline-scope="--grade"`.
- With Reduce Motion on, the animation still follows the finger, as the card does.
- On Linux, a swiped card returns to its place at once when the finger lifts, and the animation returns with it.
- On macOS the timeline follows a horizontal swipe. Give the name an explicit `x` axis, as in `--grade x`. If the app changes the knee or `cancel-press` while the card returns, the next mouse down picks it up where it is and uses the new settings.
- Windows refuses `-exact-drag-timeline`.

### Clocks that no host plays yet

Contract has two ways to name a clock of your own. `contract build` accepts both, and no host plays them:

- `use Activity from "exact:motion"` brings in a shared clock for loading indicators, so that they keep the same beat.
- `timeline Beat` at the top of a file declares your own.

`exact check` refuses `animation-timeline=Activity` and `animation-timeline=Beat` on every host. Leave out `animation-timeline` to play the animation on the document's clock.

## Exit and layout animations

`-exact-exit-animation` names a `keyframes` rule to play when an `if` branch or a `for` row is removed. The element leaves the layout at once and takes no more input. The animation must end: `infinite` or `paused` is refused with `lower-exit-endless`. `-exact-layout-transition` takes a duration and an easing, or a spring. When a state change moves a box or changes its size, the box animates to its new place and size, and its children take their final layout at once.

```contract
keyframes leave:
  to opacity=0

component Banner:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column padding=16 gap=8:
      button "Toggle" press=toggle
      if shown:
        text "Update ready" -exact-exit-animation="leave 200ms ease-in both"
      box width=48 height=48 background-color="AccentColor"
        margin-left=(shown ? 0 : 100)
        -exact-layout-transition="320ms ease"
```

| Style | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `-exact-exit-animation` | Yes | Yes | Yes | Yes | Yes |
| `-exact-layout-transition` | Yes | Yes | Yes | Yes | Refused |

- On iOS and macOS, put `-exact-layout-transition="600ms ease"` on the outer `row` of a [`list virtualized=true`](interactions.md#long-and-grouped-lists). Rows of one loop that stay mounted slide when they trade places, also into or out of the visible part. To move a word between sections, put headings and words in that loop, `for item in entries key=item.id:`. Give each heading its own key and keep the word’s ID when its section changes. Scrolling, corrections to estimated heights and rows that the list keeps in place on screen do not trigger a slide. On the web and Android, rows move immediately. `exact check` reports this difference as `lower-row-motion`.
- On the web, a box also plays a size that its content gives it, such as a `textarea` with `field-sizing="content"` that gains a line. Put the style on each box that should move, including the ones below or beside the box that grows. A box moves at once when the window changes size, when an image inside it loads, with reduced motion on, and when it is a row of a virtualized list. For a `dialog` or a popover, put the style on a box inside it. On the element itself, `exact check web` warns with `web.motion-ignored`.
- macOS supports the same tracks on entry and exit. iOS skips an exit animation under Reduce Motion, when the view is not in a window, and when the element is in a screen that is closing or under an alert.
- On Linux, the departing box stays in its container, over its siblings, until the animation ends. It plays the keyframe properties that `animation` plays there, and `exact check linux` refuses the others by name. The box leaves at once with GTK animations off, when its page changes, when a box around it leaves, and when it is scrolled out of view.
- On Android, the departing element stays as it looked, in its container and over its siblings and the text fields before it, until the animation ends. It plays `opacity`, `translate`, `scale` and `rotate`. It keeps its background, and `exact check android` warns at a `background-color` in its keyframes and refuses a [`transform` list](#play-a-sequence-with-keyframes) that Exact cannot split into individual properties (`host.android.exit-animation.transform`). A video or a native view inside it disappears at once, and the exit of a `dialog` or a popover itself does not play. The element leaves at once with Remove animations on, when its page changes, when a box around it leaves, and when it is scrolled out of view.
- Android plays a layout transition on a `view`, `box`, `row` or `column`, and on a `text`, `image` or `button` with no children. It refuses it elsewhere, such as on a `scroll`, a box with `overflow="auto"` or `"scroll"`, an `input` or a `dialog`, with `value.style.layout_transition`. For an element that scrolls or an `input`, put it on a `view` around the element.

### Move an element to the next screen

Give a small picture and its large version the same `sharedElement` name. When you open the detail screen, the picture grows from its place in the list to its place at the top. On Back it returns. On iOS it travels with the screen that slides, so a Back swipe carries it. On the web it moves while the [pages slide](#move-an-element-on-the-web). On Android the screens fade around it, and a Back swipe on Android 14 and later moves it with the finger.

```contract
routes nav:
  home "/":
    photo "/photo/:id"

type Photo = {
  id: string,
  title: string,
  shade: string,
}

fn photos() -> Photo[] = [
  Photo(id="1", title="Dunes", shade="#e0a060"),
  Photo(id="2", title="Lake", shade="#4a90c0"),
]

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0 padding=16 gap=12 background-color="Canvas":
            for p in photos() key=p.id:
              link href=path("photo", p.id) aria-label=p.title:
                box sharedElement=`photo-${p.id}` width=96 height=96 border-radius=16 background-color=p.shade
        if e.name == "photo":
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="Canvas":
            for p in photos().filter(x => x.id == e.params.id) key=p.id:
              box sharedElement=`photo-${p.id}` width="100%" height=280 background-color=p.shade
              text p.title padding=16
```

| Attribute | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `sharedElement` | While pages slide | Between screens and for labels and photos on one screen | Labels and photos on one screen | Yes | Refused |

- On macOS [photos](#open-a-photo-over-its-grid) and [labels](#move-a-label-between-two-layouts) move with a layout transition. For other elements, `exact check` warns and the element appears in its new place at once.
- iOS moves an element between a screen and the one beneath it in the same stack, for as long as the screen slides. Cancelling a Back swipe returns the element to its place. A sheet never pairs with the screen that presents it. Two screens in the same sheet can pair. If either element has a transform, it stays on its own screen.
- In an app that is also for a host that refuses the attribute, write the element twice, with the attribute in the arm of `if page.platform == "android" || page.platform == "ios":`, where `page` comes from `exactPage()`.
- A name must belong to one element on each screen. While two elements of a screen have it, neither moves, and `exact check` warns when two with the same literal name always show together. In a list, put the row's id in the name.
- On Android the names can also be in the two arms of an `if` on one screen. On iOS and macOS this works for a label or photo with a layout transition.
- On Android the element moves above both screens while they [slide and fade](navigation.md#going-back). The element, its corners and its background change over 250 ms with the `ease` curve, and what is inside grows with it. An `-exact-layout-transition` on the element in the new place sets another time and curve. A new tap or Back turns it around from where it is. If the action that closes a screen also gives the thumbnail its shared name, the previous screen appears immediately behind the moving picture.
- During a Back swipe on Android the element goes toward its other place as far as the finger moves the screen, which fades over the one beneath. Let go early and both return. A screen with a text field moves without fading.
- An image shows the last picture of its name until its own is decoded. On the way it is cropped to the box that it has at that moment, so it is never stretched.
- With [`navigationSource`](navigation.md#grow-a-screen-out-of-what-was-pressed) on the same screen, Android moves the element and iOS grows the screen out of its card.
- Between screens on iOS and Android the element appears in its new place at once when its old place is scrolled out of view, when the new one is, and when animations are off in the settings of the device. This is also so for an element in a dialog, and for one that is or holds a field, a video, a frame or another platform view.

### Move an element on the web

The web moves a `sharedElement` while two pages slide. Turn the slide on in `app.json`. The other hosts ignore this setting.

```json
{
  "app": {"id": "dev.exact.photos", "name": "Photos"},
  "web_routes": {"client_shell": true, "transition": "slide"}
}
```

Open the photo with a `button` whose action only pushes the page, and close it with one that only goes back:

```contract
routes nav:
  home "/":
    photo "/photo/:id"

component App:
  action show(id: string):
    nav = push(nav, path("photo", id))
  action close:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0 padding=16 gap=12 background-color="Canvas":
            for id in ["1", "2"] key=id:
              button press=show(id) aria-label=`Open photo ${id}`:
                box sharedElement=`photo-${id}` width=96 height=96 background-color="AccentColor"
        if e.name == "photo":
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="Canvas":
            box sharedElement=`photo-${e.params.id}` width="100%" height=280 background-color="AccentColor"
            button "Close" press=close
```

- The photo moves for 280 ms, as long as the page slides, above both pages. One picture fades into the other. If their shapes differ, both are cropped to the box in between.
- The browser's Back and Forward buttons move it too. A `link` opens its page at once, and the photo then moves on the way back.
- A photo whose other place is scrolled out of view slides with its page. So does one whose name is missing on the other page or occurs twice on a page, and one in a `dialog` or a popover.
- The page changes at once with reduced motion on, and in a browser without [typed view transitions](https://developer.mozilla.org/en-US/docs/Web/CSS/:active-view-transition-type).
- `exact check web` refuses a `sharedElement` in an app whose pages do not slide, and one outside a page. The [slide](../../@main/web/REFERENCE.md#slide-between-pages-in-one-document) needs one stack without tabs, splits or modal pages.

### Choose how a screen opens and closes

Put `::view-transition-new` and `::view-transition-old` on the element with a screen's `navigationKey`. The first says how the screen comes in, and the second how it goes away on Back. Each takes the `animation` property alone, as in CSS [view transitions](https://drafts.csswg.org/css-view-transitions-1/#named-and-transitioning). The screen below stands still.

```contract
routes nav:
  home "/":
    camera "/camera"

keyframes fade-in:
  from opacity=0
keyframes fade-out:
  to opacity=0

style Fades:
  ::view-transition-new:
    animation="fade-in 180ms ease-out both"
  ::view-transition-old:
    animation="fade-out 150ms ease-in both"

component App:
  action openCamera:
    nav = push(nav, "/camera")
  action close:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "camera":
          column class=Fades navigationKey=`${e.id}` position="absolute" inset=0 background-color="CanvasText":
            button "Close" press=close
        else:
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="Canvas":
            button "Camera" press=openCamera
```

| Part | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| `::view-transition-new`, `::view-transition-old` | One client stack | Yes | At once | Yes | At once | At once |

- **Keyframes:** `opacity`, `translate`, `scale` and `rotate`, because the screen moves as one picture. An `animation` can list several, separated by commas, and each must end.
- **`animation="none"`** changes the screen at once.
- **A single block** plays in its direction, and the screen changes at once in the other. A screen with neither block moves as the platform moves it.
- **A choice** is between literals, as in `animation=(calm ? "none" : "fade-in 180ms ease-out both")`.
- **Reduced motion** changes every screen at once.
- **Android** also moves the screen along `::view-transition-old` during a Back gesture on Android 14 and later. A screen with a text field, a video, a camera or another native view fades but does not move as it opens. If its keyframes only move it, it fades in over their length. Its Back gesture shows the platform's preview, and so does the gesture on a screen that shows the control named by [`navigationBack`](navigation.md#going-back), because that control can keep the screen open.
- **The web** plays the blocks when one document serves every route: set `web_routes` to `{"client_shell": true}` in `app.json` and follow [the rules for one stack](../../@main/web/REFERENCE.md#slide-between-pages-in-one-document). A block wins over `web_routes.transition`. Screens with `navigationPresentation="fullscreen"` play their blocks too, unless `web_routes.transition` is `"slide"`. In any other web app, such as one with sheets, tabs or a split, the page changes at once.
- **One fade for every page** of a web app needs no blocks: set `web_routes` to [`{"client_shell": true, "transition": "fade"}`](../../@main/web/REFERENCE.md#fade-between-pages-in-one-document). It also plays in an app with tabs, sheets or a split.
- **iOS** plays the blocks on pushed and fullscreen screens in a standalone UIKit app. Closing a fullscreen stack plays the visible screen’s exit. Pages inside a sheet keep the system transition. Canvas apps ignore the blocks. Remove both blocks for an embedded UIKit view. On a pushed screen with either block, only a swipe from the leading edge starts Back, including on iOS 26. Let go early to cancel. If the style changes while the screen is open, Back uses the current exit. Removing both blocks restores the system transition and gestures.
- **Sheets** belong to the system, so a `modal`, `popover` or `inspector` screen takes no block. A `fullscreen` screen does. A screen with `navigationSource` takes none either, because it grows out of that element.
- **A shared element** that both screens have moves by itself, and the blocks move the rest.

### Open a photo over its grid

On iOS, macOS and Android, a picture can grow from its thumbnail on the same screen. Put the grid and the large picture in the two arms of an `if`. Give both pictures the same `sharedElement` name and an `-exact-layout-transition`. The arriving picture sets the time.

```contract
style Move:
  -exact-layout-transition="300ms ease"

type Photo = {
  id: string,
  title: string,
  url: string,
}

fn photos() -> Photo[] = [
  Photo(id="1", title="Dunes", url="https://picsum.photos/id/10/800/600"),
  Photo(id="2", title="Lake", url="https://picsum.photos/id/11/800/600"),
]

component App:
  state shown = ""
  action show(id: string):
    shown = id
  action close:
    shown = ""
  view:
    column height="100%":
      if shown == "":
        scroll flex=1:
          row flex-wrap="wrap" gap=4:
            for p in photos() key=p.id:
              button press=show(p.id) aria-label=p.title:
                image p.url aria-label="" sharedElement=p.id class=Move width=120 height=120 object-fit="cover" border-radius=8
      else:
        for p in photos().filter(x => x.id == shown).slice(0, 1) key=p.id:
          button press=close aria-label="Close":
            image p.url aria-label=p.title sharedElement=p.id class=Move width="100%" height=300 object-fit="contain"
```

- The box, its corners, its opacity and the crop of the picture change together. The two pictures can have different values of `object-fit`.
- Pressing during the move turns the picture around from where it is.
- The two URLs can differ. The thumbnail moves, and the large picture replaces it once it is decoded.
- A picture whose thumbnail is scrolled away, or cut by the edge of the list, fades in at its new place instead. An `if` that shows the grid again starts it at the top.
- With animations off in the settings of the device, the picture changes place at once.
- On the web, keep one `image` mounted with `-exact-layout-transition` and change its `width` and `height`.

### Move a label between two layouts

On iOS, macOS and Android, a `text` with a `sharedElement` name and an `-exact-layout-transition` moves without growing. Below, the centered label of a search bar moves to the start of the row when editing starts, and back. Give both texts the same name and a transition: the one that appears sets the time.

```contract
style Move:
  -exact-layout-transition="300ms ease"

component Search:
  state editing = false
  state query = ""
  action toggle:
    editing = !editing
  action edit(value: string):
    query = value
  view:
    column padding=16 gap=12:
      button "Toggle" press=toggle
      if editing:
        row gap=8 align-items="center":
          text "Find" sharedElement="label" class=Move
          input aria-label="Query" flex=1 value=query input=edit
      else:
        row justify-content="center":
          text "Find" sharedElement="label" class=Move
```

- With `-exact-layout-transition="none"` or a duration of `0ms` on the text that appears, the label does not animate: it stands in its new place at once.
- The label has its new font size and color from the start. The middle of its left edge travels, or of its right edge in a right-to-left layout.
- The row places the label. In a `text` as wide as its row, `text-align="center"` moves the letters inside the box, and they jump.
- The field is in its place at once and can take the focus while the label moves.
- On the web, keep one `text` with `-exact-layout-transition` in one `row justify-content="center"`, and put only the `input flex=1` in the `if`. That also works on the three native hosts.

### Shrink a departing box

The call pill takes the place of the composer immediately. The composer, including its text and button, shrinks from 300 × 80 to 120 × 44 as it fades. With reduced motion enabled, it goes without the fade and scale.

```contract
keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0

component App:
  state calling = false
  action start:
    calling = true
  view:
    column:
      button "Call" press=start
      if calling:
        box width=120 height=44:
          text "In call"
      else:
        row width=300 height=80 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=start
```

On the web, use a finite `-exact-exit-animation` inside a nested `if`, on a keyed `for` row, on a routed page or in an embedded view. The browser plays the same keyframe properties on entry and exit, including `opacity`, `translate`, `rotate`, `scale`, `background-color` and `box-shadow`.

If a parent and child leave together, the browser plays only the outermost exit. A page transition takes precedence over exits on the departing page.

In the browser an inert copy stays at the old position in the same parent, outside the accessibility tree. The parent's clip, rounded corners, opacity, filter, mask, material and transform apply to the copy. Inside a `scroll` or `list`, it scrolls with the content and clips at the edges. If the row returns before the exit finishes, the copy disappears.

A parent that clips cuts the copy at its edge. If the parent takes its height from the departing element, it shrinks at once and hides the copy. Give the parent a size of its own, as this card does:

```contract
keyframes leave:
  to opacity=0

component App:
  state open = true
  action close:
    open = false
  view:
    column height=240 overflow="hidden" border-radius=12:
      button "Close" press=close
      if open:
        text "The page" -exact-exit-animation="leave 200ms ease-in both"
```

For the web, put video, canvas, embedded frames and custom views outside the departing box. A copy cannot show them, so `exact check web` flags the exit with `web.motion-ignored` and the browser removes the element immediately.

### Close a dialog or a popover on the web

Put `-exact-exit-animation` on the `dialog` or the `popover` itself. No `if` is needed.

```contract
keyframes panel-out:
  to opacity=0 translate="0 12px"

component App:
  action open:
    showModal("panel")
  action dismiss:
    close("panel")
  view:
    column:
      button "Open" press=open
      dialog id="panel" aria-label="Details" closedby="any" -exact-exit-animation="panel-out 160ms ease-in both":
        text "Details"
        button "Done" press=dismiss
```

The exit plays after `close()`, Escape, an outside click and a button with `command="close"`. Until it ends, the dialog stays modal and takes no input. Then the browser closes it, sends one `close` and returns focus to the button that opened it. The backdrop fades with the dialog. `preventDefault()` in a `cancel` handler keeps the dialog open, and `showModal` during the exit keeps it too.

A popover closes at once: the app hears it, and input goes to the page below. Only its picture stays for the exit.

With reduced motion, both disappear immediately.

## Press feedback

An `:active` block with `scale` and a `transition` shrinks a button while it is held. `-exact-press-haptic` plays `selection`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft` or `impact-rigid` as the press starts: iOS on touch-down, macOS on the trackpad as the button goes down, and the web with `navigator.vibrate`. The button uses `appearance="none"`, a bare box (see [controls](controls.md)). A `:hover` block on a native button is refused with `lower-state-target`.

```contract
component Counter:
  state n = 0
  action add:
    n = n + 1
  view:
    button appearance="none" press=add -exact-press-haptic="impact-light":
      transition="scale 120ms ease-out"
      :active:
        scale=0.97
      text `Added ${n}`
```

| Feedback | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `:active` with `scale` | Yes | Yes | Yes | Yes | Yes |
| `-exact-press-haptic` | Yes | Yes | Yes | Refused | Refused |
| `:hover` with `scale` | Yes | Immediate | Immediate | Yes | Yes |
| `:focus-visible` with `scale` | Yes | Immediate | Immediate | Not yet | Yes |

- iOS, macOS and Android play a press over 120 ms with an ease-out curve in each direction, whatever the `transition` says. Linux follows the `transition`, and changes at once without one. The control keeps its resting touch area. On a Mac, a press shows while the mouse button is down, not for a key.
- On iOS, a link dims while it is held, unless its `:active` block styles the link or [a child it names](styles.md#a-child-in-its-parents-state).
- A Mac plays cues on a trackpad with haptic feedback, and other hardware does nothing. macOS has three patterns: `selection`, `impact-light` and `impact-soft` play [`alignment`](https://developer.apple.com/documentation/appkit/nshapticfeedbackmanager/feedbackpattern), the other impacts play `generic`, and `success`, `warning` and `error` play `levelChange`. The same holds for the `haptic` action.
- On Android, a control with `:active` paint, on itself or on [a child that it names](styles.md#a-child-in-its-parents-state), or with `-exact-press-opacity` plays that in place of the default ripple. Inside a `scroll` or `list`, the press waits a moment so that a scroll does not set it off. A quick tap still reaches the full effect. A link inside a paragraph keeps the ripple, and so does a control with glass or an opaque gradient whose `:active` changes only the fill. A native view that draws on its own surface, such as a camera preview, neither scales nor fades with a pressed control around it. A `video` or `iframe` scales with the control and does not fade.

## Respect reduced motion

Read the person's preference from the `exactViewport()` resource and choose values from it. This view skips its entrance when the person asks for less motion.

```contract
keyframes rise:
  from opacity=0

type Media = {
  prefersReducedMotion: bool,
}

component Welcome:
  resource media = exactViewport() as shape Media
  derive still = media.prefersReducedMotion
  view:
    column padding=16 gap=8 animation=(still ? "none" : "rise 320ms ease-out both"):
      text "Welcome"
```

Inside a `style` block, put the overrides under `when env.reducedMotion:` to read the same preference without declaring a resource.

- **Web** reports the preference. Transitions and animations keep their timing, so switch them with the resource or the style rule.
- **iOS** reports Reduce Motion. With it on, transitions jump to their end, keyframes and exit animations are skipped, and press feedback is instant.
- **macOS** reports Reduce motion, before the first frame and after each change. With it on, transitions jump to their end, the host skips keyframe and exit playback, and press feedback is instant. A finite animation with `forwards` or `both` fill keeps its final value.
- **Android** reports `true` when system animators are disabled. It checks at launch and on resume. On Android 13 and later, it also reports changes while the app is active. With Remove animations on, `opacity`, `scale`, `translate` and layout transitions jump to their end, a finite animation goes straight to its end, an endless one waits until the setting is off again, an exit animation is skipped, and press feedback is instant. Before Android 13 it then starts when the app shows again or its scene changes.
- **Windows** always reports `false`, and refuses this example for its `keyframes`.
- **Linux** reports `true` when GTK animations are off, and follows changes while the app runs. Transitions then jump to their end, a finite animation goes straight to its last frame, an endless one does not play, an exit animation is skipped, and a sheet skips its settle.

## Locate a press

On the web, iOS, Android, macOS, Linux and Windows, a button's `press` action can read the release point and click count.

```contract
component Chart:
  state x = 0
  state y = 0
  action place(e: MouseEvent):
    if e.detail > 0:
      x = e.offsetX
      y = e.offsetY
  view:
    column:
      button press=place aria-label="Reading activity" width="15rem" height="8rem":
        text "Chart"
      text `${x}, ${y}`
```

The origin is the top left of the handler's padding box, just inside the border. Pressing the label still gives the button's point. On macOS, an inline link uses the box enclosing its visible text. The offsets are logical pixels before scrolling, translation, rotation and scale, including transforms on ancestors. For the viewport point use `clientX` and `clientY`.

The first mouse click gives `detail` 1 and a double click gives 2 on the second release. On Linux, a touch tap gives 1 and ends any mouse click sequence. A key or assistive activation such as TalkBack gives zero for both points and for `detail`. A tap at the origin has a positive count. A scroll that cancels the press sends nothing.

On the web, macOS, iOS, Android and Linux, `e.pointerType` tells a mouse from a finger or a pen, and is `""` for a key or an assistive tool. [Other fields](contract-grammar.md#event-records) name the element under the pointer and the lock keys.

Use a button in the page for position-sensitive actions. On iOS and Android, `exact check` refuses reads of the offsets and `detail` on native alert buttons. On iOS this also applies to controls such as switches and toolbar items. On macOS, native toolbar, menu and status items and native alert buttons send no pointer sample. Without a sample, both points and `detail` are zero and `pointerType` is `""`.

## Gestures

`gesture="..."` declares how a finger moves an element. The value is a literal string of clauses separated by `;`, and a combinator joins two clauses by their index, counting from 0. On an element with children, write `gesture` and its handlers as indented lines inside its block, as the [sheet](#resize-a-sheet) does. Release actions take numbers. A `dblclick` action can also take a `TapEvent`, and a `panrelease` action a `PanEvent`.

```contract
component Photo:
  state x = 0
  state y = 0
  state zoom = 1
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  action toggleZoom(e: TapEvent):
    if zoom == 1:
      x = x + (100 - e.offsetX) * 1.6
      y = y + (60 - e.offsetY) * 1.6
      zoom = 2.6
    else:
      x = 0
      y = 0
      zoom = 1
  view:
    column padding=16 overflow="hidden":
      box width=200 height=120 background-color="AccentColor"
        gesture="photo-transform(min-scale=1, max-scale=4); tap(taps=2); simultaneous(0, 1)"
        transformrelease=place
        dblclick=toggleZoom
        translate=`${x}px ${y}px`
        scale=zoom
```

On iOS, Android and the web, `e.offsetX` and `e.offsetY` give the final lift in logical pixels from the top left of the padding box of the element with `dblclick`, even when the finger lands on a child. The offsets account for scrolling and undo translation, rotation and scale. Linux reports the GTK widget coordinates, including the border. A lift just outside the box can give a negative offset. Use a literal `gesture` that includes `tap(taps=2)` so the compiler can check the pairing.

To keep the tapped point under the finger when zooming from 1× to 2.6×, add 1.6 times the distance from the tap to the centre to the current translation on each axis. On a 400-pixel-wide photo, `(200 - e.offsetX) * 1.6` moves the photo right by 160 at x = 100 and left by 160 at x = 300.

| Clause, with its defaults (times in seconds) | Handler | The action receives |
| --- | --- | --- |
| `swipe(right\|left\|both, knee=64, resistance=0.2, commit=…, cancel-press=…, haptic=…, scroll=directional)` | `swiperight`, `swipeleft` | Nothing |
| `detents(translate, d0, d1, ..., resistance=0.2, scroll=directional)` | `detentrelease` | Target, velocity |
| `detents(height, d0, d1, ...)`, `height-drag(min=0, max=600, detents=a b c, scroll=block)` | `heightrelease` | Height, velocity |
| `photo-transform(min-scale=1, max-scale=4, cx=0, cy=0, scroll=block)` | `transformrelease` | x, y, scale, and their three velocities |
| `tap(taps=1, slop=4, max-duration=0.35, gap=0.30)` | `dblclick`, with `taps` of 2 to 5 | An optional `TapEvent` |
| `long-press(duration=0.4, slop=10, scroll=block)` | `longpress` | Nothing |
| `pan(x\|y\|any, slop=4, cross-slop=…, pointers=1)` | `panrelease` | Horizontal and vertical velocity, then an optional [`PanEvent`](#tell-one-pan-from-another) |
| `pinch(min-delta=0.05)` | `pinch`, `pinchrelease` on [the web, Android, iOS and macOS](#pinch-a-grid-or-a-map) | Scale, x, y |
| `rotate(min-deg=5)` | None yet | |

On iOS and the web, a `long-press` on a button, or on an element inside one, takes the hold: `longpress` runs and the button's `press` does not. A shorter touch still presses the button. On the web, a gesture inside a button does not run when the button has a `gesture` of its own, so put the `long-press` on the button.

On Linux, put a sequence such as `gesture="long-press(duration=0.3); pan; sequence(0, 1)"` and the `longpress` handler on a container inside the button, such as a `column`. A hold there runs `longpress` without pressing the button, and a tap still presses it. Linux refuses a `gesture` on the button itself, and a `long-press` without the `pan` and `sequence(0, 1)`.

With `swipe(both, knee=64)`, the matching handler runs if you release the element at least 64 logical pixels to either side of its original position. That is the position its `translate` gives it: a card with `translate="40px 0px"` starts at 40 and returns to 40. On iOS, macOS, Android and the web, add `commit=110` to leave the element 110 logical pixels from that position in the direction of the swipe.

To let the distance follow the width of the element, write it as a percentage: with `swipe(both, knee=25%)`, it is 80 on a card 320 wide and 150 on a card 600 wide. The share is over 0% and at most 100% of the element's laid-out width with its padding and border, before any `scale`. The width at the start of the drag counts for the whole drag. `commit` stays a number. Write the percentage in the app's source: a gesture whose text arrives with data takes a number.

Omit `commit` to return to the starting position. On iOS, macOS, Android and the web, the element follows your finger or the mouse. With reduced motion on, it jumps directly to its target on release or cancellation. Turning on reduced motion during a return finishes it immediately. The threshold stays the same. A 40-point swipe calls neither handler and a 90-point swipe calls one. Linux restores the starting position on release regardless of `commit`.

On iOS, macOS, Android, Linux and the web, a released `pan(...)` returns the element to its `translate`. To leave it where the finger or mouse let go, add the `dx` and `dy` of the [`PanEvent`](#tell-one-pan-from-another) to that position in `panrelease`.

A drag that starts on a button moves the element without pressing the button. The button can be inside the element or around it. On iOS and the web, a finger or mouse that moves less than 10 pixels can still press the button, and the release action also runs once the drag has begun (after 4 pixels, or the clause's `slop`). On iOS, a short flick that sends the element 10 points or more away does not press it, and a `swipe(...)` that does not commit does. On Android, a finger that moves past the system's touch slop presses nothing. On macOS, neither does a mouse that moves more than 4 pixels. On Linux, a drag or a swipe takes the press as soon as it begins.

`cancel-press=knee` in a `swipe(...)` lets the press of a button last until the drag reaches the knee. With this flashcard, a drag that turns back after 40 pixels still shows the answer. One that goes past 64 and returns does nothing, and a release past 64 only grades:

```contract
component Card:
  state result = "Question"
  action show:
    result = "Answer"
  action grade(value: string):
    result = value
  view:
    column:
      box width="100%" height=160 gesture="swipe(both, knee=64, cancel-press=knee)" swipeleft=grade("Again") swiperight=grade("Good"):
        button "Show answer" press=show width="100%" height=160
      text result
```

A finger that drags 40 pixels presses nothing on the web, with or without the option, because the browser sends no click after it. `cancel-press` has no default. Write it in the app's source, not in text that arrives with data.

On iOS, macOS, Android and the web, `haptic=` in a `swipe(...)` chooses the feedback at the knee. With `haptic=both`, a light tap says that a release now runs the handler, and a second one says that it no longer does. Choose the value from state to follow a setting:

```contract
component Card:
  state haptics = true
  state result = ""
  action toggle:
    haptics = !haptics
  action grade(value: string):
    result = value
  view:
    column:
      box width="100%" height=180 gesture=(haptics ? "swipe(both, knee=64, haptic=both)" : "swipe(both, knee=64, haptic=none)") swipeleft=grade("Retry") swiperight=grade("Done"):
        text "Drag either way"
      button "Haptics" press=toggle aria-pressed=haptics
      text result
```

| Value | Feedback |
| --- | --- |
| `haptic=outward` | One cue each time the element passes the knee. It is the default on iOS and Android. |
| `haptic=both` | A light tap each time the element passes the knee, and another when it comes back. |
| `haptic=none` | None. The swipe still calls its handler. |

Small movements around the knee play nothing more: the next cue waits until the element has moved 4 logical pixels away from it. A change of `haptic` during a drag counts from the next crossing and leaves the drag as it is. Changing `knee` keeps the card in place and applies the new distance to the next movement and to release, while removing the held direction cancels the swipe and returns the card to rest.

A page vibrates only if you write `haptic=outward` or `haptic=both`, in a browser that has [`navigator.vibrate`](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/vibrate). Chrome on Android allows it after the first tap on the page. Safari has no vibration. The settings of an Android device can turn the feedback off.

On a Mac with a haptic trackpad, `both` plays the alignment pattern and `outward` plays the generic pattern. A Mac stays quiet when you omit the option. Linux accepts `haptic=none` and refuses the other values with `prop.gesture.haptic`. Write the option in the app's source so the build can select the feedback code.

On macOS, hold the button of the mouse or trackpad to swipe. A two-finger swipe scrolls instead, or shows the actions of a list row or Delete on a [card with `delete`](interactions.md#let-people-swipe-a-card-to-delete-it).

On the web, iOS and Android, `swipe(...)` yields to system Back if the drag starts 20 logical pixels or less from the viewport's leading edge (left in left-to-right layouts, right in right-to-left layouts). Even on a left-to-right web page with no navigation stack, a drag from `x = 20` yields and one from `x = 21` can trigger the handler. Extend narrow swipe targets beyond that strip.

On a pushed iOS page, a horizontal drag that starts on the element beyond that strip swipes the element, even in a direction without a handler. From iOS 26, the same drag elsewhere on the page can go Back.

- **Combinators:** `simultaneous(i, j)`, `exclusive(i, j)`, `sequence(i, j)` (or `sequence(i, j, gap=0.25)`) and `require-failure(i, j)`. Without `gap`, `sequence(i, j)` unlocks `j` as soon as `i` begins, so `long-press(duration=0.35); pan; sequence(0, 1)` is a hold and then a drag without lifting. With `gap`, `j` unlocks after `i` ends and must start within `gap` seconds.
- **Scroll:** `scroll=` takes `yield`, `block`, `simultaneous`, `directional` or `handoff`, and sets how the gesture shares a touch with an enclosing scroll view.
- **Limits:** 16 detents in a clause, 16 touches at once, and `sequence` and `require-failure` chains at most 8 deep. On release, the host settles the element with its own spring (stiffness, damping, mass): 300, 32, 1 on iOS and macOS, 320, 34, 1 on Android and 100, 10, 1 on the web.
- **Release timing:** On iOS and Android, a `transition` on the element replaces that spring for each of `translate`, `scale` and `rotate` that it names. On macOS, it does so for the `translate` of a swipe. On the web, a literal `transition` leaves the spring in place. See [Animate a change with `transition`](#animate-a-change-with-transition).

The web runs gestures in a WebAssembly runtime, `motion.wasm`. A release can supply the `web-motion` part. In a checkout, `exact check web` and web builds reuse a compatible runtime or build it offline with Cargo for `wasm32-unknown-unknown`. You can also set `EXACT_WEB_MOTION_WASM` to a matching `exact_web_motion.wasm`. See [Publish gestures](../../@main/web/AUTHORING.md#publish-gestures).

On iOS, gestures run in an app from `exact build ios`. For `exact dev ios`, an app that uses a Swift or Rust provider can run gestures through the module SDK. This includes providers from standard packages. Without a provider, use a CLI built from an Exact checkout to [link the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout). An installed toolchain stops with `dev.refused` in that case.

Android runs every clause with the system's touch slop.

On macOS, a mouse drag with `swipe(...)` or `pan(...)` calls `swipeleft`, `swiperight` or `panrelease`. Holding the mouse button down with `gesture="long-press"` calls `longpress` after the system hold time. Set `duration` in seconds to choose the delay.

macOS sends [`dblclick`](interactions.md#gestures-and-pointer-events) on the second click and needs no `gesture` for it. If the element has a `gesture`, such as a `swipe(...)`, add `tap(taps=2)` to it. macOS refuses a `dblclick` action that takes a `TapEvent`. To read where the click was, take a `MouseEvent` in `press`. Its `detail` is 2 on the second click.

Linux accepts six literal shapes on a container, and refuses others with "Linux needs a supported literal gesture on each target": `photo-transform(...); tap(taps=2); simultaneous(0, 1)`, `long-press(...); pan; sequence(0, 1)`, a single `swipe(...)`, `height-drag(...)` with block scrolling, `detents(translate, ..., scroll=handoff)`, and one `pan(x)` with one `pan(y)`, alone or beside one `photo-transform(...)`, one `pinch(...)` and one `tap(taps=2)`. In the last shape every clause keeps its default `scroll`, and a pan starts with one or two fingers.

### Tell one pan from another

End a `panrelease` action's parameters with a `PanEvent` to learn which pan ended and how far it went. `e.clause` is the index of the `pan(...)` in the declaration, counting from 0 as combinators do. `e.dx` and `e.dy` are the logical pixels from the point where the pan began to the lift, without the `slop` before it. In this viewer a horizontal drag turns the page and a downward drag of more than 100 closes the photo:

```contract
component Viewer:
  state page = 5
  state open = true
  action choose(vx: number, vy: number, e: PanEvent):
    if e.clause == 1:
      open = e.dy <= 100
    else:
      page = e.dx < 0 ? page + 1 : page - 1
  view:
    column padding=16:
      text (open ? `Photo ${page}` : "Closed")
      if open:
        box width=200 height=300 background-color="AccentColor"
          gesture="pan(x, slop=12, cross-slop=30); pan(y, slop=30, cross-slop=12)"
          panrelease=choose
```

The first pan to begin keeps the drag, whatever direction the finger takes next. Without `cross-slop`, a pan along `x` or `y` begins once the finger has moved `slop` pixels, if it moved at least as far along that axis as across it. With `cross-slop`, it begins `slop` pixels along its axis and fails if the finger first moves `cross-slop` pixels across it. Neither limit goes below the platform's own touch slop. The two clauses above split every drag between them. `pan(any)` has no axis and refuses `cross-slop`.

To let the photo zoom as well, track the drag with `photo-transform` and let a second finger end both pans:

```text
pan(x, slop=12, cross-slop=30, pointers=1..2); pan(y, slop=30, cross-slop=12, pointers=1..2);
photo-transform(min-scale=1, max-scale=4); pinch(min-delta=0);
simultaneous(0, 2); simultaneous(1, 2); simultaneous(2, 3); exclusive(3, 0); exclusive(3, 1)
```

A one-finger drag then runs `panrelease` before `transformrelease`. A pinch runs only `transformrelease`, even if it ends at the original scale.

A `PanEvent` needs a literal `gesture` and no `pan` handler on the element. Linux accepts it with `long-press(...); pan; sequence(0, 1)` and with a `pan(x)` beside a `pan(y)`, as in both examples. On macOS a mouse drag reports the winning pan and its travel. Windows refuses the record.

### Pinch a grid or a map

On the web, Android, iOS and macOS, `gesture="pinch(...)"` with a `pinch` action lets two fingers change something that your app draws: the columns of a photo grid, or the scale of a map or a chart. `pinch` runs while the fingers move, at most once per frame. `pinchrelease` runs once at the end. In this grid, spreading the fingers makes the photos larger:

```contract
component App:
  state columns = 3
  state held = 3
  action zooming(scale: number, x: number, y: number):
    columns = min(6, max(1, round(held / scale)))
  action settled(scale: number, x: number, y: number):
    let count = min(6, max(1, round(held / scale)))
    columns = count
    held = count
  action show(count: number):
    columns = count
    held = count
  view:
    column width="100%" height="100%":
      row gap=8 padding=8:
        button "Larger photos" press=show(columns - 1) disabled=(columns == 1)
        button "Smaller photos" press=show(columns + 1) disabled=(columns == 6)
      scroll flex=1 aria-label="Photos" gesture="pinch(min-delta=0.05)" pinch=zooming pinchrelease=settled:
        row flex-wrap="wrap":
          for n in [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21] key=n:
            image `https://picsum.photos/id/${n}/600` width=`${100 / columns}%` aspect-ratio="1" object-fit="cover" alt=`Photo ${n}`
```

- Both actions receive three numbers: the distance between the fingers relative to the start, and the `x` and `y` of the point halfway between them. A `scale` of 1 is no change and 2 is twice as far apart. `x` and `y` are viewport coordinates, like `clientX` and `clientY`.
- The element stays as it is. Your action decides what the scale changes. Keep the value from before the pinch, as `held` does here, and apply `scale` to it.
- If the system takes the fingers away, `pinchrelease` receives a scale of 1. The grid then returns to the columns it had.
- `min-delta` is the share by which the distance must change first. At the default 0.05, fingers 200 pixels apart pinch once they are 210 or 190 apart. The first `pinch` includes that change.
- One finger still scrolls the grid. On Android, a second finger ends that scroll and can pinch at once. In a browser, lift the first finger before you pinch.
- **Mouse and keyboard:** these have no two fingers. Put buttons beside the grid that make the same change, as above, for everyone who cannot pinch.
- **Trackpads:** on macOS, pinch over the element to zoom around the pointer. In a browser, a pinch on a trackpad and Control with the wheel run the same actions. A wheel has no lift, so `pinchrelease` runs a quarter of a second after it stops. The page's own zoom stays off over the element.
- On Android, a pinch also works on the `scroll` of a sheet whose `detents(...)` has `scroll=handoff`. A second finger stops the scroll, and the sheet stays where it is. While a finger moves the sheet, a second one does nothing.

To zoom a single photo, use [`-exact-max-zoom`](interactions.md#zoom-a-photo) instead. The `scroll` then zooms around the fingers and moves over the enlarged photo by itself, and a double tap works too.

`exact check` refuses `pinch` and `pinchrelease` for Linux and Windows. Keep the buttons there.

## Drag handles

### Resize a sheet

A handle is an element that drags an ancestor, the target, which has a literal `id` that the handle names. For a sheet, the target has a numeric `height` bound to state and `box-sizing="border-box"`. The handle has `heightDragFor` and `heightrelease`, whose action receives the height and its velocity.

```contract
component Sheet:
  state sheetPx = 200
  action release(height: number, velocity: number):
    sheetPx = height
  view:
    column padding=16:
      column id="sheet" height=sheetPx box-sizing="border-box" background-color="AccentColor":
        transition="height 250ms ease-out"
        column heightDragFor="sheet" heightrelease=release touch-action="none" aria-label="Resize the sheet":
          text "Drag to resize"
```

- **Web:** the drag starts after more than 4 px of mostly vertical movement, and a cancelled drag sends no release. The height settles with the target's own `transition`, timed or spring.
- **iOS:** a downward drag that starts in a list resizes the sheet once the list is at its top. `detents(..., scroll=handoff)` passes one touch between a list and a sheet.
- **Android** blocks scrolling during the drag. **macOS** plays the `height` transition but does not deliver the drag yet. On **Linux**, the handle needs `touch-action="none"`, and the sheet takes at most one literal `height` transition, which plays on release.

### Move and zoom a photo

Put the moving element inside a clipping box, and a handle with `transformDragFor` inside the moving element. Both the clipping parent and the moving target must be plain views (`column` or `box`) with zero padding and zero border: the clipping parent sets `overflow="hidden"`, and the target sets `width="100%"`, `height="100%"` and `box-sizing="border-box"` (`lower-transform-drag-ineligible` warns when any of these are missing). The handle needs two actions: `transformgeometry` receives the clip's and the photo's width and height, on mount and on resize, and `transformrelease` receives x, y, scale and their three velocities. Without both, it is refused with `lower-transform-drag-handlers`.

```contract
component PhotoZoom:
  state x = 0
  state y = 0
  state zoom = 1
  state clipW = 0
  action measure(cw: number, ch: number, pw: number, ph: number):
    clipW = cw
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  view:
    column width="100%" height=240 overflow="hidden" padding=0 border-width=0:
      column id="photo" width="100%" height="100%" box-sizing="border-box" padding=0 border-width=0:
        translate=`${x}px ${y}px`
        scale=zoom
        column transformDragFor="photo" transformgeometry=measure transformrelease=place touch-action="none" width="100%" height="100%" aria-label="Drag photo":
          box width="100%" height="100%" background-color="AccentColor"
```

On the web, omit `gesture` on the `transformDragFor` handle. Its drag recognizer ignores touches on elements with their own gestures.

For the release alone, put `gesture="photo-transform(...)"` on the moving element, as in [Gestures](#gestures). The web, iOS and Android deliver the drag, macOS does not deliver it yet, and Linux refuses it.

`touch-action` differs by host:

- **Web:** prints every CSS value. On an element with `gesture`, the page replaces your value with the one that the gesture needs. A `heightDragFor` or `transformDragFor` handle has a default value, and yours takes its place.
- **iOS** accepts literal `auto`, `none` and the `pan-` values. They choose the directions an enclosing scroll view can take. A [zoomable scroll](interactions.md#zoom-a-photo) also accepts `manipulation` to turn off double-tap zoom. UIKit refuses computed values and values that include `pinch-zoom` with `host.ios.node.N.style.touch_action`.
- **Android:** takes every literal CSS value. `none` and the `pan-` words narrow what an enclosing scroll view can take from a finger, but not from a mouse wheel. `manipulation` leaves every scroll, and `pinch-zoom` alone leaves none. A [`scroll` that zooms](interactions.md#zoom-a-photo) keeps its pinch with either value, on the `scroll` or inside it, and an enlarged photo still moves under one finger. As in browsers, the value counts up to the nearest scroller around the finger. A `list` with `refresh` inside the element can be pulled whatever the element's value is, also when the list is too short to scroll.
- **macOS** uses `none` and the `pan-` values to choose which mouse drags reach `pan=`. A mouse drag never scrolls the page. On a `canvas`, the value decides which wheel and trackpad scrolls reach the page. Keep `pinch-zoom` separate from the individual directions.
- **Linux:** takes only `none`, and only on a `heightDragFor` or `reorderFor` handle. The canvases below take more.
- **Windows:** refuses it.

On the web, iOS and Android, `pan-left`, `pan-right`, `pan-up` and `pan-down` each allow one scroll direction. The finger moves the other way. For example, `pan-left` lets the page scroll left when a finger moves right. You can combine one horizontal value and one vertical value. The direction at the start of the drag decides who keeps it, even if the finger turns back. Right-to-left text leaves the directions unchanged.

This row takes a drag to the left and leaves a drag to the right to the pager around it. A vertical drag can scroll the feed. On macOS the row also takes a mouse drag to the left.

```contract
component App:
  state shift = 0
  action drag(dx: number, dy: number):
    shift = min(0, shift + dx)
  action settle(vx: number, vy: number):
    shift = 0
  view:
    row height=64 touch-action="pan-left pan-y" pan=drag panrelease=settle translate=`${shift}px 0px`:
      text "Swipe me to the left"
```

On iOS, Android, macOS, Linux, Windows and the web, a `canvas` declared under [`surfaces` in `app.json`](../../@main/contract/reference/docs/recipes/gpu-module.md) keeps every scroll that starts on it by default. Write a literal `touch-action` to leave some scrolls to the page around it:

- `touch-action="pan-y"` leaves scrolls up and down.
- `touch-action="pan-x"` leaves scrolls to the sides.
- `touch-action="auto"` leaves both.
- On Android, macOS and the web, `touch-action="manipulation"` leaves both and `touch-action="pinch-zoom"` leaves none.
- On iOS, macOS, Android and the web, each single direction leaves that scroll to the page.

## Haptic patterns on iOS

On iOS, `apple.haptics` in `app.json` binds a cue to a [Core Haptics pattern](ios-haptics.md), an AHAP file under `haptics/`. The pattern plays wherever its cue plays: a `haptic` action, a press haptic, a gesture or a game. The other hosts ignore `apple.haptics`.

```json
{
  "name": "snap",
  "app": { "id": "org.example.snap", "name": "snap" },
  "apple": { "haptics": { "impact-rigid": "haptics/snap.ahap" } }
}
```

On iOS a swipe plays `impact-rigid` by default as it passes its knee, so this binding plays `snap.ahap`. With [`haptic=both`](#gestures) the swipe uses `impact-light` in each direction. A drag plays `selection` at each detent and a long press plays `impact-medium` as it begins. Android plays its own system haptics at these moments. The web plays none, unless a swipe [asks with `haptic=`](#gestures).

The cue keys are `selection`, `impact`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft`, `impact-rigid`, `success`, `warning` and `error`. `impact` means `impact-medium`, so bind only one of the two. `exact check ios` reports these problems under `apple.haptics`: a key that is not a cue, a path that is not a relative `.ahap` path under `haptics/` or that is a symlink, an app with no haptic action, press haptic, gesture or game to play its cues, and a malformed pattern.

A pattern is `Version` 1.0 with at least one event. Event types are `HapticTransient`, `HapticContinuous`, `AudioContinuous` and `AudioCustom`. A `HapticContinuous` event lasts more than 0 and at most 30 seconds, and `ParameterCurve` points are in time order. Trailing commas are allowed. iOS plays the UIKit feedback instead of the pattern on the Simulator, on hardware without haptics, when playback fails, and when 32 cues are already waiting. Patterns stop when the scene goes inactive.

## Refusals

| Id | Hosts | When |
| --- | --- | --- |
| `lower-attr-value` | All | A `transition` names a layout property, has more than 8 entries or gives a spring a duration, or an `animation` uses a spring. On Android and Linux, also the four cases that iOS reports under the `host.ios.drag-timeline` ids below. |
| `lower-gesture-spec` | All | A `gesture` string, or one of the strings it chooses from, does not parse. |
| `lower-gesture-handler` | All | A gesture handler has no matching clause, such as `swiperight` on `swipe(left)` or `pinch` without a `pinch(...)`, or `pan=` sits beside `detents(...)`. |
| `web.static-required` | Web | An `animation-timeline` with a custom clock. The four cases that iOS reports under the `host.ios.drag-timeline` ids below. A `dblclick`, `longpress`, `swipeleft`, `swiperight` or `detentrelease` handler without `gesture` on the same element. A `transformgeometry` handler without `transformDragFor` or with `gesture` on the handle. |
| `value.style.animation_timeline` | iOS, Android, macOS, Linux | `scroll()` or a custom clock on any of them, `view()` on Android and Linux, or a length or percentage inside `view()` on iOS and macOS. |
| `host.macos.drag-timeline` | macOS | Give a box with a `swipe` gesture an `x` timeline, such as `-exact-drag-timeline="--grade x"`. |
| `host.ios.drag-timeline` | iOS | Neither the element’s own `gesture` nor a descendant’s `transformDragFor` moves it along the axis of its `-exact-drag-timeline`, or the element also has `scroll-timeline`, `transformDragFor` or `heightDragFor`. |
| `host.ios.drag-timeline-name`, `host.macos.drag-timeline-name` | iOS, macOS | A drag uses the same timeline name as a `scroll-timeline` or a `view-timeline`. Give each timeline its own name. |
| `host.ios.drag-timeline-range`, `host.macos.drag-timeline-range` | iOS, macOS | An animation that follows a drag has no `animation-range` of two lengths, such as `0px 64px`. |
| `host.ios.drag-timeline-self`, `host.macos.drag-timeline-self` | iOS, macOS | An element's animation follows its own drag. Put the animation on an element inside it, or outside it with `timeline-scope`. |
| `value.style.transition` | iOS, macOS | A transition property or easing the host does not animate. |
| `command.motion` | Linux and Windows | `motion(transition="none")`. |
| `command.motion.then` | Windows, iOS and macOS apps with a `collection`, and iOS apps with a `canvas` drawer | `motion("card", then=advance)`. |
| `value.style.layout_transition` | Android | A layout transition on a `scroll`, a box whose `overflow` scrolls, a field, a video, a native view, a `dialog`, a popover or a `button` with children. |
| `host.android.animation` | Android | An animation needs a literal or a choice between complete literal strings. |
| `host.android.animation.transform` | Android | [`transform` keyframes](#play-a-sequence-with-keyframes) that stay a list move a form control other than a `button` or `progress`, a video, an `iframe` or a native view. Place it outside the animated box. |
| `host.android.animation.transform-origin` | Android | `rotate` or `translate` keyframes share a box with `transform-origin` and no list to carry it. Move the keyframes to a surrounding box. |
| `host.android.exit-animation.transform` | Android | `-exact-exit-animation` uses [`transform` keyframes](#play-a-sequence-with-keyframes) that stay a list. Write `translate`, `rotate` and `scale` separately. |
| `host.android.transition.<property>` | Android | A transition names `opacity`, `rotate`, `scale`, `translate`, `visibility` or `all` but [Android cannot play it](#animate-a-change-with-transition). |
| `host.android.transition.transform` | Android | Use an explicit `transform` transition on a canvas box. Put gestures, keyframes and a separate `rotate` transition on a surrounding box. |
| `handlers.gesture.dblclick` | Android, Linux | The element with `dblclick` has no `gesture`. On Android add `gesture="tap(taps=2)"`. On Linux add a [shape that it accepts](#gestures), such as `photo-transform; tap(taps=2); simultaneous(0, 1)`. |
| `handlers.gesture.longpress`, `handlers.gesture.swipeleft`, `handlers.gesture.swiperight` | macOS, Android, Linux | The element with the handler has no `gesture`. Add `swipe(left)`, `swipe(right)` or, on macOS and Android, `long-press`. For `longpress` on Linux, add `long-press(duration=0.35); pan; sequence(0, 1)` to a container. |
| `prop.gesture.haptic` | Linux | Omit `haptic` or use `haptic=none`. |
| `value.style.press_haptic` | Android, Linux | `-exact-press-haptic`. |
| `style-binding.computed` | iOS, macOS, Android, Linux | A computed `animation` value on iOS, or a computed `touch-action` on macOS, Android or Linux. |
| `host.macos.keyframe-animations` | macOS | An entry or exit animation uses an unsupported track, such as `background-color`. |
| `host.macos.touch-action` | macOS | A combination such as `pan-y pinch-zoom` on an element with `pan` or on a `canvas`. Omit `pinch-zoom` to keep the directions. |

An id appears in the finding's message or in its `actual` field. Linux reports some refusals as plain messages, such as "Linux turns a box about the z axis only. Remove the other axis from rotate".
