//! What the compiler admits, listed from its own lookups (LLP 1086 D3).
//!
//! `tags.rs`'s `tag`, `attr`, `renamed` and `html_tag` are `match`
//! expressions with no table to iterate; `build.rs` scans their arms'
//! patterns into candidates, and this module keeps the ones the live lookup
//! admits, so the list cannot claim a name the compiler refuses. The style
//! names are a table, `style_names::STYLE_NAMES` (LLP 1081 D8), read whole. The rules
//! no lookup lists (the `head` fields, the attributes admitted only on some
//! tags, compile-time attributes, the two open sets) are named here beside them.

use crate::tags::{self, AttrTarget, Tag};
use contract_syntax::{Attr, Expr, Span};
use exact_kernel_style::{PropId, StyleCodec, StyleId};

/// A prop's literal value grammar, shared by its refusal and `contract vocab`.
pub fn accepts(prop: PropId) -> Option<&'static str> {
    match prop {
        PropId::DeferredGestureEdges => Some(r#""none" or a space-separated list of distinct physical edges (top, left, bottom, right)"#),
        PropId::AudiovisualBackgroundPlaybackPolicy => Some(r#""automatic", "pauses" or "continuesIfPossible""#),
        PropId::Screenbrightness => Some("a number from 0 (the dimmest) to 1 (the brightest)"),
        PropId::LiftInset => Some("inset(<px>) with an optional round <px> radius"),
        PropId::LiftBackground => Some("auto, transparent, or an Exact background or grouped background role"),
        PropId::DropAccept => Some("one literal x-exact/<name> with a drop action, or a list of file types on iOS, macOS and the web"),
        PropId::TextReservation => Some(r#"a list of strings, as in ["Hide", "Reveal character"]"#),
        PropId::DropReject => Some("a list of local item ids excluded by dropAccept"),
        PropId::NavigationDetent => Some("auto alone on an iOS popover for the system sheet heights, or space-separated large, medium, finite positive point heights, or percentages of the sheet's maximum height above 0% and at most 100%; fit-content alone or as fit-content large; otherwise ascending, point heights and percentages (or medium) not mixed, large last"),
        PropId::Target => Some("empty, _blank, _self, _parent or _top (HTML's keywords, in any case), or a window's name, which does not start with _ and is not window-<n> (the agent's label for a window without a name)"),
        PropId::ParagraphDirs => Some("ltr, rtl or auto, HTML's dir words: written, one word for every line; bound, one per source line in order, separated by white space, a line past the last word taking the last"),
        _ => None,
    }
}

/// Host support shared by the text and JSON vocabulary entries.
pub fn host_note(name: &str) -> Option<&'static str> {
    match name {
        "-exact-defer-system-gestures" => Some(
            "iOS only. The active controller asks the system to defer gestures on these edges. Use `none` to cancel an ancestor's request.",
        ),
        "navigationFullSizeContent" => Some(
            "Android only. Write `navigationFullSizeContent=\"true\"` beside `navigationKey` on the page of a sheet whose route line has `modal` and `detents`. At a stop as tall as the window, such as `large`, the sheet starts at the top of the screen, and the page starts below the status bar. iOS, macOS and the web accept it without effect.",
        ),
        "-exact-type-select" => Some(
            "On a macOS workspace table's selection button, `-exact-type-select=w.reading` supplies the string AppKit matches when typing. The cell text and accessible name stay unchanged. An empty or omitted reading uses column text.",
        ),
        "-exact-sizing-titles" => Some(
            "The titles a native `button` can show. The button is as wide as the longest of them and its own title, so a title that changes moves nothing beside it. An authored `width` wins. Only the title it shows is read aloud, copied and found. The button holds one `text`, itself or in an `if`. It can also show a symbol that stays the same, such as `image \"symbol:search\"` outside every `if`, which counts once in the width.",
        ),
        "text-fit" => Some(
            r#"`text-fit="shrink 90%"` draws a line that is too wide at the largest size that fits, down to 90% of its font size. The web, iOS, macOS, Android, Linux and Windows support it for a line with `white-space="nowrap"`. The web, iOS, macOS and Linux also shrink a `text` that wraps: until it fits its `line-clamp`, its `height` or `max-height`, and no word is wider than the box. The `text` elements inside it shrink by the same share. Android and Windows refuse it, and refuse elements inside a line that shrinks. On iOS and macOS a native button with `buttonStyle` or `appearance="auto"` can shrink its title. Set `white-space="nowrap"` and `text-fit` on the button or its first `text`. Everywhere but on the web, `text-overflow="ellipsis"` truncates only a line that is still too wide at the limit. Chrome 159 truncates before it shrinks. To truncate a line at its font size on every target, use `white-space="nowrap" overflow="hidden" text-overflow="ellipsis"`."#,
        ),
        "text-overflow" => Some(
            r#"`text-overflow="-exact-middle"` puts the ellipsis in the middle of a line that is too long, so the end of a file name or an address stays in view. iOS, macOS, Android and Linux support it on a `text` that has a literal `white-space="nowrap"`, `overflow="hidden"` and no elements inside it. Screen readers and copied text have the whole line. On the web, on Windows and in the terminal, give the ending a `text` of its own or write `ellipsis`."#,
        ),
        "font-size" => Some(
            r#"`font-size="-exact-scaled(20px, -exact-title2)"` starts at 20 points and follows the title2 Dynamic Type curve on iOS. On macOS it stays at 20 points. The same size applies to a fallback face. On other targets use a fixed size or a named text style."#,
        ),
        "line-height" => Some(
            r#"`line-height="-exact-gap(4px)"` puts 4 px between one line and the next, and every line keeps the height that its text style or font gives. One line is as high as without it, and three lines are 8 px higher, at every text size. iOS, macOS, Android and Windows support it. The literal `line-height="calc(1lh + 4px)"` gives the same spacing. On the other targets write a height for every line, such as `line-height=1.5`."#,
        ),
        "border-radius" => Some(
            r#"`border-radius="-exact-concentric"` gives a corner the radius of the box around it less the distance between the two edges, so both arcs have one centre. The nearest box with a round corner counts, also the card of a grouped list. `border-radius="max(6px, -exact-concentric)"` sets a least radius. iOS, macOS, Android, Linux and Windows support it. On the web and in the terminal, write the difference, such as `border-radius=16` in a card with `border-radius=24 padding=8`. `env(-exact-display-corner-radius, 0px)` is the corner radius of the display on iOS 26 and later and Android 12 and later. Use it alone or in `calc()` and `max()`. Elsewhere the fallback applies."#,
        ),
        "intersect" | "intersect-margin" => Some(
            "The web, macOS, Linux and standalone iOS apps deliver `intersect`. Use it on any element. For paging, use a keyed marker as in `contract vocab responsive-columns`. It reports once on mount, then on every entry and exit at threshold 0, relative to the nearest scroller or the viewport. An element that only touches the edge counts as visible, with ratio 0; a margin such as \"0px -1px\" excludes it. The optional final IntersectionObserverEntry has isIntersecting (bool) and intersectionRatio (number). `intersect-margin` sets rootMargin with one to four literal px or % lengths and defaults to 0px. For paging without per-row visibility, put `reachend=` on a `list virtualized=true` with one direct keyed `for`. Use `scroll=` for offsets.",
        ),
        "-exact-accessibility-activation-point" => Some(
            "Where a double tap and hold of VoiceOver on iOS starts in this element, in the form of `transform-origin`: `-exact-accessibility-activation-point=\"80% 50%\"`. Without it, the touch starts in the middle.",
        ),
        "-exact-accessibility-value" => Some(
            "The current value of a button for screen readers on iOS, macOS and Android. Use `button value aria-label=\"Edit reading for 生\" -exact-accessibility-value=value press=edit`. An empty string clears the value.",
        ),
        "-exact-accessibility-action" => Some(
            "Designate one visible button with a press action. Use `page-next` or `magic-tap` on iOS, or `escape` on iOS and macOS.",
        ),
        "-exact-rotor" => Some(
            "On iOS and macOS, offer a named subset of a list in row order. The list can use `virtualized=true`. Write `-exact-rotor=Rotor(name=\"Missed answers\", keys=missedIds)` with a list of stable string keys.",
        ),
        "-exact-input-labels" => Some(
            "The names that Voice Control takes for a button on iOS and macOS, in order: `-exact-input-labels=[\"Play pronunciation\", \"Listen\"]`. The first one is shown. VoiceOver keeps the button's own name, and an empty list gives that name back to Voice Control.",
        ),
        "-exact-accessibility-default-focus" => Some(
            "Where VoiceOver starts when a window opens on iOS or macOS. The first marked element in the window's opening scene is suggested once. Keyboard focus stays where it is.",
        ),
        "speak-as" => Some(
            "How a screen reader reads a `text`, or a `text` inside one: \"spell-out\" letter by letter, \"literal-punctuation\" with the names of the punctuation, \"normal\" as usual. The shown and the copied words stay the same. iOS and macOS support it. The web writes the CSS property, which few browsers follow yet. Android, Linux and Windows refuse it.",
        ),
        "aria-details" => Some(
            "The `id` of a `dl` in the same component, or several, whose terms and descriptions VoiceOver offers on this element under More Content on iOS and macOS. On a box with `role=\"group\" a11y-merge=true` the list can stand inside the box and stays out of its name. In a browser the attribute points at the list. Android, Linux and Windows refuse it.",
        ),
        "list" => Some(
            "The id of a `datalist` in the same component, whose `option`s are suggestions for an `input`. On an `input type=\"range\"`, the web, Linux and Windows mark each suggestion along the track. A mark changes no value: `min`, `max` and `step` decide what the slider can hold. A suggestion with `disabled`, outside `min` and `max` or between two steps has no mark. Linux and Windows show no marks while two would be closer than 8 px, and the browser decides for itself. On the web, iOS and macOS, text and search fields offer suggestions while a person types and accept other text too. On iOS and macOS, each row shows the option text with its `title` beneath it. Choosing a row enters its `value`. On iOS a date picker marks each suggested day with a dot. See `-exact-list-only` to limit selection to those days. The browser's picker of a date, time, `datetime-local` or colour field offers them as well. The other targets refuse `list`.",
        ),
        "accept" => Some(
            "Every file picker reads the current value of an expression such as `accept=kinds` each time it opens.",
        ),
        "webkitdirectory" => Some(
            r#"On the web, Linux, iOS and macOS, `input type="file" webkitdirectory=true change=picked` lets a person choose a folder. The action receives every file in it that `accept` takes, and `relativePath` in each `Picked` is its path from that folder. On Android and Windows, use `multiple` to choose the files."#,
        ),
        "-exact-list-only" => Some(
            r#"On iOS, `input type="date" list="days" -exact-list-only=true` lets a person choose only marked days. Each enabled option in the datalist supplies a local `YYYY-MM-DD` within the field's bounds. The default is false."#,
        ),
        "-exact-enabled-min" | "-exact-enabled-max" => Some(
            "The lowest or highest value a person can select on an iOS or macOS slider. The track still spans `min` to `max`.",
        ),
        "-exact-neutral-value" => Some(
            "Where the fill of an `input type=\"range\"` starts on iOS and macOS 26, such as 1 for a playback speed from 0.5 to 2. The fill runs from there to the value, and at the neutral value there is none. The value, its bounds, its step and what VoiceOver reads stay the same. Earlier systems fill from `min`.",
        ),
        "navigationPresentation" => Some(
            r#"On a route, how it opens: `"modal"`, `"fullscreen"` or `"popover"`; without it the route is pushed. On a `select`, `navigationPresentation="push"` opens the options on iOS as a page of the navigation stack the `select` is in, with the chosen one checked. Back closes the list without a `change`. The list is no route: it has no URL. Outside a stack and on the other targets the `select` is the usual pop-up menu."#,
        ),
        "-exact-scroller-style" => Some(
            r#"On macOS, `scroll -exact-scroller-style="overlay"` draws scrollbars over the document. Omit the attribute or use `"system"` to follow the system preference."#,
        ),
        "-exact-scroll-clip-margin" => Some(
            r#"How many pixels, from 0 to 64, a `scroll` shows past its edges, for the shadows of its cards. `scroll overflow-x="scroll" overflow-y="hidden" -exact-scroll-clip-margin=8` shows 8 above and 8 below. Its size, its snap positions and the area that takes touches stay the same, and a box around it that clips still does. iOS, macOS, Android and the web support it. On the web the cards are the scroll's own children, in `display="flex" flex-direction="row"` with `scrollbar-width="none"`. On the other targets leave room inside the scroll, such as `padding-top=8 padding-bottom=8`."#,
        ),
        "navigationBackDisplay" => Some(
            r#"On iOS, "text" on a route or the navigation root shows the title of the control that `navigationBack` names, such as Cancel, in place of the Back chevron. The press stays, and the edge swipe works as it does with the chevron. A route's own value wins over the root's, and "automatic" restores the chevron. A control without a visible title keeps it too."#,
        ),
        "tabPlacement" => Some(
            r#""separate" on the tab with `rel="search"`, on iOS: the tab stands apart from the others, also when its screen has no search field, and a press opens no keyboard. iOS 26 does this by itself and iOS 27 does with this word. Earlier versions have no such look. It holds for as long as the tab bar exists."#,
        ),
        "-exact-bar-axis" => Some(r#"On iOS 27.1 or later, give a header or bottom toolbar button `-exact-bar-axis="horizontal-only"` to hide it when no horizontal bar is available, or `"vertical-preferred"` to favor the side bar. `"automatic"` restores the default."#),
        "-exact-button-role" => Some(
            r#"On a button directly in a `dialog role="alertdialog"`, "cancel" keeps a closing button with `press` as Cancel. Escape and Back run the same action. Leave `cancel` off the dialog.

On a button directly in a route's `header`, "close", "cancel" or "confirm" on iOS and macOS. A button with no title gets the system's: iOS draws its own symbol, macOS shows the word, and both speak it in the app's language. A title replaces what the button shows. An `aria-label` replaces the word and leaves the symbol. "confirm" is prominent on iOS. For Return on a Mac add `-exact-return-presses="default"`. The button's `press` or command still decides what happens. The web, Android, Linux and Windows show an ordinary button with its title, or with its `-exact-fallback-title`, and refuse a role without either."#,
        ),
        "-exact-fallback-title" => Some(
            r#"The title of a button with an `-exact-button-role` on the web, Android, Linux and Windows and in `exact test`, which have no system toolbar buttons. iOS and macOS leave it out and show the system's symbol or word."#,
        ),
        "-exact-severity" => Some(
            r#""critical" on a `dialog role="alertdialog"`. macOS then shows the caution symbol with the app's icon. Keep it for an unexpected loss of data, such as quitting after a save that failed. Deleting what the person chose to delete is no such case. iOS shows the alert as usual."#,
        ),
        "-exact-accepts-first-click" => Some(
            "On macOS, set this to false on a button in the window's content to let the first click activate the window without pressing the button. The default is true. A click in the active window still presses the button.",
        ),
        "app-region" => Some(
            r#""drag" on a box lets a person move the macOS window by the empty space in it, as by the title bar. Controls, selectable text, scroll bars and boxes with a pointer handler inside it keep their own drag. "no-drag" on a box inside takes that box out. In a browser the CSS property works in an installed app that covers its title bar, and has no effect in a tab. iOS and Android ignore it. Linux and Windows refuse it."#,
        ),
        "hidesNavigationBar" => Some(
            r#"Set this to false on an `input type="search"` directly inside a `header` to keep the title, Back and bar buttons visible during search on iOS. A change during a search applies to the next search. Other hosts already keep the bar visible."#,
        ),
        "searchBarPlacement" => Some(
            r#""stacked" on the `input type="search"` of a route's `header`, on iOS. The field gets a row of its own below the title on every width. "automatic" (the default) lets UIKit choose, which puts it beside the title on iPad and in the bottom toolbar on iPhone."#,
        ),
        "searchScopeActivation" => Some(
            r#""text-entry" on the `select` with `toolbarPlacement="search"` in a route's `header`, on iOS. The scopes appear with the first character instead of with the search, and stay until Cancel."#,
        ),
        "wakelock" => Some(
            r#""screen" requests an awake display while the element is mounted and displayed on a visible route. An ancestor with `display: none`, a closed `dialog` or a route a stack keeps under its top hides it; a sheet over its route does not. "none" withdraws the request. Standalone UIKit apps and Android keep the display awake while a foreground window's session holds a request. In standalone AppKit apps, a visible window counts even when another app has focus. Hiding, fully covering or miniaturizing the window withdraws its contribution. Tests read the session request with `expect wakelock held` or `expect wakelock released`. The web refuses this property at target admission (LLP 1172.008.001)."#,
        ),
        "screencapture" => Some(
            r#""none" keeps the window out of screenshots, recordings, casts and the list of recent apps while the element is mounted and displayed on a visible route. `display: none` on the element or an ancestor, a closed `dialog` and a page above it withdraw the request; a sheet over its route does not. To ask only in some state, put the element in an `if`; an empty `column` is enough. Only Android has it so far. The web, iOS, macOS, Linux and Windows refuse it at target admission (LLP 1172.008.001)."#,
        ),
        "screenbrightness" => Some(
            r#"The brightness of the screen while the element is mounted and displayed on a visible route, for a barcode, a ticket or a reading lamp. 0 is the dimmest and 1 the brightest. The brightest displayed request wins. The screen returns to the person's own setting when the last such element leaves or the person leaves the app. On iOS, a brightness the person chooses meanwhile stays. To ask only in some state, put the element in an `if`; an empty `column` is enough. Android and standalone iOS apps have it. The web, macOS, Linux and Windows refuse it at target admission (LLP 1172.008.001)."#,
        ),
        "orientationlock" => Some(
            r#"A request can narrow the manifest's `orientation`. Contract accepts "portrait", "landscape", their "-primary" and "-secondary" forms, "natural", "any", "current" and "none". A literal outside the manifest's allowed orientations or a lock written inside a dialog or popover fails the bake. Standalone UIKit apps and Android turn the window while a displayed element on a visible route holds a request. A web page asks the browser while it is in full screen, and the browser can decline. AppKit, Linux and Windows refuse this property at target admission (LLP 1172.008.001)."#,
        ),
        _ => None,
    }
}

pub use exact_kernel_style::detents::{detent_out_of_order, detent_word};

include!(concat!(env!("OUT_DIR"), "/vocab.rs"));

/// An attribute consumed before the tag/attribute lookup, with no runtime row of its own.
pub struct CompileAttr {
    /// The spelling on an element.
    pub name: &'static str,
    /// The authored value grammar, with an example.
    pub accepts: &'static str,
    /// Where the attribute applies.
    pub only: &'static str,
    /// Its effect and restrictions beyond the value grammar.
    pub note: &'static str,
}

/// Attributes that affect expansion or the compiler's default sheet.
pub const COMPILE_ATTRS: &[CompileAttr] = &[
    CompileAttr {
        name: "fetch",
        accepts: "an async operation from a local package with its last argument omitted, as in fetch=illustration(book)",
        only: r#"an `iframe` with sandbox="" on macOS"#,
        note: "The reader supplies the image path. Answer with { type: string, body: bytes }.",
    },
    CompileAttr {
        name: crate::menu_rows::INDICATOR,
        accepts: r#""automatic", "visible" or "hidden", optionally chosen by a boolean name or its negation"#,
        only: r#"a native page button opening a role="menu" popover on iOS or macOS"#,
        note: "A visible chevron follows the title and takes the button's symbol slot. Omit the attribute for the platform default.",
    },
    CompileAttr {
        name: crate::dataset::MAXLENGTH_BOUNDARY,
        accepts: r#"the literal "grapheme""#,
        only: "a text input or textarea with `maxlength` on iOS and macOS",
        note: "Cut inserted text at a whole grapheme. The limit still counts UTF-16 units. Without this attribute the cut can fall between Unicode scalars in one grapheme.",
    },
    CompileAttr {
        name: crate::dataset::EDITOR_FIND,
        accepts: "a literal `true` or `false`",
        only: "a `textarea` on macOS",
        note: "Command-F searches the focused text area. Off by default.",
    },
    CompileAttr {
        name: crate::dataset::BLOCK_HANDLES,
        accepts: "a literal `true` or `false`",
        only: r#"a `textarea` with `markup="markdown"` on web, iOS and macOS"#,
        note: "On web and macOS, drag the current block by its handle or open the handle menu to move it up or down. On iOS and macOS, VoiceOver and the menu of the text offer both moves. Off by default.",
    },
    CompileAttr {
        name: crate::dataset::PAN_START,
        accepts: r#""auto", or a side (left, right, top, bottom, inline-start, inline-end) and a positive length in px such as "inline-start 20px"; a literal or a choice between literals"#,
        only: "an element with `pan` and no `gesture` on web, iOS, macOS or Android",
        note: "The pan starts only if the finger or mouse lands inside the element's box, within that distance of that side. A drag that starts elsewhere calls none of its handlers and is left to a `pan` around the element. A pan that has started continues anywhere. With auto, the default, it can start at any point.",
    },
    CompileAttr {
        name: crate::dataset::FRAME_SIZING,
        accepts: r#"a literal "auto" or "content-height""#,
        only: "an `iframe` on web, Android, macOS, Linux, Windows and standalone iOS",
        note: "With content-height, the frame is as tall as its document. Leave height unset and use max-height to set a limit. The default is auto. Except on web and Android, auto also fits a local document when height is unset, and only a local document can set the height. On web the document must permit the embedding origin.",
    },
    CompileAttr {
        name: "class",
        accepts: "a style name, `none`, or a choice such as `class=(cond ? A : other ? B : none)`",
        only: "an element",
        note: "Choose up to 16 arms. Each names a `style` or uses `none` to apply no style. The node's own attributes win within each state layer.",
    },
    CompileAttr {
        name: "gesture",
        accepts: r#"a literal string of clauses separated by `;`, such as `gesture="tap(taps=2)"`: `swipe(...)`, `detents(...)`, `height-drag(...)`, `photo-transform(...)`, `tap(...)`, `long-press(...)`, `pan` and `pinch(...)`, joined by `simultaneous(i, j)`, `exclusive(i, j)`, `sequence(i, j)` or `require-failure(i, j)`"#,
        only: "an element of the view",
        note: "Moves the element under the finger. Handlers on the same element take the release: `swipeleft` and `swiperight`, `detentrelease`, `heightrelease`, `transformrelease`, `dblclick` for `tap(taps=2)`, `longpress`, and `pinch` and `pinchrelease` for `pinch(...)`. iOS needs a standalone build, Linux takes a few literal shapes, and macOS runs only `swipe(...)`. More: https://exact.expo.dev/docs/learn/motion#gestures",
    },
    CompileAttr {
        name: "label",
        accepts: "a string, a literal or a value that changes",
        only: "`optgroup`",
        note: "The heading over the group's options in the menu. An `optgroup` needs it. To name any other element, write `aria-label`.",
    },
    CompileAttr {
        name: "open",
        accepts: "true or false",
        only: "`details`",
        note: "Whether the content shows. Write `toggle` with it. The action takes a `ToggleEvent` and sets the state that `open` reads.",
    },
    CompileAttr {
        name: contract_syntax::anatomy::PART,
        accepts: "a non-empty string literal: `part=\"surface\"`",
        only: "an element of the component's own view",
        note: "Names a part declared in the component's `parts` section, with one node per part. The part's groups constrain the rows its classes bring; native controls take the control group alone. No part attribute reaches the runtime plan.",
    },
    CompileAttr {
        name: crate::grouped::CARD_INSET,
        accepts: "a nonnegative number literal such as `cardInset=8`",
        only: "a list with `listStyle=\"inset-grouped\"` or `listStyle=\"grouped\"`",
        note: "Sets both side margins of inset-grouped cards. Omit it for automatic margins or use zero to put the cards at the list's content edges. The grouped style keeps its platform margins.",
    },
    CompileAttr {
        name: crate::row_look::ROW_LOOK,
        accepts: "`-exact-row-look=\"platform\"`, or `\"count\"` on the `text` that `Count` of `exact:content` draws",
        only: "an element; takes effect when it is a grouped list's row",
        note: "Yields background, border, padding and box-shadow rows to the grouped list's platform row. Elsewhere the element keeps its own look.",
    },
    CompileAttr {
        name: "selected",
        accepts: "true or false",
        only: "an `option` of `select multiple` on the web or in iOS search",
        note: "Whether the option is chosen. The select's `change` hands its action the values of all chosen options as a `string[]`, in the order they are written, and the state it sets decides what stays chosen.",
    },
];

/// An attribute consumed before the ordinary lookup, if this name is one.
pub fn compile_attr(name: &str) -> Option<&'static CompileAttr> {
    COMPILE_ATTRS.iter().find(|a| a.name == name)
}

/// Attributes restricted by tag or collection shape; the `head` fields
/// are [`tags::HEAD_FIELDS`].
pub const CONTEXTUAL: &[(&str, &str)] = &[
    ("keyboardgeometrychange", "the root `main`"),
    ("datetime", "`time`"),
    ("format", "`time` or a `progress` with `start` and `end`"),
    ("start", "`progress` with `end`"),
    ("end", "`progress` with `start`"),
    ("sandbox", "`iframe`"),
    ("src", "`iframe`, `video`, `audio` or `source`"),
    ("load", "`iframe`, `image` or a native module"),
    ("message", "`iframe`, `canvas` or a native module"),
    ("document", "`scroll`"),
    // @ref LLP 1115.000 D5.5 — `nodes.rs` refuses it elsewhere.
    (
        "historyswipe",
        "the navigation root (the first root, with `navigationKey`); a `HistorySwipeEvent` for each step of the history swipe macOS tracks, nothing on other hosts",
    ),
    (
        "reachstart",
        "`list virtualized=true` with one direct `for`",
    ),
    ("reachend", "`list virtualized=true` with one direct `for`"),
    ("-exact-detent-change", "the keyed root of a sheet route"),
    ("truncationchange", "`text` or `p`"),
    ("scrollsnapchange", "a `scroll` or `list` with `scroll-snap-type`"),
    ("text-transform", "any tag but `input` and `textarea`"),
    (
        "selectionchange",
        "`text`, plain text `input`, `textarea` or a web `column` with `data-markdown-source`",
    ),
    ("beforeinput", "plain text `input` or `textarea`"),
    ("compositionstart", "plain text `input` or `textarea`"),
    ("compositionend", "plain text `input` or `textarea`"),
    ("name", "`input type=\"radio\"` or `iframe`"),
    ("markup", "`text` or `textarea`"),
    (
        "-exact-fallback-title",
        "a `button` with an `-exact-button-role`",
    ),
    ("-exact-max-zoom", "a `scroll` with one child"),
    ("fadeDuration", "`image`"),
    ("-exact-lift-shape", "a draggable link"),
    ("-exact-lift-background", "a draggable link"),
    ("draggable", "`link` with `href` and `dataTransfer`"),
    ("dataTransfer", "`link` with `href` and `draggable`, or a macOS `reorderFor` grip"),
    ("dragstart", "a draggable `link` with `dataTransfer`"),
    ("dragend", "a draggable `link` with `dataTransfer`"),
    (crate::media::VIDEO_POLICY, "`video`"),
    ("alpha", "a color input on iOS or macOS, or a `source` in a `video`"),
    (crate::media::START, "`video` without `controls` or standalone iOS `audio` without `controls`"),
    (crate::media::END, "`video` without `controls` or standalone iOS `audio` without `controls`"),
    // @ref LLP 1098 D1, D2 — the media session's, `media::check_session`.
    ("metadata", "`audio` or `video`"),
    ("seekbackward", "an `audio` or `video` with `metadata=`"),
    ("seekforward", "an `audio` or `video` with `metadata=`"),
    ("seekto", "an `audio` or `video` with `metadata=`"),
    ("previoustrack", "an `audio` or `video` with `metadata=`"),
    ("nexttrack", "an `audio` or `video` with `metadata=`"),
    ("stop", "an `audio` or `video` with `metadata=`"),
    (
        "seekbackwardOffset",
        "an `audio` or `video` with `metadata=`",
    ),
    (
        "seekforwardOffset",
        "an `audio` or `video` with `metadata=`",
    ),
    // @ref LLP 1020.002 D1, D2, D5, D6, D7, D9, §9 — a browser shell's (`frames.rs`).
    // @ref LLP 1153 D7 — a table cell's (`tables::check`).
    ("colspan", "`th` or `td`, a whole number from 1 to 1000"),
    ("rowspan", "`th` or `td`, a whole number from 0 (the rest of its row group) to 65534"),
    ("scope", "`th`: \"col\" or \"row\""),
    ("partition", "`iframe`"),
    ("messageOrigins", "`iframe`"),
    ("zoom", "`iframe`"),
    ("currententrychange", "`iframe`"),
    ("navigatesuccess", "`iframe`"),
    ("navigateerror", "`iframe`"),
    ("newwindow", "`iframe`"),
    ("download", "`iframe`"),
    ("capture", "`iframe`"),
    ("userpromptopened", "`iframe`"),
    ("apple.allowsBackForwardNavigationGestures", "`iframe`"),
    ("apple.allowsMagnification", "`iframe`"),
    ("apple.inactiveSchedulingPolicy", "`iframe`"),
];

/// The compiler and target emitters share the collection-edge refusal.
pub fn collection_edge_refusal(event: &str) -> String {
    format!("`{event}` belongs to a virtualized list. Write `list virtualized=true` with one direct keyed `for`. Only a non-empty collection reports edges. A plain list lays out all its children and has no collection window. For a plain feed or masonry on the web, macOS or Linux, place an `intersect=` marker after the columns as in `contract vocab responsive-columns`.\nview intersect=loadMore intersect-margin=\"0px 0px 800px 0px\"\n  height=1")
}

/// What `transform` is on a box (LLP 1055.000 D5), printed by `contract
/// vocab` and, with a clause naming the value's own fault, as the refusal.
pub const BOX_TRANSFORM_REFUSAL: &str = "`transform` on a box is `none` or CSS's list of at most 8 2D functions, applied after the box's `translate`, `rotate` and `scale`: `translate`, `translateX`, `translateY`, `scale`, `scaleX`, `scaleY`, `rotate`, `skew`, `skewX`, `skewY` and `matrix`, in any order, as a literal or a choice between literals. Lengths take `px`, angles `deg`, `rad`, `grad` or `turn`, and commas separate arguments. A list of `translate`, `rotate` and `scale`, each at most once and in that order, is those properties (`transform=\"translate(0px, 25px)\"` is `translate=\"0px 25px\"`) and draws on every host. In `keyframes` it plays as those properties where nothing else transforms the box. The web, iOS, macOS, Android canvas boxes and Linux draw other lists at rest, in `keyframes` and in transitions";

/// Shared by the tag and attribute lookups (LLP 1115.000 D15).
macro_rules! button_default {
    () => {
        "An unstyled button shows plain tinted text on iOS and a push button on macOS. The web ignores `buttonStyle` and uses the browser's default appearance. For a custom button, omit `buttonStyle` and set the background, border or corner radius directly. See `contract vocab web-look`."
    };
}

/// Printed under `contract vocab buttonStyle`.
pub const BUTTON_DEFAULT_NOTE: &str = button_default!();

/// What a tag means beyond its node, where the hosts make more of it than
/// the web: `contract vocab <tag>` prints it under the tag.
pub const TAG_NOTES: &[(&str, &str)] = &[
    ("template", r##"In a standalone iOS or macOS app, `template id="report" width=360 scale=2:` lays out a report offscreen. Use `share(files=["#report"])` or `preview="#report"`. Width is in points and scale is 1 (default), 2 or 3. Style the children."##),
    ("source", "In a `video` or `audio` without a `src`, one of its files: `source \"assets/clip.webm\" type=\"video/webm; codecs=vp9\"`. The browser plays the first that it can, by `type`, and an app the first that its system plays: iOS and macOS no WebM or Ogg file, Android an MPEG-4 file. `alpha=\"stacked\"` marks a file whose lower half is the mask of its upper half. Android takes that file first, and no other host takes it. Linux and Windows take no `source`."),
    ("optgroup", "In a `select`, options under a heading in the menu: `optgroup label=\"Installed\":` and its `option`s. `label` is required, and `disabled` disables them all."),
    ("datalist", "The suggestions of an `input`, which names it: `datalist id=\"goals\":` and its `option`s, then `input type=\"range\" list=\"goals\"`. It shows nothing itself. See `contract vocab list`."),
    ("option", "One choice of a `select`, or one suggestion of a `datalist`: `option \"Team\" value=\"team\"`. It can hold two `text`s, its title and the line under it in the menu, and then needs a `value`."),
    ("text", "A `text` can hold others, each with its own style, `href` or `press`: `contract vocab rich-text`."),
    (
        "iframe",
        "Publish a web preview with an absolute HTTPS or loopback HTTP src, a title and a literal sandbox. Set web_previews.origin in app.json for a bound URL or allow-same-origin. A data:text/html src is a local document. It needs sandbox=\"\", and origin \"data:\" for a bound src. With allow-scripts and allow-same-origin, the preview receives an exact-preview-connect message and replies through its transferred port. A partition needs a native browser host.",
    ),
    ("time", "HTML time: `datetime` is an instant in epoch milliseconds from a source's numeric field, e.g. `datetime=event.at`. Parse date strings in the data module. For the current instant, use `datetime=(wall.epochAtZero + performanceNow())`, where `wall` is an `exactTime()` resource (see `contract vocab date`). `format` is a literal named presentation: relative, timer, countdown, date-short, date-medium (default), date-long, date-full, time-short or time-medium. The platform formats it in the viewer locale and time zone. Relative time advances on minute boundaries; timer and countdown advance each second on the runner clock, with no app task. Under an hour, iOS and macOS show `countdown` as `1:15` and `timer` as `01:15`. A timer counts away from either side of its instant; countdown stops at zero. On snapshots, timer uses `Text(date, style: .timer)`, countdown uses `Text(timerInterval: entryDate...instant, countsDown: true)` to stop at zero, and calendar formats draw the kernel’s formatted string without ticking. Children are fallback content when the host cannot format the instant. A standalone live time reserves its box at its font: two localized units for relative time, one extra hour digit for timer, and the first displayed shape for countdown. An inline time among other runs in a text reflows as on the web. Ticking formats use tabular digits by default."),
    ("head", "The document's metadata; it draws nothing. `title` is the whole document title (the app's name is not added to it), `description` the description meta, `image` the share image (og:image), `canonical` the canonical URL, `robots` the robots meta. A rendered page writes them as HTML with the OpenGraph and Twitter tags, `canonical` and `image` absolute against the manifest's `app.origin`. `status` is a literal 404, 410 or 503: a rendered page's HTTP status (a location the router sends to its notfound route is 404 unless its head says 410). `edited=true` says the document has unsaved changes. Put a head anywhere in a route's view, under an `if`, its fields bound or templates (head title=`${p.name} | Pokédex`): the innermost head of the shown route wins, field by field, and a covered route's head does not count."),
    ("scroll", "A box whose content scrolls inside its bound: give it one (a `height`, or `flex=1 min-height=0` in a flex column that has one). In a route it is the navigation bar's scroller (`navigationScroll` on the route names another by its `id`). `scroll document` (or `document=(expr)`) makes it the web page's own scroll: the page scrolls, not the box, so the mobile browser's toolbar collapses and `#id` anchors, printing and scroll restoration work. A website's pages each use one; in a stack that keeps its routes mounted (`for e in stack(nav)`), each route keeps its own place in the page's scroll. Natively it scrolls as without `document`. docs/patterns/site/app.contract"),
    ("section", "In a `list`, a group of rows. In a grouped list (`listStyle=\"inset-grouped\"`) a `header` child holding one `text` is the section's title, drawn in the list's header style (one `strong` in its place asks for a prominent heading where the list style has one), and a `footer` child holding one `text` the note under its rows: `section` / `header` / `text \"Results\"`, then its `row`s, then `footer` / `text \"Tap an option to vote.\"`. Put the `text` of a `header` or `footer` under an `if` to show it and its space only while the condition holds. The rows stay mounted. A `header` needs a `text` for every case in a `virtualized` list unless its style is `plain`, or in a `compact` list that starts with a loop or condition. A `header` in a section is never the navigation bar. Its `box-shadow` belongs to the card around its rows, with the platform's corners, excluding its header and footer; a section without a card takes no shadow. Outside a list it is HTML's section. See `contract vocab grouped-form`."),
    ("progress", r#"A `value` and optional `max` (default 1) make a bar. With neither, `progress` shows the platform activity indicator. On iOS, macOS and Android, `progress start=… end=…` fills from 0 to 1 over an interval in Unix milliseconds. Add `format="countdown"` to show the fraction left, from 1 to 0. Both stop at the end and run no app task. Give both endpoints, with `end` after `start`, and omit `value` and `max`. Name the control with `aria-label`. It takes no children."#),
    // @ref LLP 1153 D7
    ("table", "HTML table: a `table` holds an optional `caption`, then `thead`, `tbody` and `tfoot` row groups or `tr`s directly (each run of which is a `tbody` of its own, as HTML's parser makes it); a `tr` holds `th` (a header cell, bold and centred; `scope=\"col\"` or `\"row\"`, and `aria-sort` on a sortable column's) and `td` cells, each with `colspan` and `rowspan` (`rowspan=0` is the rest of its row group). Rows and cells may come from a `for`. On the web these are the elements themselves, laid out by the browser's table algorithm. On iOS, macOS, Linux and Android the kernel places the cells as HTML's table algorithm does and shares width among its columns and height among its rows as the browser does (LLP 1186.000 S12): from the cells' contents, `width`, `min-width`, `max-width` and `height`. As in the browser, `min-height` and `max-height` do nothing on a cell, row or row group. macOS, Android, Linux and Windows expose the table, its rows and its cells by their roles, and Android also gives their number and places; iOS announces the table as a data table, its rows and cells with no role of their own."),
    ("dl", "HTML description list: groups of one or more `dt` (the terms) then one or more `dd` (their descriptions). Laid out as HTML's UA sheet lays it out on every host: each a block, a `dd` indented 40px at its start, the list 1em from what is above and below it."),
    (
        "header",
        // @ref LLP 1116.003 D2.2, LLP 1115.000 D5.2, D5.3 —
        // `HeaderShape` in kernel/schema/src/bars.rs.
        "on iOS a route's `header` is its navigation bar when it is the route's first child after any `head` metadata, is shown, and holds exactly one heading (`text role=\"heading\"`), whatever the stack's other routes have. The heading is the title, large at `aria-level=1`, else inline; buttons that press, open a popover, show a dialog (`commandfor` with `command=\"show-modal\"`, pressing nothing else) or say `disabled=true` (dimmed, as UIKit's), and `link`s (dimmed when `disabled=true` or `href` is empty), are the bar's items, leading before the heading and trailing after it (on iOS 26 and later neighbours share one glass capsule; `buttonStyle=\"glass\"` gives an item its own); the first text after the heading is the subtitle; a readout (`role=\"status\"`, which nothing presses: a dot and a monospaced \"Clock\" beside the title) is an item placed as a button is, its custom view drawn as written (its fonts, colours and dot) and read by VoiceOver as static text; one `input type=\"search\"` is the bar's search field and one `role=\"tablist\"` its segmented title; the root's `navigationBack` control is the system Back button. A single-choice `select` is a pop-up on the same side as a button in its place. It shows the chosen text without an image. A select with `optgroup` keeps the header in the page. The rest of the header is hidden (warning `lower-header-unplaced`). A header with no heading is the bar with no title when the bar places all of it (buttons, links, selects, readouts, a search field, a tablist, and plain boxes around or between them): its buttons, links and selects trail, and the root's `navigationBack` control leads. A header with no heading that holds anything else (a text, a picture), or with two headings, is no bar and is drawn in the page as written (warning `lower-header-no-bar`), and so is one a box down from the route, such as a screen component's root `column` holding it inside the route column that uses it: put `navigationKey` on that root (warning `lower-header-nested`). A heading at the top of an app stays in the page on iOS unless the app declares `routes` and has a navigation root holding a separately keyed screen whose first child is the header. To keep the page layout, set `appearance=\"none\"` on the header (warning `lower-header-routeless`). A pushed route with no bar of its own (no header, or one that is no bar) still gets a bar holding the system Back button alone, with no title; a stack's first route with none has no bar. A route that draws its own chrome says `navigationBar=\"none\"`: no bar, and the edge swipe still goes back. A route whose scroller starts with a full-bleed picture says `navigationBar=\"transparent\"`: the bar as before, drawn clear at the top of the scroller, whose content starts under it as under a fixed transparent header on the web, with the bar's material coming as the content scrolls; without either, a `navigationBack` control drawn in a pushed route's page is a second Back under the bar's (warning `lower-back-twice`). On the Mac the same header is the window's title bar and toolbar (LLP 1115.002 D2): the window's title is the page's `head title`, or the app's name without one, and only a sheet and the Settings window show the heading there; there is no large title; the first plain text after the heading is the window's subtitle; the buttons and links are toolbar items, one whose popover is a menu a menu item; a `role=\"tablist\"` of text tabs is the centred segments; the search input is the toolbar's search field. The same `select` becomes a pop-up in the toolbar. The rest of that header is hidden there too. Android, Linux, Windows and the web draw the header in the page as an ordinary box and add no Back button: `display=\"flex\" align-items=\"center\"` on it and `flex=1` on the heading, or on a `column` around the heading and its subtitle, put its parts in one row. The web keeps one that stands before a `scroll document` at the top of the window. A header that says `appearance=\"none\"` is drawn as written on every host, which is how to write a site's header. See `contract vocab navigation-stack`.",
    ),
    (
        "button",
        // @ref LLP 1115.000 D15 — the default, then what an author says in its place.
        concat!(
            button_default!(),
            " On iOS, use `buttonStyle=\"filled\"` for the main action, `\"bordered\"` for a secondary action and the default for an inline action. A button can serve as a bar item in a `header`, an action in a `dialog role=\"alertdialog\"` or a cell in a grouped `list`. Use `destructive=true` for an action that deletes or discards."
        ),
    ),
];

/// A tag's note, if it has one ([`TAG_NOTES`]).
pub fn tag_note(name: &str) -> Option<&'static str> {
    TAG_NOTES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, note)| *note)
}

