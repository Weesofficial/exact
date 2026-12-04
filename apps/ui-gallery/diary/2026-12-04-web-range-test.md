surfaces: web (Chromium)
agent: Claude (Fable 5.2)
task: The gallery's web test of where the range control shows failed on main.

### Rough

`text.test.contract`'s web test expected no range control over Canvas & video. The gallery has shown one there since
it began to play its videos on the web (`2026-11-29-web-drop-video.md`); that change ran the drag tests and not this
file, so the test failed on every machine from then on. It was reported four days later as one machine's failure and
put down to that display's dynamic range, which took a while to rule out: `matchMedia('(dynamic-range: high)')` is
false in headless Chromium on both machines, and nothing in the gallery reads it. The rule is in `gallery.contract`:
on the web the control shows over HDR images and, where the host plays video, over Canvas & video.

What would have helped: running `text.test.contract` with the change that moved the control, since it is the one test
that names it.

### Lean in

The failure named the view and the line (`line 227: expected testId "range-media" absent, it was present`), which
led straight to the condition that shows it.

### Needed

- none

### Checkpoints

- web build: smooth (`bun host/web/build.mjs ui-gallery`)
- driving the app (`bun scripts/agent.mjs web --app ui-gallery --test apps/ui-gallery/text.test.contract`): smooth.
  The web test now chooses a limit over Canvas & video and finds it kept over HDR images.
