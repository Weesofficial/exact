# Scroll render bench

Counts what an app hands the render server as it scrolls text, pictures, colours and effects, on an iOS simulator,
against a UIKit twin of each screen (LLP 1144 D6, D7). The counts come from the scroll-feel recorder's render
inventories (`host/apple/feel/render.m`; `host/apple/feel/README.md`, "Render inventories"). They are structure, not
time: how long the render server takes is a phone's to measure (LLP 1144 D8).

```sh
bun bench/scroll-render/run.mjs run [--cases a,b | --hourly] [--apps exact,uikit] [--sim <udid>] [--check] [--walk]
bun bench/scroll-render/run.mjs admit [--cases a,b | --hourly] [--launches 10]
bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]
bun bench/scroll-render/run.mjs images [--sim <udid>] [--bundle <Duo Lab.app>]
```

Without `--sim` the bench makes a simulator on the pinned device and runtime (`PINNED`: an iPhone Duo on iOS 27.1),
named after its process, and deletes it after. Before making one, it deletes any simulator left by a bench whose
process has ended. It builds the Exact app from this checkout (`host/apple/build.mjs --ios`) and the UIKit twin
from `uikit/App.swift` with `swiftc`, installs both, and writes everything to a directory under
`target/scroll-render/`, which it prints: each launch's recorder trace, `report.json`, and the controls' captures.

## The two apps

`app.contract` (Exact) and `uikit/App.swift` (UIKit) build the same screens from one fixture: `fixture/rows.json`,
the text, and the pictures `fixture/pictures.swift` makes into `assets/pictures/` when they are missing or older
than it, the same bytes on every run. The UIKit twin is built as a hand-built app would be: a plain `scroll` is a
`UIScrollView` of views, a virtualized list a `UICollectionView` list whose cells are reused by kind of row, an
inset-grouped list one that spans the window with its rows in the cells' layout margins, a material a
`UIVisualEffectView`, a text shadow an `NSShadow`, and each picture is loaded once and shared by the rows that show
it. Its other screens lie within the safe area's sides, as Exact's root does. A twin may build fewer layers; that
difference is what the bench exists to show. Each launch gets its case from the bench: Exact reads
`app:/data/case.json`, which the bench writes into its container, and the twin reads `SCROLL_RENDER_CASE` from its
environment. The twins compare the same screen only where they lay it out alike, so a run fails where a row's text at
the top of a case has another x or width in one app than in the other. Heights are not compared: Exact sets a wrapped
paragraph's lines closer together than UIKit does, and its inset-grouped rows stand 15 pt further from their cells'
top and bottom (QUEUE.md), which are Exact's differences to show, not the twin's to copy.

## The cases

`cases.mjs` lists them. Text is labels and wrapped paragraphs in the system font, mixed weights and sizes, emoji, CJK
and Arabic, shadows and tabular numerals, in sRGB, in an sRGB colour written in Display P3, in Display P3 outside sRGB
and above SDR white (`rec2100-pq`, LLP 1100), in one ink and in runs of three; also clamped and masked. Pictures are
small and large bitmaps shown smaller, and rounded with `object-fit: cover`, from sRGB, Display P3, deep (16-bit)
SDR, gain-map HDR, PQ and HLG sources. Colours are solid swatches and linear and conic gradients in the text's
spaces. Effects are box shadows, rounded cards with shadows, hairline borders, materials and group opacity. The mixed
screen scrolls text and pictures under a material, and the changing screen replaces every row's text and picture at
each of `REPLACE_AT`'s distances of travel, for churn, at most one replacement a scroll event so each is made however
fast the screen moves; only its scroller has a `scroll` handler, since Exact sends a handler every moving frame's
offset. Only the dimensions that interact are crossed: the containers in sRGB, the colour spaces in a plain `scroll`,
and dark appearance, which changes the system's backgrounds, label colours and materials, with one case each of the
text, pictures, colours, effects and mixed screens (`…-dark`). The bench sets the simulator's appearance before each
launch and restores a `--sim` simulator's after; a launch whose app shows the other appearance is one it could not
measure. `--hourly` is the lane's small set (`HOURLY`).

## What a run holds

For each case and app, two launches outside the agent, so no frame sampler runs (LLP 1079 D3):