/// A link offer binds these public field names to private kernel columns.
pub const TRANSFER_FIELDS: [(&str, PropId); 8] = [
    ("text", PropId::TransferText),
    ("html", PropId::TransferHtml),
    ("type", PropId::TransferType),
    ("data", PropId::TransferData),
    ("pictures", PropId::TransferPictures),
    ("files", PropId::TransferFiles),
    ("names", PropId::TransferNames),
    ("effectAllowed", PropId::TransferEffect),
];

/// The open set of tags: app modules and declared package views.
pub const MODULE_NOTE: &str = concat!(
    "a hyphenated tag (`map-view`) is a native module, admitted by app.json's `modules` ",
    "or a direct dependency's exact.json `views`; an app module's other attributes are its props; ",
    "a package view accepts only its declared props and events besides standard box attributes ",
    "and the nine common events press, change, hover, focus, blur, keydown, submit, load and message",
);

/// The open set of attributes: `data-*`.
pub const DATA_NOTE: &str = "`data-<word>` is the app's own word on any element, admitted when app.json's `data` declares the word";

fn sorted(names: &[&'static str]) -> Vec<&'static str> {
    let mut names = names.to_vec();
    names.sort_unstable();
    names.dedup();
    names
}

/// Tags handled by [`tags::tag`], by name; the parser expands headings before this lookup.
pub fn tags() -> Vec<(&'static str, Tag)> {
    sorted(TAG_CANDIDATES)
        .into_iter()
        .filter_map(|n| tags::tag(n).map(|t| (n, t)))
        .collect()
}

/// Check the content model of the enclosing element before offering a tag.
pub fn child(parent: &str, tag: &str) -> bool {
    if parent == "svg" || crate::svg::is_element(parent) && parent != "foreignObject" {
        return crate::svg::holds(parent, tag);
    }
    !crate::svg::is_element(tag)
        && crate::options::check_nesting(tag, Some(parent), Span::default()).is_ok()
        && (tag != "legend" || parent == "fieldset")
        && (tag != "summary" || parent == "details")
        && (tag == "source") == matches!(parent, "video" | "audio")
        && crate::tables::check(tag, Some(parent), false, &[], &[], Default::default()).is_ok()
}

/// String choices for an editor, restricted to implemented values.
pub fn literal_names(name: &str) -> Vec<&'static str> {
    match tags::attr(name) {
        _ if name == "type" => crate::fields::TYPES.to_vec(),
        Some(AttrTarget::Styles([StyleId::ColorScheme, ..])) => vec!["light", "dark"],
        Some(AttrTarget::Styles([row, ..])) => authored_names(*row),
        _ => Vec::new(),
    }
}

/// Attributes a bare element can take without a particular parent, package or
/// companion declaration. Keep the vocabulary's order and check each offer
/// against a target in the editor suite.
pub fn attributes<'a>(
    tag: &'a str,
    existing: &'a [Attr],
) -> impl Iterator<Item = &'static str> + 'a {
    let ordinary = tags::tag(tag).is_some()
        && child("column", tag)
        && !matches!(
            tag,
            "canvas" | "label" | "remote-surface" | "widget-surface"
        );
    let field = matches!(tag, "input" | "textarea")
        && contract_syntax::input_control(tag, existing).is_none();
    let flex = tags::flex_container(tag, existing).is_some();
    attrs_ref().iter().filter_map(move |(name, target)| {
        if existing.iter().any(|a| a.name == *name) {
            return None;
        }
        let eligible = if tag == "head" {
            tags::HEAD_FIELDS.contains(name)
        } else if tag == "datalist" {
            crate::options::datalist_attr(name)
        } else if tag == "template" {
            matches!(*name, "id" | "width" | "scale")
        } else if !ordinary {
            false
        } else {
            match *name {
                "aria-label" | "aria-description" | "id" | "testId" | "title" | "role" => true,
                "press" | "longpress" => matches!(tag, "button" | "link"),
                "disabled" => field || matches!(tag, "button" | "link" | "select"),
                "href" | "target" | "rel" => tag == "link",
                "alt" | "fadeDuration" => tag == "image",
                "placeholder" if tag == "image" => true,
                "rows" => tag == "textarea",
                "type" => tag == "input",
                "value" if tag == "progress" => true,
                "value" | "placeholder" | "maxlength" | "readonly" | "autofocus" | "input"
                | "change" => field,
                "datetime" => tag == "time",
                "format" => {
                    tag == "time"
                        || tag == "progress"
                            && existing
                                .iter()
                                .any(|a| matches!(a.name.as_str(), "start" | "end"))
                }
                "muted" | "loop" | "controls" | "autoplay" => matches!(tag, "audio" | "video"),
                "text-transform" => !matches!(tag, "input" | "textarea"),
                "appearance" => tag != "list",
                "font"
                | "zoom"
                | "columns"
                | "contain-intrinsic-height"
                | "shape-outside"
                | "wrap-flow"
                | "vertical-align" => false,
                _ if name.starts_with('-')
                    || name.starts_with("stroke")
                    || name.starts_with("fill") =>
                {
                    false
                }
                _ if crate::svg::owners(name).is_some() => false,
                _ if flex && tags::multicol(name) => false,
                "text-box"
                | "text-box-edge"
                | "text-box-trim"
                | "writing-mode"
                | "isolation"
                | "mix-blend-mode"
                | "position-area"
                | "clip-rule"
                | "color-interpolation-filters"
                | "flood-opacity" => false,
                _ => match target {
                    AttrTarget::Styles([row, ..]) => !matches!(
                        row.codec(),
                        StyleCodec::Animations
                            | StyleCodec::AnimationRange
                            | StyleCodec::AnimationTimeline
                            | StyleCodec::TimelineName
                            | StyleCodec::TimelineScope
                            | StyleCodec::ViewTimelineInset
                            | StyleCodec::Paint
                            | StyleCodec::PaintOrder
                            | StyleCodec::Marker
                            | StyleCodec::PositionTryFallbacks
                    ),
                    AttrTarget::Flex | AttrTarget::Shorthand => true,
                    _ => false,
                },
            }
        };
        eligible.then_some(*name)
    })
}

