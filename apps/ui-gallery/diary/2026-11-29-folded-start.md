surfaces: iOS 27.1 (iPhone Duo simulator, closed and open)
agent: Claude (Opus 5.5)
task: A launch on the folded Duo should start on the list of sections, while an open one starts on Typography, selected in the list.

### Rough

The manifest's `start_url` is `/demo/typography`, so every launch no link starts selects Typography. Open, that shows it beside the list with its row selected, as wanted. Folded, UIKit proposed the detail at the split's first collapse, and the host keeps UIKit's proposal whenever a detail is selected (LLP 1127 D4), so the folded launch opened on Typography over the list. An app has no way to choose a start location by the window's size, and none was needed: the start's detail is one no act chose.

### Lean in

The host now answers the list at the first collapse of a launch that opened at its start location on a detail, keeping the detail behind the list as after a Back to it (D12). The unfold then shows Typography beside the list with its row selected, a later fold keeps it on top as UIKit proposes, and a launch a link starts shows the link's detail as before. The gallery's contract and manifest are unchanged.

### Needed

- a start location that depends on the fold: not needed (the host keeps the start's detail behind the list)
- the folded launch on the list: provided by the host's split (LLP 1127 D4, `SplitIOS.startDetailUnchosen`)

### Checkpoints

- iOS build: smooth
- seeing it: smooth (the Duo simulator's hinge set closed and open with `scripts/duo/hinge.mjs`'s helper, `simctl io screenshot` of each display)
- regression test: rough (a test window compact from the start gets UIKit's proposal of the list, not the detail a folded Duo's launch gets, so the test asks UIKit's question itself with the detail proposed)
