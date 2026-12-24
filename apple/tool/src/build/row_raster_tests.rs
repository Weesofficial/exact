use super::super::SwiftHooks;

#[test]
fn list_buttons_that_read_press_detail_keep_their_touch() {
    let plan = contract::compile(
        r#"component App:
  state clicks = -1
  action pick(e: MouseEvent):
    clicks = e.detail
  view:
    column:
      text `Counts ${clicks}` testId="counts"
      list virtualized=true height=144 estimated-item-height=48:
        for i in range(20) key=i:
          row height=48:
            button "Talk" press=pick width="100%" height=48 testId=`talk-${i}`
"#,
    )
    .unwrap();
    let mut hooks = SwiftHooks {
        row_recycle: crate::selection::reports(&plan),
        press_detail: plan.takes_mouse_record(),
        ..Default::default()
    };
    assert!(hooks.row_recycle && hooks.press_detail);
    let mut sources = Vec::new();
    hooks.attach_optional_bridges(
        std::path::Path::new("."),
        false,
        &plan,
        false,
        &mut String::new(),
        &mut sources,
    );
    assert!(!hooks.row_raster);
    assert!(!sources
        .iter()
        .any(|path| path.ends_with("RowRasterHost.swift")));
}

#[test]
fn row_raster_hooks_are_absent_unless_opted_in() {
    let mut default_list = String::new();
    SwiftHooks {
        row_recycle: true,
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut default_list);
    assert!(
        !default_list.contains("RowRasterHost"),
        "default list apps stay off row raster until opted in (P9)"
    );
    assert!(!default_list.contains("func reportNaturalImageSize("));
    assert!(!default_list.contains("func reportImageFailure("));

    let mut opted_in = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut opted_in);
    assert!(opted_in.contains("RowRasterHost.prepareApply("));
    assert!(opted_in.contains("RowRasterHost.detach(from: view)"));
    assert!(opted_in.contains("coordinateImageDecodedBudget"));
    assert!(opted_in.contains("trimImageDecodedCache"));
    assert!(opted_in.contains("func reportNaturalImageSize("));
    assert!(opted_in.contains("func reportImageFailure("));

    let mut typo = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        typography: true,
        ..SwiftHooks::default()
    }
    .emit(&mut typo);
    assert!(typo.contains("row.family <= 2 || row.family == 5 || row.family == 6"));
    assert!(typo.contains("let mono = row.family == 5 || row.family == 6"));
    assert!(typo.contains("row.whitespace <= 4"));
    assert!(typo.contains("row.hyphens != SceneKernelHyphens.auto.rawValue"));
    assert!(typo.contains("whiteSpace: UInt8(row.whitespace)"));
    assert!(!typo.contains("row.family <= 4"));
    assert!(!typo.contains("monospace: row.family == 4"));
    assert!(!typo.contains("rowRasterHeadingSpec"));
    assert!(!typo.contains("func reportNaturalImageSize("));
    assert!(!typo.contains("func reportImageFailure("));

    let mut full = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        heading: true,
        text_styles: true,
        typography: true,
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut full);
    assert!(full.contains("func rowRasterHeadingTableMask(_: Snapshot.Type) -> UInt64"));
    assert!(full.contains("return (h.size, h.weight)"));
    assert!(full.contains("guard fit <= 3 else { return nil }"));
    assert!(full.contains("cachedRemoteLoaded(url: url, pixels: pixels, fit: fit, scale: scale)"));
    assert!(full.contains(
        "loadRemoteForRaster(url, pixels: asset.pixels, fit: asset.fit, scale: asset.scale, priority: priority"
    ));
    assert!(full.contains("rowRasterReportNaturalSize("));
    assert!(full.contains("rowRasterUpdateAssetPriority("));
    assert!(full.contains("Exact refused image:"));

    let mut heading_no_styles = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        heading: true,
        text_styles: false,
        ..SwiftHooks::default()
    }
    .emit(&mut heading_no_styles);
    assert!(heading_no_styles.contains("return (h.size, h.weight >= 600 ? 700 : 400)"));
}

#[test]
fn launch_hooks_use_transport_app_delegate_and_delivery_hooks_transfer_single_open_1240_002() {
    let release_transport = super::super::launch_hooks(false, false, true, false, false);
    assert!(release_transport.contains("typealias LaunchAppDelegate = TransportAppDelegate"));
    assert!(!release_transport.contains("class LaunchAppDelegate"));

    let release_plain = super::super::launch_hooks(false, false, false, false, false);
    assert!(release_plain.contains("typealias LaunchAppDelegate = UIResponder"));
    assert!(!release_plain.contains("TransportAppDelegate"));
    assert!(release_plain.contains("func observeLaunchForeground(_ screen: ScreenController) {}"));
    // Leave the foreground hook to `LaunchObservation.swift` when launch marks are on
    let marked = super::super::launch_hooks(true, false, true, false, true);
    assert!(!marked.contains("observeLaunchForeground"));

    let mut deliv = String::new();
    SwiftHooks {
        delivery: super::super::DeliveryHooks::View,
        ..SwiftHooks::default()
    }
    .emit(&mut deliv);
    assert!(deliv.contains("func prepareScreenDeliveryPlan(_ screen: ScreenController) -> Data?"));
    assert!(deliv.contains("DeliveryHost.transfer(from: screen, to: view)"));
}

#[test]
fn worker_engine_disqualifies_incompatible_companion_features() {
    let worker = |hooks: &SwiftHooks| {
        hooks.worker_engine_enabled(std::path::Path::new("."), true, false, false)
    };
    let list = || SwiftHooks {
        text_styles: true,
        row_recycle: true,
        ..Default::default()
    };
    assert!(worker(&list()));
    assert!(worker(&SwiftHooks {
        row_recycle: false,
        uses_transform: true,
        clock: true,
        ..list()
    }));
    let hinted = SwiftHooks {
        native_hints: true,
        ..list()
    };
    assert!(!worker(&hinted));
    assert!(hinted.worker_engine_enabled(std::path::Path::new("."), true, true, false));
    assert!(!worker(&SwiftHooks {
        window_host: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        row_recycle: false,
        uses_transform: true,
        ..list()
    }));
    // These companions cast a handle to Session instead of WorkerSession.
    assert!(!worker(&SwiftHooks {
        field: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        ibex_carrier: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        tier2_text: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        worlds: true,
        ..list()
    }));
}