/// Attributes handled by [`tags::attr`]: its scanned arms and the style
/// names (`style_names::STYLE_NAMES`, LLP 1081 D8). Attributes consumed
/// earlier are [`COMPILE_ATTRS`].
pub fn attrs() -> Vec<(&'static str, AttrTarget)> {
    attrs_ref().to_vec()
}

pub(crate) fn attrs_ref() -> &'static [(&'static str, AttrTarget)] {
    static ATTRS: std::sync::OnceLock<Vec<(&'static str, AttrTarget)>> = std::sync::OnceLock::new();
    ATTRS.get_or_init(|| {
        // A part's declaration (`::placeholder color`) is no attribute to write:
        // `contract vocab ::placeholder` describes the block. Nor is lowering's
        // own row for `:active`'s `opacity` (LLP 1121 D8).
        let styles: Vec<&'static str> = crate::style_names::STYLE_NAMES
            .iter()
            .map(|(n, ..)| *n)
            .chain(PropId::WIDGET_ARIA.iter().map(|row| row.name))
            .filter(|n| !n.starts_with("::") && *n != crate::states::PRESS_OPACITY_TO)
            .collect();
        sorted(&[ATTR_CANDIDATES, &styles].concat())
            .into_iter()
            .filter(|n| *n != "alertPart")
            .filter_map(|n| tags::attr(n).map(|t| (n, t)))
            .collect()
    })
}

/// The CSS longhand attribute name for a single style row id, cached from the
/// immutable vocabulary table.
pub(crate) fn style_longhand(id: StyleId) -> Option<&'static str> {
    attrs_ref().iter().find_map(|(name, target)| {
        matches!(target, AttrTarget::Styles(ids) if ids == &[id]).then_some(*name)
    })
}