- **At rest** (`FEEL_RENDER=rest`): the screen's scroller is moved to five offsets, the top, three inside and the
  end, in that order, once to warm and once to measure; the warming pass's settled inventories are kept apart as the
  first reveal. A list whose content's size changed during the warming pass, as one that sizes its rows only as they
  show does, is first stepped through its whole range a viewport at a time until one pass sees one size, and the
  offsets are taken from that size (LLP 1144 D7). Each inventory is read once its screen settles: no picture load or
  text raster pending that the app reports (Exact's development build reports its count, `PendingWorkIOS.swift`, and
  a run fails where it does not; each inventory records the most it saw, `pendingSeen`; the twin loads and lays out
  synchronously), and two reads in a row equal, 100 ms apart, with the main run loop woken only for the second. An
  offset that does not settle in 5 s, that the scroller does not reach, or, for the last, that is not the content's
  end, is one the bench could not measure.
- **Over a gesture** (`FEEL_RENDER=churn`): once the app has settled, one fling from the top, up the screen at 4,000
  pt/s, through the touch runner, while the recorder counts every `-[CALayer setContents:]` until the app settles
  again. It qualifies when the scroller travels at least `MIN_FLING_TRAVEL`, decelerates and comes to rest short of
  the content's end (a fling that bounces back from the end travelled the content's length, not its own), and on the
  changing screen when the app made every replacement and the screen at rest qualifies as its rows at the last
  version. One that does not is launched and flung once more, and the report keeps both attempts.

A case whose launch, request or touch fails is reported unmeasured with the error, and the run goes on.

## Qualifying a case

A screen qualifies at an offset when, read through the touch runner's accessibility tree, uncut, its case's rows show
there as one run with none missing, reaching both edges of the port unless the run holds the case's first or last
row; no text shows in the scroller that no row of the case has (a placeholder, a stale or a cut row); as many layers
draw text as rows show it, since an accessibility label shows where nothing is drawn; and each row with a picture
shows it beside its caption, at its size and as its intended rendition, read from the layer's own image: sRGB and
Display P3 sources at 8 bits in their spaces, deep ones at 16 bits in Display P3, and HDR sources (gain map, PQ, HLG)
in SDR, since the pinned simulator's display has no headroom above SDR white: a picture with none, or one tagged above
SDR white on a layer of standard dynamic range, which Core Animation renders in SDR (`CALayer.h`). On the pinned
simulator Exact converts PQ and HLG sources to Display P3 at 16 bits and shows a gain map's SDR picture, and UIKit
keeps PQ and HLG pictures tagged at a headroom of 4.93 on layers of standard range. On the text screens the rows at
the top also show their inks, read from the window's snapshot (`{"op":"inks"}`; emoji rows aside, whose glyphs have
colours of their own): each ink of a case of runs, one in a single-ink case and no pixel of the others' hues. Where
the capture path reads the case's space an ink must show as itself within 0.02; elsewhere its hue must, which tells
coloured text from black, and the inks are reported unverified. A case unqualified at any offset is reported, not
compared. The changing screen has no at-rest run: its rows change as it scrolls.

## Colours

The capture path is the recorder's render of the window as it shows (`drawViewHierarchyInRect:afterScreenUpdates:`)
into an extended-range context, read in extended linear sRGB (`{"op":"capture"}`), and the controls screen qualifies
it: four patches of 100 by 100 points. On the pinned simulator it reads the in-sRGB controls (red and white) exactly,
and keeps neither Display P3's red outside sRGB nor a white at twice SDR white: it reads them as sRGB red and 1.0. So
the colour screens' solid swatches are checked against their inks within the path's tolerance (0.01 in linear light)
in sRGB, and a colour screen must show one whole. In Display P3 and HDR their output is unverified, and each swatch
qualifies by the colour its own layer paints (`painted`): one in a Display P3 space, or one tagged above SDR white.
The controls run before any colour or text case, and a run whose controls do not show, whole, fails. A phone's
capture of the same controls decides the rest (D8).

## Calibration

The calibration screen lays one box of 100 by 50 points and one picture of 96 by 96 sRGB pixels, shown at 32 by 32,
over its base screen, and either case runs the other. At the top, the UIKit twin's inventory must show exactly two more
layers, their rectangles' pixels and that picture; Exact's must show the picture and at least those pixels, and its
layers for the two are its own structure, which the run reports.

## Baselines

