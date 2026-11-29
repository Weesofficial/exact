# Scroll render bench

Counts what an app hands the render server on an iOS simulator (LLP 1144 D6, D7), through the scroll-feel
recorder's render inventories (`host/apple/feel/render.m`; `host/apple/feel/README.md`, "Render inventories").

```sh
bun bench/scroll-render/run.mjs known [--sim <udid>] [--bundle <Scroll Render.app>]
```

`known` holds the recorder's inventory and a stopped recording's (`RenderInventoryIOS.swift`) to one vocabulary on
the screen of known counts (`app.contract`): one each of group opacity, a rounded corner that clips, a mask image
and a material, a box shadow (which Exact casts through a path from a container masked to outside the border box: a
second `mask`, and no `shadow`), text, and content below the port. The screen
records itself from 1.5 s to 3 s after it mounts. `run.mjs` launches it outside the agent with the recorder taking
inventories at rest, waits for that recording's trace in the app's temporary directory, and then asks the recorder
for an inventory, so neither the recording's own layers nor a touch's are in either walk. It exits 1 unless the
recorder's inventory settles and its `mounted`, `layers`, `bounds`, `features` and `private` equal the stopped
recording's, its features are the screen's, and it finds the material's backdrop layer, which on another runtime
may have a class name the recorder does not know.

Without `--sim` it makes a simulator on the pinned device and runtime (`PINNED`: an iPhone Duo on iOS 27.1) and
deletes it after; without `--bundle` it builds the app from this checkout (`host/apple/build.mjs --ios`). Each run
writes `trace.jsonl`, `recording.json` and `known.json` to a directory under `target/scroll-render/`, which it
prints.
