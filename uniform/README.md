# uniform

Draws the scene's display list with `gpu/device`, giving the same pixels on every device. An app
chooses it; the platform's own drawing is the default (LLP 1172.023.007).

`lower` turns the list into a page of quads, glyphs and vector parts in device pixels. `Renderer` keeps the page
and draws it at any scroll position, and keeps each glyph and vector part it has drawn in an atlas. The host owns
the device and submits the frames. The renderer draws boxes, solid borders, clips, text, pictures
and vectors, and refuses a page with anything else.

The host says in `Pictures` which pictures it has and how large they are, and keeps the pictures
itself. `Renderer::wanted` names those near the screen, and the host gives the pixels of each, made
by `RasterKey::resample` on any thread. `Tiles::lacks` says when one that came after the page was
lowered is near enough to lower it again. It says in `Vectors` what the build drew of each `svg`
element (`exact_vector::lower::lower_catalogue` for `Catalogue::Desktop`). A host whose platform has a
shaper gives it to layout with `BundledShaper::with_platform`, for what the bundled fonts do not have,
and says with `Pictures::letter` what each glyph in the platform's fonts draws.

`Tiles` keeps a page as textures that the window system moves, and plans for each refresh which to
draw, which to show and which are free. A host calls `plan` for a refresh, submits its frame, shows
its layers and says when the GPU is `done`. It gives a submitted frame back with `reuse`, so that
the next one takes no new memory. `apple/src/layers.rs` is such a host, for Core Animation. A
window system that takes no textures is given whole frames, from `Renderer`.

`Whole` is one frame of a page and of the boxes in it that move by themselves (D17). `again` finds
what of the last frame only moved, and `Copier` copies that and stretches a page that is pulled.

`apple/` is the archive that a Mac or iOS app with `"renderer": "uniform"` links (D11, D15).
`include/Uniform.h` is all that the hosts call. Their side is `apple/uniform/Pages.swift`, with
what it asks of UIKit beside it and what it asks of AppKit in `host/macos/swift/Uniform.swift`.
`apple/tool/src/build/uniform.rs` builds the archive.

`android/` is the library that an Android app with the setting carries beside the engine's (D16).
`android/hybrid/uniform.sh` builds it. The engine's side is `android/hybrid/src/flight/uniform.rs`,
and the host's is `uniform/Uniform.kt`, which gives it pictures and draws its tiles on the page's canvas.
`uniform/UniformScreen.kt` shows whole frames beneath that canvas, and says when it has to draw the page.
`uniform/FieldPictures.kt` gives those frames the text fields in scrollers, as pictures.

`linux/` is the part of a Linux app with the setting that reads scenes and draws tiles (D18). The
app's program links it, by the feature `uniform` of `host/linux`. The host's side is
`host/linux/src/desktop/uniform.rs`, which shows the tiles behind GTK's widgets, with the widget of a
text and the desktop's fonts in files beside it.

`windows/` is that part of a Windows app (D19). It draws tiles with `gpu/d3d11` and shows them through
DirectComposition. The app's program links it, by the feature `uniform` of `host/windows`. The host's side
is `host/windows/src/uniform.rs`, which paints the controls on a clear sheet over the tiles.

`text/` holds the shaper that layout measures with, the rasterizer, and Inter 4.1 (SIL Open Font
License), which stands behind Explain Sans and Extra. Those two and Exchequer Mono are in the
repository's `fonts/`. The engine publishes glyph lines only when it is built with `--cfg
exact_tier2_text`, and pictures with `--cfg exact_typography --cfg exact_canvas_images`, vectors with
`--cfg exact_vectors`, so every build that uses this renderer sets those four. Opacities and gradients come
with `--cfg exact_native`, which a host with controls of the platform's sets. The Windows host paints its
own, and gives the opacities to the reader.

## Checks

`cargo test -p exact-uniform --lib` and `cargo test -p exact-uniform-text` need no GPU. The pixel
tests draw on one, and need `export RUSTFLAGS='--cfg exact_tier2_text --cfg exact_typography --cfg
exact_canvas_images --cfg exact_vectors --cfg exact_native --cfg exact_host_appkit'`. The last is there
because the engine refuses a page with a gradient unless its host draws one.

On a Mac with Xcode:

```sh
cargo test --manifest-path uniform/checks/Cargo.toml --test pixels -- --ignored
```

On Linux, with the pinned software driver and shader validator:

```sh
eval "$(bun gpu/scripts/vulkan-environment.mjs)"
export EXACT_VULKAN_MANIFEST_SHA256=$(cat uniform/checks/tests/vulkan.sha256)
cargo test --manifest-path uniform/checks/Cargo.toml --test pixels -- --ignored
```

On Windows, with the C++ tools that `docs/site/pages/platforms/windows.md` names, it needs neither line and
runs the same `cargo test`, on Direct3D 11.

To use a Linux machine's own GPU, set `VK_DRIVER_FILES` to its driver's file after the first line.

On an Android phone the tests run from its shell. With the two lines above, build them for it:

```sh
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<the NDK's bin folder>/aarch64-linux-android29-clang
cargo test --manifest-path uniform/checks/Cargo.toml --test pixels --target aarch64-linux-android --no-run
```

Push the program that Cargo names to a folder of the phone as `pixels`, and beside it
`uniform/checks/tests` and `painted/tests/pixels` under these paths. Run in that folder:

```sh
CARGO_MANIFEST_DIR=$PWD/uniform/checks ./pixels --ignored --test-threads=1
```

After a change to `page.wgsl` or `copy.wgsl`, the Linux tests name the new digest for
`checks/tests/vulkan.sha256`. If the picture was meant to change, draw the stored ones again with the
software driver: run `EXACT_UNIFORM_WRITE=1` with the filter `every_device`, and look at the
difference before you commit it.

`checks/page/` draws pages of apps to pictures, and names what this renderer refuses of each. Name a
folder and the pages, each an app and a path in it:

```sh
EXACT_PAGES=/tmp/pages cargo run --manifest-path uniform/checks/Cargo.toml --example page -- shop shop/product/hearthline
```

On a Mac, `cargo test -p exact-macos --test appkit_hardware -- --ignored the_uniform_renderer`
builds a small app that chooses this renderer, and looks at the pixels of its window.
`cargo test -p exact-android --test uniform -- --ignored` does so on the Android device that
`EXACT_ANDROID_SERIAL` names.

On Linux, the ignored tests of `desktop::uniform` in `exact-linux` do so on the Wayland display that
`WAYLAND_DISPLAY` names, with the features `providers,commands,sends,uniform` and the five switches above.

`checks/scroll/` holds two programs that scroll one list in a Mac window, drawn by this renderer and
by AppKit, to compare what each costs.

`text/tests/widths.tsv` holds a browser's widths and line heights. To measure them again, serve the
repository's root on this machine, open `uniform/text/tests/widths.html` in Chrome with one device
pixel to a CSS pixel, and copy the rows it writes.
