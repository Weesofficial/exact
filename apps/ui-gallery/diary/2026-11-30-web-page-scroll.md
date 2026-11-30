surfaces: web (Chromium; iOS Safari on an iPhone Duo)
agent: Claude (Opus 5.5)
task: On the web, the scroll bar sat inside the buttons Safari puts beside a closed iPhone Duo, and HDR pictures showed in standard range.

### Rough

Every route scrolled inside its own box, so Safari drew that box's scroll bar inside its side buttons, where the page's own scroll bar runs at the window's edge. The same box kept the HDR pictures standard: on the Duo a picture glowed in a plain page and in an isolated or clipped box, but not inside an `overflow-y: scroll` box, which is how the gallery nested them. Neither showed in Chromium, and the gallery had no way to ask for the page's scroller short of rebuilding its routes around `scroll document`.

### Lean in

The web host now scrolls the page with a route's own scroller where the window shows that route alone and the route is its bar, boxes above the scroller and the scroller (LLP 1048.003 D4). The bar and the Images section's range bar stay under the window's top as the pictures scroll beneath them, and a push, Back, a resize into a split and back keep each route's place. Nothing in the gallery changed.

### Needed

- the page's scroller for a route that fills the window: provided by the web host (LLP 1048.003 D4)
- the same for a split's detail column on an open Duo: not yet (`QUEUE.md`)

### Checkpoints

- finding why HDR pictures looked standard: rough (a probe page with each nesting the gallery uses, read on the phone, since no simulator shows HDR)
- checking the page's scroller: smooth (Chromium at a phone's size: the scroller marked, the bar at the top after a scroll, each route's offset across a push and Back)
- serving a build locally: rough (another session's server held the port the dev server printed as free on 127.0.0.1; check the port with `lsof` first)