/// Every old spelling with the name it became.
pub fn renamed() -> Vec<(&'static str, &'static str)> {
    sorted(RENAMED_CANDIDATES)
        .into_iter()
        .filter_map(|n| tags::renamed(n).map(|t| (n, t)))
        .collect()
}

/// Every HTML element Contract spells differently, with what to write.
pub fn html_tags() -> Vec<(&'static str, &'static str)> {
    sorted(HTML_CANDIDATES)
        .into_iter()
        .filter_map(|n| tags::html_tag(n).map(|t| (n, t)))
        .collect()
}

/// The longhand rows a CSS shorthand attribute (`border`, `border-top`, …,
/// `text-decoration`) sets, in the order it lowers them.
pub fn shorthand_rows(name: &str) -> &'static [StyleId] {
    crate::shorthands::rows(name)
}

/// An enum row's keywords an author may write: the schema's, less its
/// `refused` (LLP 1043.000 §3 D1).
pub fn authored_names(row: StyleId) -> Vec<&'static str> {
    let refused = row.refused_enum_names();
    row.enum_names()
        .iter()
        .copied()
        .filter(|n| !refused.contains(n))
        .collect()
}

/// A style row's wire codec, by the schema's spelling (`dimension`,
/// `colorValue`, `enum`).
pub fn codec(row: StyleId) -> String {
    let name = format!("{:?}", row.codec());
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_ascii_lowercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// What a `transition` names (`transition-property`, LLP 1002): `all`,
/// `border-color`, `filter` and `transform` (the web plays them), and each property the
/// engine moves, a path's `d` among them (LLP 1055.000 D15).
pub fn transition_properties() -> Vec<&'static str> {
    use exact_motion::Property;
    let mut names = vec!["all", "border-color", "filter", "transform"];
    names.extend(
        Property::ALL
            .into_iter()
            .chain([Property::D, Property::Visibility])
            .filter(|p| *p != Property::ShadowColor)
            .map(|p| p.name()),
    );
    names
}

