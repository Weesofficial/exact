surfaces: ios
agent: Claude Code (Claude Opus 5.5)
task: Find why Images' scroll misses frames on the iPhone Duo at 120 Hz.

### Rough

- On the phone, the card's report showed about two late UI updates a fling, each spending 11 to 13 ms in Exact's host phases with 12 nodes laid out. It has no per-phase split, and neither has the agent under real timing: the frame sampler's late frames are refused there (`use-bounded-frame-reader`), so `scripts/fling.mjs` stops at its first read. The simulator draws at 60 Hz, where an 11 ms update is not late, so its trace showed none.
- Instruments found part of it: UIKit's `UpdateSequence` signposts carry each update's main-thread instruction count, which a loaded Mac does not change as it changes times. Over eight flings that build about 150 rows, Images' updates take a median of 2 million instructions, and the ones that place new rows 21 million, where a build from 2026-11-22, which ran the same navigation sync, took 19 million. Time Profiler's samples in those updates showed the navigation host projecting its routes for each row batch, because the iOS presenter did not count a padded row's `fieldContent` op (the content box layout sends every box with padding or a border) as a list row's. Exact now counts it, and those updates take 16 million instructions, still eight times the others; the phone has not measured it yet.
- After that, the owner still felt judder as a drag let go. Logging each row-building pass on the simulator showed slow drags, at a thumb's 1,000 points a second, building two rows at a time in UIKit's scroll callback. The list measured the rows built ahead in the runner's port, which leaves out the home indicator's inset, though the rows show under it: the scroll view's bounds passed the last built row before the list asked the pump for one, so its bottom edge showed unbuilt for a few frames and then the callback built what showed. Exact now measures the lead from the bounds.
- On the simulator, a pump slice lands in its own main-queue turn, outside UIKit's update sequences, so instruction counts per update do not see it: whole-gesture main-thread samples by activity, divided by the rows built, do.
- Those samples put 3.4% of a fast fling's main thread under the read of the list's insets that ends each batch (`portInsets`), all of it in the layout that read takes: 22 of the 49 in the scroll view's own pass (20 in UIKit's `_updatePockets`) and 3 in the rows' layout. Skipping that layout after a batch that moved no port does not remove the pass: a fill lands in a run-loop turn of its own, whose Core Animation commit lays the scroll view out anyway, since adding rows marks it to lay out. Counted in the app over eight real flings, the scroll view had about 1,610 layout passes either way (360 of them inside batches on main, 5 with the skip), and the main thread ran 5,680M instructions either way. An XCTest benchmark had shown a saving because its loop ends no run-loop turn, so nothing commits between a fill and the next frame.

### Lean in

- `xcrun xctrace record --attach <pid> --template 'Time Profiler' --instrument os_signpost` during the agent's real-touch flings, joined by time with the `UpdateSequence` intervals, gives what each heavy update spends by function.
- Counters compiled into the app for a run and read from its Documents after real flings through the touch runner (`fling-raw.mjs`) settle what an XCTest loop cannot: the loop ends no run-loop turn, so no Core Animation commit runs between a fill and the next frame, and xcodebuild compiles Exact `-Onone` for it by default. The main thread's instruction count (`thread_selfcounts`) repeats within 1 to 2% between runs of a build.

### Needed

- frame timing by phase on a device: missing

### Checkpoints

- driving real flings under platform timing: smooth once UIKit's own tab bar (`chrome: 'platform'`) took the tab tap