`baseline.json` holds what ten qualified launches of one build agree on, for each case it has, and `admit` writes it
(LLP 1144 D7, "What is held"; the rules are `baseline.mjs`'s). It builds both apps from this checkout, then makes two
simulators on the pinned device and runtime in turn, checks each one's instrument with the calibration screen, the
controls and the walk's cost, and launches each case five times on each. A case enters the baseline only where every
launch qualified in both apps and laid its rows out alike in them. Admission replaces the cases it admits and keeps
the rest, and before any launch it refuses a runtime build other than the baseline's unless it admits every case the
baseline holds. `--launches` other than ten writes the baseline it would make into the run's directory, not the
committed file. Admit a case again, and say why, when a change moves one of its held fields.

A field is one count of an inventory at one offset (`fields`): each count and kind, each feature's count and pixels,
each key of the storage and range maps, the pictures grouped by depth, colour space, headroom and their layer's range
(their count, pixels, footprint and largest source scale), the whole picture table as a digest, and the surfaces by
format. The five offsets are held too: offsets that differ mean the content's size changed. A field the ten launches
agree on is held. One they do not agree on keeps the values they showed and is not compared. The first reveal is in
no baseline.

Each fling's churn is kept as its row of `CHURN`. The sets, the distinct sources, the two byte counts and the sources
that cannot be sized carry a tolerance (`tolerance`): the value the ten flings agree on, or else their line in travel,
since a fling's churn follows how far it travelled nearly on a line. A later fling's value is held to its distance
from that line at its own travel, within the range of the ten flings' distances widened by its width on each side and
by at least half a count. A line holds only near the travel it was fitted on: a fling beyond the ten's range of travel,
widened by its width, is not compared. The
travel, updates and phase callbacks are kept and not compared: updates count the display's time on the Mac that ran
them. Only Exact's values are compared with the baseline; `run` prints Exact's over UIKit's for each case.

The baseline records the device, runtime build and scale, and for each case the Mac that admitted it and its fixture's
version, a digest of the fixture, both apps' sources and the case's spec. A run on another runtime build compares
nothing. A changed fixture is named beside any field that moved, and another Mac beside churn that left its tolerance.
`run` compares with the baseline where there is one and prints and keeps what it finds (`comparison.json`); its exit
status says only whether it measured everything, and `--check`'s whether it found what fails the check.

## The check

`run --check` holds a run to the baseline as the hourly lane does (LLP 1144 D7, `--check`), one line a finding, and
fails on the first two kinds:

- `REGRESSION <case>: …`: a held field of Exact's moved, the offsets moved (the content's size changed), a case's
  settled content was wrong in either app (it stopped qualifying), the twins laid an admitted case out differently,
  the calibration screen did not show what it adds, the walk at rest moved a count twice (`walk`), or a churn value
  left its line in travel and, flung once more on the same build and fixture, left it the same way again.
- `UNFINISHED <case>: …`: something kept the bench from reading settled content: an offset that did not settle or was
  not reached, a cut accessibility tree, an app that showed the other appearance, an unreported pending count, a fling
  that did not qualify after its retry or travelled beyond what its churn was admitted for, a capture that reads
  nothing (`controls`, which the check never blames), a launch, request or touch that failed, or a bench that threw
  (`bench`). Before any launch it names a run that launches no Exact app (`bench`), no committed baseline
  (`baseline`), and a simulator on another device or runtime build than the baseline's (`runtime`). No commit is to
  blame for one.
- `REPORTED <case>: …`: a churn value that left its line once and went back on a second fling, with both flings' rows,
  a layout difference in a case not admitted, what the walk added once or the updates it came with, and a case the
  baseline does not hold.

Which kind a problem is follows from what raised it, and content is judged only on a read the bench could read
(`unread`): what a screen shows that its case does not (`qualify`, the colours and inks, the changing screen's
replacements after a fling that qualified) is wrong, and what kept the read is unmeasured (`outcome` in
`baseline.mjs`).

The daily run, the whole matrix with no `--cases` or `--hourly`, also checks the walk's cost (LLP 1144 D6, "Cost"), as
admission does on each simulator and `--walk` asks of any run (`walkCost`). On the case that mounts the most layers
(`WALK_CASE`), with the churn hook on and the screen settled, a marked interval in which the recorder reads five
settled inventories must count the sets, sources, bytes and unsized sources that a marked interval of the same length
without them counts. That second interval must count none, or the screen was not at rest; where nothing moved, a mark
that moves the list a viewport must count sets, or the hook was not counting. A count the walk moves is a regression
only if a second pair of intervals moves it again (`walk.json` in the report).

## The Images comparison

