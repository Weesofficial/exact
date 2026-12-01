//! A content owner's update and a registered target at the Apple doors (LLP 1123 D2, D9):
//! beside the blocks in one call of `exact_host_covers` or `exact_view`, every one checked
//! before the call changes anything.
use super::*;
use exact_kernel::style::env::{Rect, SegmentGrid};
use exact_kernel::style::targets::NativeTarget;
use exact_kernel::{Keyboard, KeyboardReport, OwnerUpdate};

/// A page whose route holds two readers: `column` pads by the second column's left edge, 7
/// where the owner lies on one segment, and `keyboard` by the docked keyboard's reach into it,
/// 0 while there is none. Below them, `moved` plays a layout move, which a host's fact does not.
/// The route has no block yet.
fn page() -> (Bridge<StorageModule>, u32, [u32; 2]) {
    let plan = contract::compile(
        "component Page\n  view\n    column\n      box testId=\"route\" width=390 height=844\n        box testId=\"column\" padding-top=\"var(--exact-viewport-segment-left-1-0, 7px)\"\n        box testId=\"keyboard\" height=700 padding-top=\"var(--exact-keyboard-inset-bottom, 7px)\"\n        box testId=\"moved\" height=10 -exact-layout-transition=\"1s linear\"\n",
    )
    .unwrap()
    .encode();
    let mut bridge = Bridge::new();
    bridge.boot(&plan, StorageModule::default(), Hooks::none(), 390.0, 844.0);
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let id = |test: &str| k.node_by_key(k.find_by_test_id(test)[0]).unwrap().id;
    let (route, readers) = (id("route"), [id("column"), id("keyboard")]);
    (bridge, route, readers)
}

/// Two columns, the second from 210, and a keyboard docked over the bottom 344 points.
fn update() -> OwnerUpdate {
    let rect = |x: f32, width: f32| Rect {
        x,
        y: 0.0,
        width,
        height: 844.0,
    };
    OwnerUpdate {
        segments: Some(SegmentGrid {
            cols: 2,
            rows: 1,
            rects: vec![rect(0.0, 190.0), rect(210.0, 180.0)],
        }),
        keyboard: KeyboardReport::Shown(Keyboard {
            frame: [0.0, 500.0, 390.0, 344.0],
            docked: true,
        }),
        ..OwnerUpdate::default()
    }
}