/// What a native host does with a style row other than draw it as written
/// (LLP 1159.000 D2): the schema's `hosts` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleHost {
    /// `ios`, `macos`, `linux`, `windows` or `android`.
    pub host: &'static str,
    /// `box` (an element outside an `svg`) or `svg` where the entry is
    /// limited to one.
    pub on: Option<&'static str>,
    /// Not drawn at all, the node as if the row were unset; else drawn
    /// differently, as `why` says.
    pub none: bool,
    /// The sentence an author reads.
    pub why: &'static str,
}

/// A style row's entries in the `hosts` column, in the schema's order. None
/// means no gap is recorded, which is not a measurement.
pub fn style_hosts(row: StyleId) -> Vec<StyleHost> {
    STYLE_HOSTS
        .iter()
        .filter(|(field, ..)| *field == row.name())
        .map(|&(_, host, on, none, why)| StyleHost {
            host,
            on: (!on.is_empty()).then_some(on),
            none,
            why,
        })
        .collect()
}

/// A style row's default as the schema writes it, if it declares one; a
/// colour's zero is `transparent`.
pub fn default(row: StyleId) -> Option<&'static str> {
    let default = STYLE_DEFAULTS
        .iter()
        .find(|(field, _)| *field == row.name())
        .map(|(_, default)| *default)?;
    // An unset pressed colour paints nothing over the node's own (LLP 1061 D7).
    if matches!(row, StyleId::PressBackgroundColor | StyleId::PressColor) {
        return Some("none (the node's own)");
    }
    // Wire `auto` is authored `none` (CSS Sizing 4 `contain-intrinsic-height`), and so is
    // the limit of 100 that shrinks no text.
    if matches!(row, StyleId::ContainIntrinsicHeight | StyleId::Fit) {
        return Some("none");
    }
    let colour = matches!(row.codec(), StyleCodec::ColorValue);
    Some(if colour && default == "0" {
        "transparent"
    } else {
        default
    })
}

