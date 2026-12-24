# Navigation bars, tabs and split views

A route's `header` becomes the platform's navigation bar on iOS and macOS. Tabs keep a stack of screens each, and a split shows a list beside its detail when the window is wide enough. This guide builds a mail app with all three.

[Routes and overlays](contract.md#routes-and-overlays) covers how to declare routes and move between them. Read it first if `routes`, `push` and `outlet` are new to you.

## A mail app

```contract
routes nav:
  tab mail "/" split width=320 minWidth=700 empty=NoMessage Mail:
    message "/message/:id" Message
    compose "/compose" modal Compose
  tab search "/search" Search
  notfound render=build

type Mail = {
  id: string,
  from: string,
  subject: string,
}

fn mails() -> Mail[] = [
  Mail(id="1", from="Garden club", subject="Lunch on Friday"),
  Mail(id="2", from="Study group", subject="Compiler notes"),
]

component App:
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = top(nav).name == "message" && url.startsWith("/message/") ? replace(nav, url) : go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      row role="tablist":
        button role="tab" aria-controls="panel-mail" aria-selected=(nav.tab == "mail") press=pick("mail") testId="tab-mail" flex=1:
          image "symbol:mail"
          text "Mail"
        button role="tab" aria-controls="panel-search" aria-selected=(nav.tab == "search") press=pick("search") testId="tab-search" flex=1:
          image "symbol:search"
          text "Search"

component Mail:
  view:
    column testId="inbox" navigationScroll="mail-list" display="flex" flex-direction="column":
      header display="flex" align-items="center" padding="8px 16px":
        text "Inbox" role="heading" aria-level=1 flex=1
        link href=path("compose") aria-label="New message" testId="new":
          image "symbol:compose"
      list id="mail-list" listStyle="inset-grouped" flex=1 min-height=0:
        section:
          for m in mails() key=m.id:
            link href=path("message", m.id) testId=`mail-${m.id}`:
              text m.subject

component Message(id: string):
  view:
    column testId="message":
      header padding="8px 16px":
        text "Message" role="heading" aria-level=2
      for m in mails().filter(x => x.id == id) key=m.id:
        text `${m.from}: ${m.subject}` padding=16 testId="body"

component NoMessage:
  view:
    column align-items="center" justify-content="center" height="100%":
      text "No message selected" testId="empty"

component Compose:
  action cancel:
    nav = back(nav)
  view:
    column testId="compose" navigationPresentation="modal":
      header display="flex" align-items="center" padding="8px 16px":
        button "Cancel" id="back" press=cancel testId="cancel"
        text "New message" role="heading" aria-level=2 flex=1
      textarea value="" aria-label="Message" height=200

component Search:
  view:
    column testId="search":
      header padding="8px 16px":
        text "Search" role="heading" aria-level=1
```

This app passes `exact check` on the web, iOS, macOS and Android. For Linux, remove `split width=320 minWidth=700 empty=NoMessage`, the route's `modal` and the column's `navigationPresentation="modal"`.

`follow` replaces an open message at the top of the stack, so `back(nav)` returns to the list. The browser keeps its own history. After you follow links to two messages, the browser's Back button returns to the first message.

## What a header becomes

Put a `header` first in the route's component, after an optional `head`. Give it one heading for the title. A header with only bar controls can omit the heading.

| In the header | On iOS and macOS |
| --- | --- |
| The heading | The title. On iOS, `aria-level=1` is a large title and any other level a small one. macOS has one size. |
| Buttons and links before the heading | Items on the leading side |
| The same after the heading | Items on the trailing side |
| `role="status"` text | An item on the corresponding side on iOS. The Mac toolbar skips it. |
| The first other text after the heading | The subtitle on iOS 26 and later |
| The first `input type="search"` | The search field |
| The first `role="tablist"` | A segmented control in place of the title |

The web keeps the header at the top of the page, and Android and Linux draw it as you wrote it.

- `exact check` warns [`lower-header-unplaced`](#warnings-and-refusals) for anything else in the header, such as a second search field. iOS leaves it out.
- To let a large title shrink as the list scrolls, set `navigationScroll` on the route's outer element to the `id` of the `scroll` or `list`.
- A pushed screen with no `header` still gets a bar with a Back button. The first screen of a stack gets none.

### Hide the bar or make it clear

`navigationBar` on the route's outer element takes one of three values:

| Value | Result |
| --- | --- |
| `auto` | The platform's bar. This is the default. |
| `none` | No bar. iOS and Android draw your `header` in the page, and the iOS edge swipe still goes back. Linux hides the `header`. |
| `transparent` | A clear bar over the top of the scrolling content, for a screen that starts with a photo. |

A `chrome` block in the route's component sets the same things in one place:

```contract
routes nav:
  tab photos "/" Photos:
    photo "/photo/:id" Photo
  tab albums "/albums" Albums
  notfound render=build

component App:
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet
      row role="tablist":
        button role="tab" aria-controls="panel-photos" aria-selected=(nav.tab == "photos") press=pick("photos"):
          text "Photos"
        button role="tab" aria-controls="panel-albums" aria-selected=(nav.tab == "albums") press=pick("albums"):
          text "Albums"

component Photos:
  view:
    column:
      header:
        text "Photos" role="heading" aria-level=1
      link "Open the lake photo" href=path("photo", "lake")

component Photo(id: string):
  chrome:
    title = `Photo: ${id}`
    bar = "none"
    tab-bar = false
  view:
    column:
      header:
        text id role="heading" aria-level=2

component Albums:
  view:
    column:
      header:
        text "Albums" role="heading" aria-level=1
```

`title` is the document's title, `bar` is `navigationBar`, and `tab-bar = false` hides the tabs while this screen shows. `scroll-edge = primary` names the screen's first vertical `scroll` or `list` as its `navigationScroll`.

### Going back

Back removes the top screen and does nothing on the first one. iOS adds the edge swipe, macOS a toolbar button, Android its system gesture, and Linux the Back key, Alt+Left and Escape.

`navigationBack="back"` on the root names a control by its `id`. While that control is on screen, Back presses it instead, so Back and Cancel do the same thing in the example's compose screen. The value is an `id`, not the name of an action: `lower-navigation-back-id` warns when nothing has it.

On Android, Back on the first screen of any tab leaves the app.

On the web, Back and Forward put the page and each `scroll`, `list` or `overflow="auto"` box where the reader left it. Write `scroll-restoration="manual"` on a box that your app places itself, such as a carousel with a bound `scrollLeft`.

## Tabs

`tab mail "/"` declares a tab, and the routes indented under it belong to its stack. `select(nav, "mail")` shows a tab as the person left it. Selecting the tab that already shows returns it to its first screen. With `outlet`, each tab button needs `aria-controls="panel-<tab name>"`.

The first tab's path must be `/`, or the app needs a `notfound` route.

A tab bar is native on iOS and on macOS, but each asks for different content:

| Host | When it draws its own control |
| --- | --- |
| iOS | A horizontal bar with at least two visible tabs becomes a `UITabBarController` when each tab has a symbol or bundled image and a name. For an icon alone, supply the name with `aria-label`. |
| macOS | A row of at least two text-only tabs becomes an `NSSegmentedControl` when the row and its buttons have no background, border, key action or hover action. |
| Web, Android, Linux | Never. The row is drawn as you wrote it. |

So the example has a native tab bar on iOS and a drawn row on the Mac. Without the images it is the other way around. On an iPad the tabs stay in a bar: there is no sidebar.

- Text inside a box in a tab, such as `row: text "3"`, is its badge on iOS.
- `rel="search"` marks one tab as the search tab on iOS 18 and later.
- `appearance="none"` on the `tablist` keeps your own drawing on iOS.
- To hide a tab, set `display="none"` on it. An `if` around it changes which tabs exist.

[Recipe: tabs](../../@main/contract/reference/docs/recipes/tabs.md) has a tab bar that shrinks as the page scrolls.

## Show a list beside its detail

`split` on a route's line shows that route and the screen below it side by side:

```text
tab mail "/" split width=320 minWidth=700 empty=NoMessage Mail:
```

| Field | Meaning | Default |
| --- | --- | --- |
| `width` | The list's width | 320 |
| `minWidth` | The window width at which the split opens | 600 |
| `minPane`, `maxPane` | How narrow and wide the list can get. On the web they add a divider to drag. | |
| `empty` | A component for the detail side while nothing is open. It can have no state. | Blank |

**On iOS, use [the standalone `core` build](platforms/ios.md#build-the-app) to see both columns.** `exact dev ios` and apps stamped by `exact build ios` use a prebuilt host that shows one screen at a time, even on a wide iPad. When you declare a split, `exact dev ios` warns you and prints the build command. If you also read `splitCollapsed`, the host cannot report the split state, so the preview refuses to launch.

Below `minWidth`, the app shows one screen at a time, and the message opens on top of the list. An open message stays open when the window changes size. Without `minWidth`, an iPad also shows one screen while its window is compact, as in Slide Over.

- The split needs a route line. A list and a detail in one window do not split by themselves.
- The detail must be a route indented under the split route, and not a `modal` one (`route-split-leaf`).
- A split can hold one more split, for three columns.
- Linux refuses `empty`.

`navigationSplit="split"` on the first pane of a hand-written stack means the same as the route line. `navigationSplit=320`, with a number, splits only the published web page, from 900 pixels. iOS, macOS and Android ignore it, and Linux refuses it.

## Sheets

`compose "/compose" modal Compose` opens a sheet on iOS, macOS and Android. On the web, put `navigationPresentation="modal"` on the outer column of `Compose` as well. This gives the sheet a dialog role and lets Escape close it. With only `modal` on the route, use Cancel to go back.

Two other route options change the presentation.

- `fullscreen` covers the whole window.
- `modal-on-compact` is a sheet below 600 pixels and an ordinary pushed screen above that.

`detents="medium large"` after `modal` sets the heights a sheet can rest at on iOS and Android. It opens at the first one. On Android a modal route without `detents` covers the whole window, and so does one that shows a `video`. `navigationDetent` is for a `dialog` or a popover: on a route, iOS, macOS, Android and Linux refuse it.

[Recipe: edit in a sheet](../../@main/contract/reference/docs/recipes/edit-sheet.md) fills a form from a row and saves it.

## Test it

Save this test in `app.test.contract` beside the mail app and run `exact test`. The `size` step sets the window width and height.

```contract
test "a wide window shows the list, then the message beside it":
  size 1200x800
  clock settle
  expect text "empty" == "No message selected"
  tap "mail-1"
  clock settle
  expect layout "inbox" width == 320
  expect layout "message" width == 880
```

`exact test` does not draw native bars. Run the app on a phone and a Mac to see those.

## Warnings and refusals

| ID | Cause |
| --- | --- |
| `lower-header-unplaced` | The bar has no place for something in the `header`. |
| `lower-header-no-bar` | The `header` has two headings, or content and no heading, so there is no bar. |
| `lower-back-twice` | A pushed screen draws its own Back button and gets the bar's too. |
| `lower-screen-by-state` | Screens are switched with `if`. Use routes, so Back and links work. |
| `lower-route-place` | A pane is not directly inside the navigation root, or a tab has no matching `aria-controls`. |
| `lower-route-scroll` | `navigationScroll` names no scroller in the route. |
| `route-split-leaf` | A `split` route has no screen under it to show. |