`images` checks the instrument against a phone (LLP 1144 D7, "Checking the instrument"). It reads Duo Lab's Images
screen (`apps/duo-lab`, opened on its `/images` route through `EXACT_LAUNCH_URL`) and a plain UIKit copy of it
(`images/App.swift`, the copy a development probe ran on the phone, which is not a matched twin of today's Duo Lab: its
captions and 32-point margins are its own). It reads them on the simulator open flat, as the phone was (`hinge_helper
set 180`, until the list fills the open display), at the top and at the offsets where the phone's census was taken:
0.5 s after a person's first fling came to rest, which each upload's `scrolls` record (`PHONE_CENSUS`). The census has
a definition of its own, which the recorder reproduces (`{"op":"census"}`, `census` in `render.m`): every layer
walked, a hidden one counted but not entered; on screen, a layer not hidden whose bounds meet the window and whose own
opacity is above 0.001, with no clip and no ancestor's opacity applied; the unclipped bounds of those with contents;
and the layers on screen by class. `--bundle` reads another build of Duo Lab, and the touch runner checks that each app
showed its Images screen.

On 2026-12-01, on an iPhone Duo simulator on iOS 27.1 (24A94425), against the phone's census on iOS 27.3 (2026-11-28):

| Screen, offset | Phone's census | Simulator's census | On screen: no size, clipped, faded | Inventory |
|---|---|---|---|---|
| Duo Lab, 925 pt | 247 layers, 182 on screen, 2.6 MP | 270, 221 on screen, 2.7 MP | 41, 1, 1 | 263 mounted, 179 shown, 2 held |
| Duo Lab, 1,072 pt | 247 layers, 183 on screen, 3.1 MP | 279, 222 on screen, 3.2 MP | 41, 2, 1 | 272 mounted, 179 shown, 2 held |
| UIKit copy, 1,070 pt | 165 layers, 148 on screen, 1.0 MP | 197, 172 on screen, 1.2 MP | 12, 0, 30 | 145 mounted, 131 shown, 2 held |

- The two definitions agree on one tree. The census's on-screen layers, less those of no size, those clipped away and
  those under a transparent ancestor, are the inventory's shown layers less one: a tab bar layer that animations of
  infinite duration hold where it shows, which the census reads at its model size, none.
- Exact's own layers on screen match the phone's exactly by class at both of Duo Lab's offsets (`NodeLayer`,
  `NodeImageLayer`, `TextBoxLayer`, `InkLayer`), and the megapixels agree within what the offset moves them.
- Everything else the simulator counts on screen differs from the phone in the classes the system creates: 3 more
  backdrop layers, 5 more label layers and 8 more multi-layers in both apps, one more gradient layer in the copy, none
  of the phone's one Metal layer (the probe's own marker), and more plain `CALayer`s: 8 in the copy and 24 in Duo Lab.
  Duo Lab built at the phone build's commit (561854ccb2) counts 22, so 2 are Exact's since.
- The census tallies plain and filtered layers by the view that owns them, which attributes the rest on the simulator.
  At the phone's offsets Duo Lab counts, less the copy, 14 more plain and 14 more filtered layers owned by UIKit's
  `TitleWrapperView`, its navigation bar's title. The phone counted 37 filtered layers in each app, so there UIKit's
  title wrapper did not carry them. The rest of the two apps' owners differ by their own structure, as on the phone:
  Exact's host views against the copy's cells and image views. The simulator's iOS 27.1 thus builds 14 more layers of
  UIKit's title under Duo Lab's navigation bar than iOS 27.3 did on the phone (QUEUE.md).

The bench compares the simulator with its own baseline, so what the two runtimes' system bars count does not reach
what it holds.

## Known counts

`known` holds the recorder's inventory and a stopped recording's (`RenderInventoryIOS.swift`) to one vocabulary on the
screen of known counts (`Known` in `app.contract`): one each of group opacity, a rounded corner that clips, a mask
image and a material, a box shadow (which Exact casts through a path from a container masked to outside the border
box: a second `mask`, and no `shadow`), text, and content below the port. The screen records itself from 1.5 s to 3 s
after it shows. `run.mjs` waits for that recording's trace in the app's temporary directory and then asks the recorder
for an inventory, so neither the recording's own layers nor a touch's are in either walk. It exits 1 unless the
recorder's inventory settles and its `mounted`, `layers`, `bounds`, `features` and `private` equal the stopped
recording's, its features are the screen's, and it finds the material's backdrop layer, which on another runtime may
have a class name the recorder does not know.