/// Whether a style row takes a colour role by name (`-exact-label`, `Canvas`): the colour codecs that read one.
pub fn takes_roles(row: StyleId) -> bool {
    matches!(
        row.codec(),
        StyleCodec::ColorValue | StyleCodec::KeywordColor
    )
}

/// The colour roles the schema's table gives, as written: Exact's (`-exact-<name>`, listed by `<name>`), then CSS's
/// system colours (by their names). `contract vocab background-color` lists them (LLP 1116.009 D6: tip-splitter guessed one).
pub fn color_roles() -> (Vec<&'static str>, Vec<&'static str>) {
    let names = |css: bool| {
        exact_kernel_style::generated::COLOR_ROLES
            .iter()
            .filter(|r| exact_kernel_style::style::roles::is_css_system(r) == css)
            .map(|r| r.name)
            .collect()
    };
    (names(false), names(true))
}

/// Whether `name` is in one of the open sets: a `data-*` attribute or a
/// native module's tag. A built-in name is not (`align-items` is hyphenated).
pub fn open_set(name: &str) -> Option<&'static str> {
    if name.starts_with("data-") {
        Some(DATA_NOTE)
    } else if crate::native::is_module_tag(name)
        && crate::lint::fragmentation(name).is_none()
        // An `aria-*` name is an attribute ARIA has or does not, never a module.
        && !name.starts_with("aria-")
    {
        Some(MODULE_NOTE)
    } else {
        None
    }
}

/// What the compiler says of a name that is neither a tag nor an attribute:
/// its own hints for an unknown tag and an unknown attribute (a renamed
/// spelling, an HTML element's Contract name, "did you mean").
pub fn refusal(name: &str) -> String {
    let span = Span::default();
    let tag = crate::lint::unknown_tag(name, span).message;
    let attr = Attr {
        name: name.into(),
        value: Expr::Bool(true, span),
        span,
        written: true,
    };
    let attr = crate::lint::unknown_attr("view", &attr).message;
    let mut hints: Vec<&str> = Vec::new();
    for (message, prefix) in [
        (&tag, format!("unknown tag `{name}`")),
        (&attr, format!("`view` has no attribute `{name}`")),
    ] {
        let hint = message.strip_prefix(&prefix).unwrap_or(message);
        if !hint.is_empty() && !hints.contains(&hint) {
            hints.push(hint);
        }
    }
    format!("`{name}` is not a tag or an attribute{}", hints.concat())
}

#[cfg(test)]
#[path = "vocab_tests.rs"]
mod tests;