/// `route`'s block of `width` × 844, as `exact_host_covers` kind 4 and `exact_view`'s trailer
/// take it.
fn block(route: u32, width: f32) -> Vec<u8> {
    let words = [route, 4, width.to_bits(), 844.0_f32.to_bits(), 0, 0, 228];
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

/// `update`'s bytes as kind 21 frames them for `route`.
fn record(route: u32, update: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> = [route, 21, update.len() as u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    bytes.extend(update);
    bytes
}

fn covers(bridge: &mut Bridge<StorageModule>, bytes: &[u8]) -> String {
    bridge.input_write(bytes);
    let len = bridge.covers(bytes.len());
    String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned()
}

/// Each reader's top padding and the width of the route's block, `None` without one.
fn read(bridge: &Bridge<StorageModule>, route: u32, readers: [u32; 2]) -> ([f32; 2], Option<f32>) {
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let padding = |id: u32| k.resolved_padding(k.node(id).unwrap().key).unwrap().1;
    let width = k.host_block(route).map(|b| match b.width {
        exact_kernel::BlockAxis::Is(w) => w,
        other => panic!("{other:?}"),
    });
    (readers.map(padding), width)
}

#[test]
fn an_owner_update_rides_the_covers_door_after_its_block() {
    // The block and the update in one call: the column reader reads 210, and the keyboard's
    // reach is measured against the bounds the block gives
    let (mut bridge, route, readers) = page();
    assert_eq!(read(&bridge, route, readers).0, [7.0, 0.0]);
    let bytes = [block(route, 390.0), record(route, &update().encode())].concat();
    let batch = covers(&mut bridge, &bytes);
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert_eq!(
        read(&bridge, route, readers),
        ([210.0, KEYBOARD], Some(390.0))
    );
}

/// The docked keyboard's reach into the keyboard reader, measured against the bounds the
/// route's block gives; an update applied before its block reads 0, measured against none.
const KEYBOARD: f32 = 344.0;

#[test]
fn a_bad_update_refuses_the_whole_call() {
    let (mut bridge, route, readers) = page();
    let bytes = [block(route, 390.0), record(route, &update().encode())].concat();
    covers(&mut bridge, &bytes);
    let before = read(&bridge, route, readers);
    // An update that does not decode, a presence byte of 2, beside another block
    let refused = covers(
        &mut bridge,
        &[block(route, 300.0), record(route, &[2])].concat(),
    );
    assert!(refused.contains("presence byte"), "{refused}");
    assert_eq!(read(&bridge, route, readers), before);
    // One the kernel refuses, a nonfinite keyboard frame, beside another block
    let mut bad = update();
    if let KeyboardReport::Shown(k) = &mut bad.keyboard {
        k.frame[1] = f32::NAN;
    }
    let bytes = [block(route, 300.0), record(route, &bad.encode())].concat();
    let refused = covers(&mut bridge, &bytes);
    assert!(
        refused.contains("nothing in the call was applied"),
        "{refused}"
    );
    assert_eq!(read(&bridge, route, readers), before);
    // Two for one owner
    let twice = [
        record(route, &update().encode()),
        record(route, &update().encode()),
    ]
    .concat();
    let refused = covers(&mut bridge, &[block(route, 300.0), twice].concat());
    assert!(refused.contains("two for view"), "{refused}");
    assert_eq!(read(&bridge, route, readers), before);
}

#[test]
fn an_update_whose_block_is_refused_is_not_applied() {
    // After a block and an update, a block of nonfinite width is refused, so the update beside
    // it, a second column from 250 and no keyboard, is not applied and the readers read as
    // before
    let (mut bridge, route, readers) = page();
    covers(
        &mut bridge,
        &[block(route, 390.0), record(route, &update().encode())].concat(),
    );
    let mut moved = update();
    moved.segments.as_mut().unwrap().rects[1].x = 250.0;
    moved.keyboard = KeyboardReport::Dismissed;
    let bytes = [block(route, f32::NAN), record(route, &moved.encode())].concat();
    let batch = covers(&mut bridge, &bytes);
    assert!(batch.contains("block: "), "{batch}");
    assert_eq!(read(&bridge, route, readers).0, [210.0, KEYBOARD]);
}

#[test]
fn an_owner_update_rides_exact_views_trailer_beside_its_block() {
    let (mut bridge, route, readers) = page();
    // A view change of nothing but native blocks (mask 64): eight zero floats, no regions
    let mut wire: Vec<u8> = [64u32]
        .into_iter()
        .chain([0; 9])
        .flat_map(u32::to_le_bytes)
        .collect();
    wire.extend(block(route, 390.0));
    wire.extend(record(route, &update().encode()));
    let len = bridge.input_write(&wire);
    let len = bridge.view(len);
    let batch = String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned();
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert_eq!(
        read(&bridge, route, readers),
        ([210.0, KEYBOARD], Some(390.0))
    );
    // One the kernel refuses changes nothing, the block beside it included
    let mut bad = update();
    if let KeyboardReport::Shown(k) = &mut bad.keyboard {
        k.frame[1] = f32::NAN;
    }
    let mut wire: Vec<u8> = [64u32]
        .into_iter()
        .chain([0; 9])
        .flat_map(u32::to_le_bytes)
        .collect();
    wire.extend(block(route, 300.0));
    wire.extend(record(route, &bad.encode()));
    let len = bridge.input_write(&wire);
    let len = bridge.view(len);
    let refused = String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned();
    assert!(
        refused.contains("nothing in the call was applied"),
        "{refused}"
    );
    assert_eq!(
        read(&bridge, route, readers),
        ([210.0, KEYBOARD], Some(390.0))
    );
    // A malformed one refuses the view change
    let mut wire: Vec<u8> = [64u32]
        .into_iter()
        .chain([0; 9])
        .flat_map(u32::to_le_bytes)
        .collect();
    wire.extend(record(route, &[2]));
    let len = bridge.input_write(&wire);
    let len = bridge.view(len);
    let refused = String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned();
    assert!(refused.contains("view: an owner update"), "{refused}");
}

/// `update()` with its keyboard dismissed.
fn dismissed() -> OwnerUpdate {
    OwnerUpdate {
        keyboard: KeyboardReport::Dismissed,
        ..update()
    }
}

#[test]
fn an_update_alone_is_laid_out_at_either_door() {
    // After a block and an update, an update with no block beside it, the keyboard dismissed, is
    // laid out: at `exact_host_covers`
    let (mut bridge, route, readers) = page();
    covers(
        &mut bridge,
        &[block(route, 390.0), record(route, &update().encode())].concat(),
    );
    let batch = covers(&mut bridge, &record(route, &dismissed().encode()));
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert_eq!(read(&bridge, route, readers).0, [210.0, 0.0]);
    // And in `exact_view`'s trailer, with nothing else changed: a host's fact, so the box the
    // keyboard reader's padding moves takes its place without playing its transition
    covers(&mut bridge, &record(route, &update().encode()));
    assert_eq!(read(&bridge, route, readers).0, [210.0, KEYBOARD]);
    let mut wire: Vec<u8> = [64u32]
        .into_iter()
        .chain([0; 9])
        .flat_map(u32::to_le_bytes)
        .collect();
    wire.extend(record(route, &dismissed().encode()));
    let len = bridge.input_write(&wire);
    let len = bridge.view(len);
    let batch = String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned();
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert!(batch.contains("\"motion\":false"), "{batch}");
    assert_eq!(read(&bridge, route, readers).0, [210.0, 0.0]);
}

#[test]
fn an_update_for_a_view_that_is_gone_refuses_only_itself() {
    // As a block for a gone view does: the route's block beside it is applied
    let (mut bridge, route, readers) = page();
    let gone = route + 100_000;
    let batch = covers(
        &mut bridge,
        &[block(route, 300.0), record(gone, &update().encode())].concat(),
    );
    assert!(batch.contains("UnknownView"), "{batch}");
    assert_eq!(read(&bridge, route, readers).1, Some(300.0));
}

/// `name`'s registration of `target`, or its disposal, as kind 22 frames it.
fn registration(name: &str, target: Option<&NativeTarget>) -> Vec<u8> {
    let bytes = exact_kernel::encode_registration(name, target);
    let mut out: Vec<u8> = [0, 22, bytes.len() as u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    out.extend(bytes);
    out
}

/// A page whose `reader` pads by the registered target `map`'s top inset, 7 while it is
/// unavailable, and that reader's top padding.
fn registered_page() -> (Bridge<StorageModule>, u32) {
    let plan = contract::compile(
        "component Page\n  view\n    column\n      box testId=\"reader\" padding-top=\"var(--exact-target-map-safe-area-inset-top, 7px)\"\n",
    )
    .unwrap()
    .encode();
    let mut bridge = Bridge::new();
    bridge.boot(&plan, StorageModule::default(), Hooks::none(), 390.0, 844.0);
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let reader = k.node_by_key(k.find_by_test_id("reader")[0]).unwrap().id;
    (bridge, reader)
}

fn top_padding(bridge: &Bridge<StorageModule>, id: u32) -> f32 {
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    k.resolved_padding(k.node(id).unwrap().key).unwrap().1
}

fn map(id: u64, generation: u64) -> NativeTarget {
    NativeTarget {
        id,
        generation,
        insets: Some([30.0, 0.0, 0.0, 0.0]),
        frame: None,
    }
}

#[test]
fn a_registration_rides_the_covers_door_and_its_disposal_takes_it_back() {
    let (mut bridge, reader) = registered_page();
    let batch = covers(&mut bridge, &registration("map", Some(&map(9, 1))));
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert_eq!(top_padding(&bridge, reader), 30.0);
    covers(&mut bridge, &registration("map", None));
    assert_eq!(top_padding(&bridge, reader), 7.0);
}

#[test]
fn a_refused_registration_refuses_the_whole_call() {
    let (mut bridge, reader) = registered_page();
    // A name D9 does not take, beside a good registration
    let bytes = [
        registration("map", Some(&map(9, 1))),
        registration("Map", Some(&map(8, 1))),
    ];
    let refused = covers(&mut bridge, &bytes.concat());
    assert!(
        refused.contains("nothing in the call was applied"),
        "{refused}"
    );
    assert_eq!(top_padding(&bridge, reader), 7.0);
    // Two for one name, and one that does not decode
    let twice = [
        registration("map", Some(&map(9, 1))),
        registration("map", None),
    ]
    .concat();
    assert!(covers(&mut bridge, &twice).contains("two for `map`"));
    let truncated = registration("map", Some(&map(9, 1)));
    let mut short = truncated[..truncated.len() - 1].to_vec();
    short[8..12].copy_from_slice(&((truncated.len() - 13) as u32).to_le_bytes());
    assert!(covers(&mut bridge, &short).contains("registered target is truncated"));
    // An older generation than the name's last, after it is registered
    covers(&mut bridge, &registration("map", Some(&map(9, 2))));
    let stale = covers(&mut bridge, &registration("map", Some(&map(9, 1))));
    assert!(stale.contains("nothing in the call was applied"), "{stale}");
    assert_eq!(top_padding(&bridge, reader), 30.0);
}

#[test]
fn a_registration_rides_exact_views_trailer() {
    let (mut bridge, reader) = registered_page();
    let mut wire: Vec<u8> = [64u32]
        .into_iter()
        .chain([0; 9])
        .flat_map(u32::to_le_bytes)
        .collect();
    wire.extend(registration("map", Some(&map(9, 1))));
    let len = bridge.input_write(&wire);
    let len = bridge.view(len);
    let batch = String::from_utf8_lossy(bridge.output_bytes(len as usize)).into_owned();
    assert!(batch.contains("\"error\":null"), "{batch}");
    assert_eq!(top_padding(&bridge, reader), 30.0);
}

/// `update`'s bytes as kind 29 frames the session's update.
fn session_record(update: &exact_kernel::SessionUpdate) -> Vec<u8> {
    let bytes = update.encode();
    let mut framed: Vec<u8> = [0, 29, bytes.len() as u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    framed.extend(bytes);
    framed
}

#[test]
fn the_sessions_update_rides_the_covers_door_whole_or_not_at_all() {
    // With no block the route is no owner, so the keyboard reader is outside every owner and
    // reads the session's keyboard; a malformed update, or two in one call, refuses the call
    let (mut bridge, _, [_, reader]) = page();
    let update = exact_kernel::SessionUpdate {
        keyboard: KeyboardReport::Shown(Keyboard {
            frame: [0.0, 516.0, 390.0, 328.0],
            docked: true,
        }),
        ..Default::default()
    };
    let framed = session_record(&update);
    let truncated = covers(&mut bridge, &framed[..framed.len() - 1]);
    assert!(!truncated.is_empty(), "a truncated record refuses the call");
    let twice = covers(&mut bridge, &[framed.clone(), framed.clone()].concat());
    assert!(twice.contains("session update: two"), "{twice}");
    assert_eq!(facts(&bridge, reader), None);
    covers(&mut bridge, &framed);
    let shown = facts(&bridge, reader);
    assert!(shown.is_some_and(|f| f.docked), "{shown:?}");
}

fn facts(bridge: &Bridge<StorageModule>, view: u32) -> Option<exact_kernel::KeyboardFacts> {
    bridge
        .host
        .as_ref()
        .unwrap()
        .runner()
        .kernel()
        .keyboard_facts(view)
}

#[test]
fn the_launch_modes_set_the_owner_layout_for_every_boot_after_them() {
    // Bit 1 of `exact_launch_modes` lays every boot out under stage 5's owner layout from its first layout: a
    // scroller's own bar then lies on its scrollport, out of its content's flow, so the row after it starts at the
    // scroller's padding, not 50 below it, in the boot's own batch, for a boot, a prepared boot and a replacement alike;
    // bit 0 alone, or a runtime never told, leaves it off (LLP 1123, "stage 5, the switch"). Each boot installs its own
    // plan, found by its marker, with its own padding, so the row moves at each
    let plan = |marker: &str, padding: u32| {
        let source = format!(
            "component Page\n  view\n    column\n      box testId=\"{marker}\" width=390 height=844 padding-top={padding} overflow-y=\"scroll\"\n        box -exact-safe-area-bar=\"top\" height=50\n        box testId=\"row\" height=20\n"
        );
        contract::compile(&source).unwrap().encode()
    };
    let (booted, prepared, replaced) = (
        plan("booted", 10),
        plan("prepared", 20),
        plan("replaced", 30),
    );
    // The row's top in the batch the call returned, which must carry no error, under `marker`'s plan
    let row = |bridge: &Bridge<StorageModule>, count: u32, marker: &str| -> f64 {
        let batch: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(count as usize)).unwrap();
        assert!(batch["error"].is_null(), "{batch}");
        let kernel = bridge.host.as_ref().unwrap().runner().kernel();
        assert_eq!(
            kernel.find_by_test_id(marker).len(),
            1,
            "{marker} is the live plan"
        );
        let id = kernel
            .node_by_key(kernel.find_by_test_id("row")[0])
            .unwrap()
            .id;
        let ops = batch["ops"].as_array().unwrap();
        let frame = ops.iter().find(|op| op["op"] == "frame" && op["id"] == id);
        frame
            .and_then(|op| op["y"].as_f64())
            .unwrap_or_else(|| panic!("no frame for the row: {batch}"))
    };
    let mut seen = Vec::new();
    for bits in [None, Some(1), Some(2), Some(3)] {
        let mut bridge = Bridge::new();
        if let Some(bits) = bits {
            bridge.set_launch_modes(bits);
        }
        let count = bridge.boot(
            &booted,
            StorageModule::default(),
            Hooks::none(),
            390.0,
            844.0,
        );
        let first = row(&bridge, count, "booted");
        bridge.input_write(&prepared);
        bridge.prepare_plan(
            prepared.len(),
            StorageModule::default(),
            Hooks::none(),
            390.0,
            844.0,
        );
        let count = bridge.commit_plan();
        let then = row(&bridge, count, "prepared");
        bridge.input_write(&replaced);
        let count = bridge.boot_plan(
            replaced.len(),
            StorageModule::default(),
            Hooks::none(),
            390.0,
            844.0,
        );
        seen.push((bits, [first, then, row(&bridge, count, "replaced")]));
    }
    let (off, on) = ([60.0, 70.0, 80.0], [10.0, 20.0, 30.0]);
    assert_eq!(
        seen,
        [(None, off), (Some(1), off), (Some(2), on), (Some(3), on)]
    );
}

/// A session update with every field present and no two edges alike, and its bytes in the hosts' wire form, which
/// `OwnerUpdateIOSTests` asserts Swift's `SessionUpdateWire` encodes alike.
const SESSION_GOLDEN: &str = "00006c420000803f0000084200000040010000000b0000000000000002000000000000000100006c420000000000000842000000000100000000000000000000c94300805a440401000000030c000000000000000100000000000000000100000000000000000000c94300805a440200000000000001440000c9430000b3430102010000803f00000000000000000000803f000000000000a0410107000000000000000101000000050000000000000001000020410000a0410000f041000020420000803f00000040000040400000804001";

#[test]
fn a_session_update_encodes_to_the_hosts_golden_bytes() {
    use exact_kernel::style::targets::{ChainEntry, NativeTargets, Relation};
    use exact_kernel::{KeyboardPolicy, RegionKind, ReservedRegion, WindowMap};
    let target = |id, generation, insets| NativeTarget {
        id,
        generation,
        insets,
        frame: Some([0.0, 0.0, 402.0, 874.0]),
    };
    let update = exact_kernel::SessionUpdate {
        band: [59.0, 1.0, 34.0, 2.0],
        targets: NativeTargets {
            chain: vec![ChainEntry {
                target: target(11, 2, Some([59.0, 0.0, 34.0, 0.0])),
                kinds: 4,
            }],
            relations: vec![(Relation::Window, target(12, 1, None))],
        },
        keyboard: KeyboardReport::Shown(Keyboard {
            frame: [0.0, 516.0, 402.0, 358.0],
            docked: true,
        }),
        keyboard_policy: Some(KeyboardPolicy::ResizesVisual),
        window_map: Some(WindowMap([1.0, 0.0, 0.0, 1.0, 0.0, 20.0])),
        configuration: Some(7),
        regions: Some(vec![ReservedRegion {
            id: 5,
            kind: RegionKind::Occlusion,
            frame: [10.0, 20.0, 30.0, 40.0],
            margins: [1.0, 2.0, 3.0, 4.0],
            active: true,
        }]),
    };
    let bytes = update.encode();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, SESSION_GOLDEN);
    assert_eq!(
        exact_kernel::SessionUpdate::decode(&bytes),
        Ok(update.clone())
    );
    // And a kernel takes it: no positional chain kind, every target a first report
    let (bridge, _, _) = page();
    let kernel = bridge.host.as_ref().unwrap().runner().kernel();
    assert_eq!(kernel.check_session_update(&update), Ok(()));
}

#[test]
fn one_call_applies_an_owners_update_a_registration_and_the_sessions_update() {
    // The route is an owner by its block, so its column reads the owner's segments; the box outside it reads the
    // session's keyboard, and the reader below it the registered map's top inset
    let plan = contract::compile(
        "component Page\n  view\n    column\n      box testId=\"route\" width=390 height=400\n        box testId=\"column\" padding-top=\"var(--exact-viewport-segment-left-1-0, 7px)\"\n      box testId=\"outside\" height=300 padding-top=\"var(--exact-keyboard-inset-bottom, 7px)\"\n      box testId=\"reader\" padding-top=\"var(--exact-target-map-safe-area-inset-top, 7px)\"\n",
    )
    .unwrap()
    .encode();
    let mut bridge = Bridge::new();
    bridge.boot(&plan, StorageModule::default(), Hooks::none(), 390.0, 844.0);
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let id = |test: &str| k.node_by_key(k.find_by_test_id(test)[0]).unwrap().id;
    let [route, column, outside, reader] = ["route", "column", "outside", "reader"].map(id);
    let keyboard = exact_kernel::SessionUpdate {
        keyboard: KeyboardReport::Shown(Keyboard {
            frame: [0.0, 516.0, 390.0, 328.0],
            docked: true,
        }),
        ..Default::default()
    };
    let call = [
        block(route, 390.0),
        record(route, &update().encode()),
        registration("map", Some(&map(9, 1))),
        session_record(&keyboard),
    ]
    .concat();
    let batch = covers(&mut bridge, &call);
    assert!(batch.contains("\"error\":null"), "{batch}");
    let seen = (
        top_padding(&bridge, column),
        facts(&bridge, outside).is_some_and(|f| f.docked),
        top_padding(&bridge, reader),
    );
    assert_eq!(seen, (210.0, true, 30.0));
}

#[test]
fn under_the_owner_layout_a_batch_carries_the_terms_the_reach_and_the_placement_that_changed() {
    // A route under the owner layout holds a scroller at its top and a filled box at its bottom:
    // with a band, the batch carries the scroller's terms, the box's reach and where the route's
    // root lies by its own placement, at its block's edges; the same update again carries none of
    // them; with the band gone the scroller's terms go again, reaching nothing, and the box's reach
    // is taken back, while the route's placement, which no band moves, is not sent again
    let plan = contract::compile(
        "component Page\n  view\n    column\n      box testId=\"route\" width=390 height=844\n        box testId=\"scroller\" height=400 overflow-y=\"scroll\"\n          box height=900\n        box testId=\"fill\" height=363 background-color=\"#336699\"\n",
    )
    .unwrap()
    .encode();
    let mut bridge = Bridge::new();
    bridge.set_launch_modes(2);
    bridge.boot(&plan, StorageModule::default(), Hooks::none(), 390.0, 844.0);
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let id = |test: &str| k.node_by_key(k.find_by_test_id(test)[0]).unwrap().id;
    let (route, scroller, fill) = (id("route"), id("scroller"), id("fill"));
    let band = |band| OwnerUpdate {
        band,
        ..OwnerUpdate::default()
    };
    let sent = |batch: &str| -> Vec<serde_json::Value> {
        let batch: serde_json::Value = serde_json::from_str(batch).unwrap();
        assert!(batch["error"].is_null(), "{batch}");
        let ops = batch["ops"].as_array().cloned().unwrap_or_default();
        ops.into_iter()
            .filter(|op| {
                ["scrollTerms", "reach", "rootOffset"].contains(&op["op"].as_str().unwrap_or(""))
            })
            .collect()
    };
    let banded = record(route, &band(Some([47.0, 0.0, 34.0, 0.0])).encode());
    let first = sent(&covers(
        &mut bridge,
        &[block(route, 390.0), banded.clone()].concat(),
    ));
    assert_eq!(first.len(), 3, "{first:?}");
    assert_eq!(first[0]["id"], scroller);
    assert_eq!(
        first[0]["scrollTerms"]["reach"],
        serde_json::json!([47, 0, 0, 0])
    );
    assert_eq!(
        first[0]["scrollTerms"]["bandReaches"],
        serde_json::json!([true, true, true, true])
    );
    assert_eq!(
        first[1],
        serde_json::json!({"op": "reach", "id": fill, "reach": [0, 0, 34, 0]})
    );
    assert_eq!(
        first[2],
        serde_json::json!({"op": "rootOffset", "id": route, "offset": [0, 0, 0, 0]})
    );
    assert_eq!(
        sent(&covers(&mut bridge, &banded)),
        Vec::<serde_json::Value>::new()
    );
    let gone = sent(&covers(&mut bridge, &record(route, &band(None).encode())));
    assert_eq!(gone.len(), 2, "{gone:?}");
    assert_eq!(gone[0]["id"], scroller);
    assert_eq!(
        gone[0]["scrollTerms"]["reach"],
        serde_json::json!([0, 0, 0, 0])
    );
    assert_eq!(
        gone[0]["scrollTerms"]["bandReaches"],
        serde_json::json!([false, false, false, false])
    );
    assert_eq!(gone[1], serde_json::json!({"op": "reach", "id": fill}));
}

#[test]
fn under_the_owner_layout_a_routes_own_placement_goes_out_and_comes_back_with_its_block() {
    // A route set 80 points in from its block's left by its own inset, 310 wide: its offsets go out
    // with its block, the right edge 0 as its width fills the rest, and are taken back with the block
    let plan = contract::compile(
        "component Page\n  view\n    column\n      box testId=\"route\" position=\"absolute\" left=80 width=310 height=844\n        box height=100\n",
    )
    .unwrap()
    .encode();
    let mut bridge = Bridge::new();
    bridge.set_launch_modes(2);
    bridge.boot(&plan, StorageModule::default(), Hooks::none(), 390.0, 844.0);
    let k = bridge.host.as_ref().unwrap().runner().kernel();
    let route = k.node_by_key(k.find_by_test_id("route")[0]).unwrap().id;
    let offsets = |batch: &str| -> Vec<serde_json::Value> {
        let batch: serde_json::Value = serde_json::from_str(batch).unwrap();
        assert!(batch["error"].is_null(), "{batch}");
        let ops = batch["ops"].as_array().cloned().unwrap_or_default();
        ops.into_iter()
            .filter(|op| op["op"] == "rootOffset")
            .collect()
    };
    let given = offsets(&covers(&mut bridge, &block(route, 390.0)));
    assert_eq!(
        given,
        vec![serde_json::json!({"op": "rootOffset", "id": route, "offset": [0, 0, 0, 80]})]
    );
    let none: Vec<u8> = [route, 5, 0, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        offsets(&covers(&mut bridge, &none)),
        vec![serde_json::json!({"op": "rootOffset", "id": route})]
    );
}
