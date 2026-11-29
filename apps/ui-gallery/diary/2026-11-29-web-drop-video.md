surfaces: web (Chromium; iOS Safari on the iPhone Duo simulator)
agent: Claude (Opus 5.5)
task: On the web, a card dragged into the page's own drop box brought no picture, and the Canvas & video section had no videos.

### Rough

A card's files leave a web page as their links: a page cannot read a file's bytes inside `dragstart`, so the drag carries each shipped file's URL. Dropped back into the same page, the box got the link alone, where the iOS app shows the photo. The videos were the gallery's own choice: `nativeFeatures` answered no video for every web page, though the browser plays them.

### Lean in

The web host now knows the drag the page began, and a drop of it in that page fetches the drag's shipped files from the page's origin and delivers them as dropped files (`host/web/page-drag.js`, LLP 1094.001 D3), so the box shows the photo, its name and size, as on iOS. The gallery shows its videos and the range bar on the web; Safari plays the HEVC clips (PQ, HLG, P3 SDR) and Chrome only the SDR one, which the section says.

### Needed

- a drop of the page's own drag with its files: provided by the web host (LLP 1094.001 D3)
- video on the web: provided (the web's `video`), turned on in the gallery

### Checkpoints

- web build: rough (a new host file needs its place in `host/web-js/glue.mjs`'s lists, or the build fails with only "Build failed with 2 errors")
- seeing the drop: smooth (Playwright's mouse drag of the JPEG card onto the box in Chromium, before and after)
- the split on the iPhone Duo: smooth, nothing to change (Safari's Viewport Segments API and Device Posture API flags on, at a book fold the list and the detail meet at the hinge; without them Safari reports no hinge)
