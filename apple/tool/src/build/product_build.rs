use super::*;

pub(super) fn link(inputs: BuildInputs<'_>, action: BuildAction<'_>) -> Result<Option<Product>> {
    let BuildInputs {
        options,
        app,
        source,
        app_dir,
        transport,
        unused,
        resident,
        selected_canvas,
        mut own,
        probe,
        shared_host,
        frame_health,
        manifest_id,
        versions,
        launch_link,
        app_worlds,
        contact_surfaces,
        given,
        manifest,
        admitted,
        declares_activities,
        ibex_carrier,
        dedicated,
        mut session_archive,
    } = inputs;
    let embedded = own.embedded;
    let compile_only = matches!(action, BuildAction::Compile);
    let Options {
        simulator,
        development,
        reference,
    } = options;
    let (platform, sdk_name, _) = catalogue::names(simulator);
    let flavor = if development {
        "development"
    } else {
        "release"
    };
    let admission::Admitted {
        compiled,
        origin,
        haptics,
        app_bytecode,
        share_handler,
        app_canvas,
    } = admitted;
    let share_code = share_handler
        .map(|handler| {
            let ((_, map), ..) = compiled.as_ref().expect("checked share target");
            share_target::compile(*handler, map, development).map_err(Failure::check)
        })
        .transpose()?;
    let unpublished = embedded || compile_only || reference;
    let archive_root = if unpublished || dedicated || session_archive.is_some() {
        root().join("target/skelios")
    } else if let BuildAction::PrepareAndLink(prebuild) = action {
        prebuild(simulator)?
    } else {
        catalogue::read(simulator)?
    };
    let app_code = own.config.app_code;
    let app_http = own.config.app_http;
    let app_upload = own.config.app_upload;
    let app_download = own.config.app_download;
    let app = if reference { "reference" } else { app };
    // The installed host has no simulator probe or its external clock object.
    let simulator_checks = own.simulator_checks(options);
    let observed = simulator_checks || own.observed;
    let engine = if origin.is_some() {
        "-origin"
    } else {
        own.suffix()
    };
    let name = probe.map_or_else(
        || format!("{platform}-{app}{engine}-{flavor}"),
        |probe| format!("{platform}-{app}{engine}-{flavor}-probe-{}", probe.name),
    );
    let matrix = compile_only.then(|| product_directory("compile-only"));
    let out = products::output_directory(
        &name,
        resident.map(|(_, out, _)| out),
        matrix.as_deref(),
        &action,
    );
    let out = std::path::absolute(out)?;
    let simulator_dev = simulator && development && !compile_only && resident.is_none();
    // A resident already owns its directory. Keep the generated include,
    // archive and bundle together until the release record is published.
    let output = resident
        .is_none()
        .then(|| publication::Output::claim(&out))
        .transpose()?;
    let (mut cache, mut jobs) = (matrix, None);
    let (names, bundle, executable, stage) = if embedded {
        (
            publication::ProductNames::for_build(&manifest, false)?,
            out.clone(),
            PathBuf::new(),
            None,
        )
    } else {
        publication::ProductNames::prepare(
            &out,
            &manifest,
            shared_host,
            output.as_ref().filter(|_| simulator_dev),
        )?
    };
    let app_target = (resident.is_none() && !reference).then_some(&*manifest);
    let (triple, minimum_os) = swift_link::deployment_target(simulator, app_target)?;
    let sdk = if let BuildAction::Embed { sdk, .. } = &action {
        (*sdk).to_owned()
    } else {
        sdk_tool("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"]))?
    };
    let identifier = publication::identifier(
        manifest_id,
        (app, engine, flavor),
        resident.map(|(id, _, _)| id),
        probe.map(|p| p.name),
    );
    let resident = resident.map(|(_, _, recipe)| recipe);
    let is_resident = resident.is_some();
    let dynamic_core = own.is_dynamic_core();
    let reloadable = own.links_every_reader(is_resident);
    let mut flags = swift_link::SwiftFlags {
        scene_admission: is_resident,
        landmarks: reloadable,
        nav_chrome: is_resident,
        ..Default::default()
    };
    let (mut delivery_json, mut auth) = (None, None);
    own.config.clipboard_writer |=
        (dynamic_core && !own.module_host) || resident.is_some_and(|recipe| recipe.live);
    own.config.sounds |= resident.is_some_and(|recipe| recipe.live);
    let mut typography = reloadable;
    let mut catalogue = String::new();
    let mut piece = "session";
    let mut selected_inputs = None;
    let mut native_hints = is_resident || !app_canvas.drawers.is_empty();
    let mut keyboard_host = false;
    let standalone_canvas = if app_canvas.drawers.is_empty() {
        None
    } else {
        let ((plan, _), _, _) = compiled.as_ref().expect("Canvas plan");
        Some(canvas::prepare(
            app_dir,
            &out,
            options,
            app_canvas,
            own.config.uikit.widget_values,
            canvas::Host::Standalone {
                declares_activities,
                ibex_carrier,
                app_http,
                app_upload,
                app_download,
                app_secrets: own.config.app_secrets,
            },
            plan,
            own.config.queries.as_deref(),
        )?)
    };
    let canvas_product = selected_canvas.or(standalone_canvas.as_ref());
    let canvas = canvas_product.is_some();
    let canvas_config = canvas_product.map(|product| product.configuration);
    let canvas_field_events = canvas_config.is_some_and(|config| config.field_events);
    if let Some(canvas) = canvas_product {
        fs::write(
            bundle.join("canvas-drawers.json"),
            serde_json::to_vec(&canvas.drawers).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    }
    let [app_host, appliers @ ..] = crate::ratchets::LINKED;
    let delegate = root().join("apple").join(app_host);
    let mut sources = vec![if embedded {
        embedded_delegate(&delegate, &out)?
    } else {
        delegate
    }];
    let mut launch_marks = false;
    let mut multiple_scenes = false;
    let audit_launch = match action {
        BuildAction::LinkWithLaunchAudit(source) => Some(source),
        _ => None,
    };
    let default_world = default_world(&app_worlds).unwrap_or("world");
    let hooks = if let Some(((plan, map), bytes, vector_data)) = compiled {
        let vectors = vector_data.is_some();
        let vector_acceptance = vectors && development && app.starts_with("apple-vectors");
        publication::stage_vectors(&bundle, vector_data.as_deref())?;
        exact_module_schema::local::check_apple_client(&plan, &manifest.json, &identifier)
            .map_err(Failure::check)?;
        reader::stage(&plan, app_dir, &bundle)?;
        if vectors {
            sources.push(root().join("apple/vectors/Host.swift"));
            sources.swift(vector_acceptance, "tool/tests/vectors/Checks");
        }
        let (images, control_hit, image_events) =
            own.image_readers(&plan, is_resident, canvas_config);
        flags.image_control_hit = control_hit;
        let mut hooks = swift_link::select_opt_in_hosts(
            &plan,
            app_dir,
            canvas,
            is_resident,
            dynamic_core,
            &mut sources,
            &own,
        )?;
        hooks.images = images;
        hooks.image_events = image_events;
        exact_apple_stamp::drag_files::stage_ios_file_reads(&bundle, &plan, &map)
            .map_err(Failure::check)?;
        hooks.select_plan_readers(&plan, &own, simulator_checks);
        let accessibility_fixture = hooks.select_fixtures(app, options, is_resident, &mut sources);
        hooks.sdui = selection::sdui(&plan);
        own.config.select_controls(&hooks);
        own.config.bound_path = plan
            .nodes
            .iter()
            .enumerate()
            .any(|(i, _)| exact_vector::lower::has_bound_path(&plan, i as u32));
        own.config.sizing_titles = exact_core_plan::sizing_titles(&plan);
        let enabled = |test: fn(&exact_plan::Plan) -> bool| reloadable || test(&plan);
        own.config.button_subtitles = enabled(exact_core_plan::button_subtitles);
        button_metrics::link_faces(&plan, reloadable, &mut sources);
        sources.swift(own.config.uniform, "uniform/UIKitPages");
        sources.swift(own.config.uniform, "uniform/Pages");
        sources.swift(hooks.visual_effects, "swift/NativeAppearance");
        sources.swift(hooks.snap, "swift/Snap");
        sources.swift(hooks.snap, "swift/SnapRests");
        flags.landmarks |= selection::landmarks(&plan);
        let scheme = exact_core_link::plan_uses_set_scheme(&plan);
        flags.scene_admission = embedded
            || canvas
            || hooks.document_head
            || flags.landmarks
            || hooks.colour_scopes
            || scheme;
        sources.swift(hooks.colour_scopes, "swift/ColourScopes");
        sources.swift(hooks.document_head, "swift/Head");
        let mut owner = swift_hooks::owner_policy(&plan);
        paths::admit_hatches(&owner, &sdk)?;
        let fold_env = owner.select_geometry(&plan, is_resident, dynamic_core, canvas);
        owner.scroll_drag_end |= reloadable && !canvas && origin.is_none();
        owner.snap_changes |= reloadable && !canvas && origin.is_none();
        owner.scroll_drag_start |= owner.scroll_drag_end;
        owner.element_scroll = !canvas && (owner.element_scroll || reloadable && origin.is_none());
        let display_corner = enabled(exact_core_plan::uses_display_corner);
        sources.swift(display_corner, "display-corner/DisplayCorner");
        hooks.viewport = is_resident
            || display_corner
            || selection::viewport(&plan)
            || fold_env
            || owner.scroll_geometry;
        let search = enabled(selection::uikit_search);
        own.config.uikit.bar_menus |= reloadable;
        own.config.uikit.arrangement = owner.arrangement || owner.route_bar;
        let header_controls = selection::headers::controls(&plan);
        own.config.uikit.title_editor = enabled(exact_core_plan::title_editor);
        flags.nav_chrome |= own.config.uikit.title_editor;
        sources.swift(own.config.uikit.title_editor, "title/TitleEditor");
        flags.nav_chrome |= header_controls.custom_title()
            || (own.config.uikit.bar_menus && plan.router.is_some())
            || owner.route_bar
            || search
            || selection::uikit_navigation_chrome(&plan)
            || selection::headers::presented(&plan)
            || hooks.native_tab_bar
            || (owner.enabled && owner.insets.routed);
        sources.swift(hooks.hrefs, "controls/LinkFeedbackControl");
        sources.swift(hooks.hrefs, "swift/Href");
        sources.swift(hooks.viewport, "swift/Viewport");
        // A safe-area session can draw concentric cards without reading the window.
        sources.swift(
            hooks.viewport && enabled(selection::window_corners),
            "display-corner/WindowCorners",
        );
        if fold_env {
            sources.push(root().join("apple/fold/FoldHost.swift"));
            let preferences = enabled(selection::viewport_preferences);
            sources.swift(preferences, "swift/ViewportPreferences");
            let color = enabled(selection::color_differentiation);
            sources.swift(color, "swift/ColorDifferentiation");
            sources.swift(enabled(selection::show_borders), "swift/VisibleBorders");
            sources.sdk_swift(
                own.config.uikit.resource_usage,
                "resource-usage/ResourceUsage",
                &sdk,
            )?;
            if !sdk.is_empty() {
                sources.push(fold_sdk_source(&sdk)?);
            }
        }
        own.config.uikit.leading_titles =
            flags.nav_chrome && (reloadable || selection::leading_titles(&plan));
        sources.swift(own.config.uikit.leading_titles, "swift/LeadingTitle");
        let clear_bars = flags.nav_chrome && (reloadable || selection::clear_bars(&plan));
        sources.swift(clear_bars, "scroll-edge/ClearBar");
        let account_images = origin.as_ref().is_some_and(|o| o.account_images);
        let account = origin.as_ref().is_some_and(|o| o.account.is_some());
        let companion =
            !canvas && !(own.is_core() || dynamic_core || account) && (images || vectors);
        let dialogs =
            captured_inputs::DialogEntries::for_plan(&plan, canvas, reloadable, companion);
        (flags.dialog_commands, flags.back_guards) =
            dialogs.map_or((false, false), |dialog| (dialog.commands, dialog.guards));
        hooks.alerts |= flags.dialog_commands;
        hooks.accessibility |= hooks.alerts;
        if exact_core_plan::show_file_required(&plan) && draws_with_gpu(&manifest, &plan) {
            return Err(Failure::check(sharing::SHOW_FILE.1));
        }
        let mut commands = sharing::select(&plan, canvas, origin.is_some(), reloadable)
            .map_err(|(_, message)| Failure::check(message))?;
        commands.restart &= !is_resident;
        own.config.uikit.modal_blur = commands.link_modal_blur(flags.dialog_commands, &mut sources);
        commands.configure_archive(&mut own.config);
        own.config.motion_transaction = enabled(exact_core_plan::uses_motion_transaction);
        hooks.canvas_capture = commands.canvas_capture;
        hooks.field = commands.field;
        own.config.range_frames = enabled(exact_core_plan::uses_range_frame);
        own.config.page_scroll = enabled(exact_core_link::plan_uses_page_scroll);
        own.config.scroll_metrics = enabled(exact_core_plan::uses_scroll_metrics);
        own.config.text_language = enabled(exact_core_plan::text_language);
        hooks.canvas_keyboard = canvas_config.is_some_and(|config| config.canvas_keyboard);
        let textarea = hooks.select_fields(
            &mut own.config,
            swift_hooks::FieldScope {
                plan: &plan,
                app,
                reloadable,
                canvas,
                origin: origin.is_some(),
                account,
                simulator,
            },
            &mut sources,
        );
        flags.field_policy = own.config.field_length || enabled(selection::field_policy);
        let shared_submit = reloadable && !canvas;
        let field_submit;
        if let Some(canvas) = canvas_config {
            flags.accessibility_hidden = canvas.accessibility_hidden;
            flags.status_announcements = canvas.status_announcements;
            flags.authored_inert = canvas.authored_inert;
            flags.prompt_fields = canvas.prompt_fields;
            field_submit = canvas.field_submit;
            flags.field_change = canvas.field_change;
            hooks.field_keys = canvas.field_keys;
            hooks.hover = canvas.hover;
        } else {
            flags.accessibility_hidden = dynamic_core || selection::accessibility_hidden(&plan);
            flags.status_announcements = dynamic_core || selection::status_announcements(&plan);
            flags.authored_inert = dynamic_core || prebuilt::authored_inert(&plan);
            flags.prompt_fields =
                hooks.alerts && hooks.field && (dynamic_core || selection::prompt_fields(&plan));
            field_submit = shared_submit || selection::field_submit(&plan);
            flags.field_change = reloadable || selection::field_handles(&plan, EventKind::Change);
        }
        let limited = reloadable || own.config.field_length;
        let field_input = limited || selection::field_handles(&plan, EventKind::Input);
        flags.field_input = field_input || flags.field_change || own.config.composition;
        hooks.select_gestures(&plan, &own, resident);
        hooks.review_checks = options.simulator && app == "review-cues" && hooks.gestures;
        sources.swift(hooks.review_checks, "tool/tests/gestures/ReviewChecks");
        hooks.gesture_timing = options.simulator && app == "gesture-timing" && hooks.gestures;
        sources.swift(
            hooks.gesture_timing,
            "tool/tests/gestures/GestureTimingChecks",
        );
        own.config.gestures = hooks.gestures;
        let separator_keys = shared_submit || selection::separator_keys(&plan);
        sources.swift(separator_keys, "accessibility/Separator");
        let disclosures = reloadable || selection::disclosures(&plan);
        let key_canvas = canvas_config.is_some_and(|config| config.key_canvas);
        // A development host for a canvas links the key route only for an app that hears keys.
        let key_surface = hooks.field_keys && (key_canvas || enabled(selection::key_box));
        sources.disclosure(disclosures, hooks.field || key_surface);
        sources.swift(
            disclosures && enabled(exact_core_plan::presentation::has_section_disclosures),
            "panes/SectionDisclosure",
        );
        let keys = hooks.field_keys || separator_keys;
        let media = hooks.video || own.config.playback.audio;
        sources.swift(
            hooks.button || hooks.input_controls(),
            "swift/BoxlessControl",
        );
        hooks.select_event_fields(&plan, reloadable);
        own.config.event_facts = reloadable || plan.reads_event_facts();
        own.config.uikit.press_detail = hooks.press_detail;
        hooks.surfaces = has_drawer(&app_worlds);
        hooks.surface_editor = hooks.surfaces && given.editor;
        hooks.canvas_keyboard |= hooks.surface_editor;
        sources.swift(hooks.surface_editor, "surface/swift/SurfaceDraft");
        sources.swift(hooks.surface_editor, "surface/swift/TouchEditor");
        hooks.surface_colours = reloadable || plan.has_surface_colors();
        hooks.shaders = has_shader(&plan);
        hooks.surface_events =
            hooks.surfaces && (reloadable || hooks.canvas_capture || hears_surfaces(&plan));
        sources.swift(
            hooks.focus_pairs && hooks.field && origin.is_none(),
            "focus/FocusPairs",
        );
        let native_input = captured_inputs::add_event_sources(
            &mut sources,
            &plan,
            hooks.field && origin.is_none(),
            reloadable || canvas_field_events,
            hooks.reads_input_rows()
                || own.config.uikit.title_editor
                || own.config.list_selection
                || keys
                || hooks.gesture_commits
                || search
                || own.config.uikit.inline_cancel
                || own.config.composition
                || hooks.paste
                || own.config.selection_events
                || hooks.growing_textarea
                || canvas_field_events
                || hooks.native_views
                || hooks.surface_events
                || image_events.any()
                || own.config.playback.reports()
                || own.config.reader
                || own.config.reveal_results
                || own.config.share_results
                || own.config.url_results
                || own.config.text_ranges
                || own.config.atom_press,
        );
        let markdown = swift_hooks::markdown_source(&plan, textarea, reloadable);
        let main_thread_paint = hooks.box_shadow || hooks.motion || hooks.native_tab_bar;
        let main_thread_host = hooks.reads_native_rows()
            || own.config.list_selection
            || own.config.atom_press
            || flags.scene_admission
            || flags.nav_chrome
            || flags.field_policy
            || media
            || image_events.any();
        let shortcuts = selection::shortcuts(&plan);
        native_hints |= main_thread_host
            || own.config.uniform
            || selection::uikit_native_hints(&plan, origin.is_none() || account)
            || markdown
            || reloadable
            || hooks.needs_native_hints(&plan)
            || own.config.uikit.hatches
            || (dedicated
                && !own.is_core()
                && (shortcuts || own.config.button_hints || own.config.uikit.pointer_titles));
        sources.swift(flags.nav_chrome, "swift/Chrome");
        let bar_select = hooks.select_control && (reloadable || header_controls.select);
        sources.swift(flags.nav_chrome && bar_select, "controls/BarSelect");
        own.config.title_segments = flags.nav_chrome && (reloadable || header_controls.segments);
        sources.swift(own.config.title_segments, "title/TitleSegments");
        sources.swift(
            hooks.radio_segments || own.config.title_segments,
            "controls/RepeatTap",
        );
        let wordmark = flags.nav_chrome && images && (reloadable || header_controls.wordmark);
        sources.swift(wordmark, "title/Wordmark");
        own.config.uikit.title_group =
            flags.nav_chrome && (reloadable || header_controls.title_group);
        sources.swift(own.config.uikit.title_group, "title/TitleGroup");
        let title_view = own.config.uikit.title_group
            || wordmark
            || own.config.title_segments
            || own.config.uikit.leading_titles;
        sources.swift(title_view, "title/TitleView");
        native_hints = hooks.select_native_hints(native_hints, own.config.geometry_observers);
        own.config.uikit.shortcut_rows = !native_hints && shortcuts;
        sources.swift(hooks.alerts, "swift/Dialogs");
        sources.swift(hooks.alerts, "swift/DialogPresentation");
        sources.swift(hooks.alerts, "swift/AlertUpdate");
        hooks.dialog_access_fixture =
            hooks.alerts && simulator_checks && products::is_dialog_fixture(source);
        let paragraphs = enabled(selection::inline_paragraphs);
        typography |= paragraphs
            || selection::typography(&plan)
            || native_hints
            || (own.is_core() && images)
            || account_images;
        let every_row = is_resident || (canvas && hooks.alerts && flags.authored_inert);
        let ((mut header, mut registry), router) = if embedded {
            (
                (String::new(), "import UIKit\n".to_owned()),
                plan.router.is_some(),
            )
        } else if let Some(origin) = &origin {
            selection::swift_origin_registry(&origin.envelope)?
        } else {
            let lists = is_resident || selection::reports(&plan);
            prebuilt::registry(every_row, lists, &bytes)?
        };
        let navigation = router || dynamic_core;
        let late_bar = navigation && (reloadable || selection::late_bar(&plan));
        sources.swift(late_bar, "system-bars/FirstBar");
        sources.swift(
            hooks.native_tab_bar && selection::tab_fade(&plan, navigation, reloadable),
            "tabs/TabFade",
        );
        sources.swift(owner.samples_bands(), "swift/SessionChain");
        let reserved = owner.insets.reserved || owner.reloadable;
        sources.sdk_swift(reserved, "panes/ReservedRegions", &sdk)?;
        let bar_guide = owner.bar_guide || owner.reloadable;
        sources.sdk_swift(bar_guide, "fold/BarGuide", &sdk)?;
        if owner.reports_owners() && navigation {
            sources.push(root().join("apple/swift/ContentOwners.swift"));
            sources.swift(owner.bar_width, "panes/AdjacentBar");
            sources.sdk_swift(owner.sidebar, "panes/TabSidebar", &sdk)?;
            sources.sidebar_delegate(owner.sidebar);
        }
        let mut delivery_header = String::new();
        delivery_json =
            delivery::prepare(app_dir, &mut delivery_header, &mut sources, &own.packages)?;
        delivery_json = delivery::record_ios_needs(
            &bundle,
            delivery_json,
            &plan,
            app_dir,
            &manifest,
            own.config.app_secrets || origin.as_ref().is_some_and(|app| app.account_secrets),
        )?;
        own.config.uikit.delivery_check = delivery_json.is_some();
        own.config.update_refusals = exact_core_plan::host_facts::reads_delivery_refusal(&plan);
        if let Some(archive) = &mut session_archive {
            archive.update_script = ibex_carrier && delivery_json.is_some();
        }
        if let Some((_, message)) =
            delivery::check_ios(&plan, || Ok(own.config.uikit.delivery_check))
        {
            return Err(message.into());
        }
        // Only the account door can share one writer between scenes.
        multiple_scenes = publication::supports_multiple_scenes(&plan)
            && origin.as_ref().is_none_or(|o| o.account.is_some());
        // A header that the bar shows needs a view to hide it in the page.
        let appearance = hooks.select_appearance(
            &plan,
            canvas
                || own.config.uikit.hatches
                || own.config.box_edges
                || dynamic_core
                || main_thread_paint
                || flags.nav_chrome,
            &mut sources,
        );
        sources.swift(
            navigation && appearance && hooks.native_tab_bar,
            "tabs/ListPlace",
        );
        let rounded_clips = enabled(selection::rounded_clips);
        sources.swift(appearance && rounded_clips, "clip/RoundedClip");
        let plan_paints = selection::emits_paint(&plan);
        flags.box_paint = plan_paints || reloadable || hooks.notes_acceptance;
        flags.routed_paint = navigation && (reloadable || plan_paints);
        typography |= canvas;
        // OriginStartup always passes measureStyledText, even for unstyled rows.
        let text_styles = origin.is_some() && !account
            || hooks.field
            || typography
            || selection::text_styles(&plan);
        (hooks.inline_controls, hooks.text_controls) = swift_link::text_sources(
            &mut sources,
            text_styles,
            typography,
            &plan,
            reloadable.then_some(&hooks),
        );
        let request_catalogue = is_resident || {
            let links = selection::required_links(&bytes)?;
            links.requests.is_some() || links.transport.is_some()
        };
        let reports = enabled(selection::reports);
        let scroll = reloadable || selection::native(&plan, "Scroll");
        if let Some(origin) = &origin {
            origin.check_view(text_styles, scroll || reports)?;
        }
        let clock = enabled(selection::clock);
        // Collection openers and wake handlers already lend a live clock.
        let elapsed_only =
            origin.is_none() && !clock && exact_engine_origin::reads_elapsed_clock(&plan);
        selected_inputs = if canvas {
            None
        } else if reloadable {
            Some(CapturedInputs::CLOCK_SHOWN)
        } else {
            captured_inputs::CapturedInputs::for_plan(
                &plan,
                clock,
                scroll || reports,
                companion,
                hooks.needs_shown_input(
                    dialogs.is_some()
                        || own.config.reveal_results
                        || own.config.text_ranges
                        || own.config.share_results
                        || own.config.url_results,
                ),
            )
            .or(elapsed_only.then_some(CapturedInputs {
                clock: false,
                shown: false,
            }))
        };
        // Swift must pass a registry to every general archive, including a literal
        // whose manifest selects captured inputs. Resolve the archive before emitting it.
        catalogue = swift_hooks::scene_catalogue(
            vectors,
            flags.scene_admission,
            native_hints,
            typography,
            images,
        );
        piece = if companion && !is_resident && reports {
            "image_reports"
        } else if vectors && clock && companion {
            "vectors"
        } else if companion {
            swift(clock, "images", "images_shown")
        } else if selected_inputs.is_some() {
            if !clock {
                "shown"
            } else if typography
                && !native_hints
                && origin.is_none()
                && !(own.is_core() || own.is_dynamic_core())
            {
                "images"
            } else {
                "inputs"
            }
        } else if request_catalogue {
            "transport"
        } else if session_archive.is_none()
            && catalogue == "rust"
            && (!dedicated || own.is_record() && origin.is_none() && !ibex_carrier && !app_code)
        {
            own.base_session(&plan)
        } else {
            "session"
        };
        own.register(
            &plan,
            Some(&map),
            navigation,
            images,
            native_hints,
            flags.scene_admission,
            &mut header,
            &mut registry,
        )?;
        if flags.nav_chrome && (reloadable || crate::selection::split_detail_bar(&plan)) {
            registry += r#"@MainActor func toolbarPage(_ scene: Snapshot, _ route: UInt32, _ header: UInt32) -> UInt32 {
  header == 0 ? route : UInt32(exactly: scene.parent(header)) ?? route
}
"#;
        }
        if let Some(folders) =
            capture_folders(&plan, &manifest.json, &app_worlds).map_err(Failure::check)?
        {
            registry += &capture_links(&folders, false);
        }
        let moves = reloadable || crate::selection::block_moves(&plan);
        swift_hooks::link_markdown(
            markdown,
            hooks.field_atoms,
            moves,
            &mut sources,
            &mut header,
        );
        sources.swift(
            textarea && (markdown || hooks.selection_actions),
            "selection/EditMenu",
        );
        if paragraphs {
            registry += include_str!("../../../swift/InlineParagraph.swift");
        }
        swift_link::select_system_bars(&mut sources, &plan, reloadable && native_hints);
        hooks = swift_hooks::SwiftHooks {
            owner,
            text_styles,
            scene_content: navigation || hooks.alerts,
            row_recycle: reports,
            clock,
            worlds: !app_worlds.is_empty(),
            development,
            ibex_carrier,
            app_code,
            app_code_loaded: app_code && simulator && development,
            secret_unlocks: own.config.app_secrets && own.packages.local_auth(),
            rust_queries: own.config.queries.is_some(),
            app_http,
            app_upload,
            app_download,
            app_socket: own.config.app_socket,
            account_view: account,
            local_collection: origin.is_some() && !account,
            account_windows: origin.as_ref().is_some_and(|o| o.account_windows),
            ..hooks
        };
        hooks.configure_window_hosts(
            &plan,
            navigation,
            !embedded
                && navigation
                && canvas_product.is_none()
                && origin.is_none()
                && (selected_inputs.is_none() || own.is_core()),
            text_styles,
            development,
            dynamic_core,
        );
        own.config.uikit.sheet_stops = hooks.sheet_stops;
        own.config.uikit.activities &= declares_activities;
        let worker_engine = !embedded
            && hooks.worker_engine_enabled(
                app_dir,
                own.is_core() && !own.has_companions(),
                own.config.uikit.button_metrics,
                simulator,
            )
            && !is_resident
            && origin.is_none()
            && !main_thread_host
            && !flags.nav_chrome
            && !owner.element_scroll
            && !canvas
            && !companion
            && !own.packages.selected()
            && !own.config.screen_requests()
            && !own.config.uikit.scene_capture
            && own.config.event_streams.is_empty()
            && !commands.requires_direct_session()
            && (!hooks.material || own.config.uikit.button_metrics)
            && !selection::native_hints(&plan)
            && !selection::requires_label_breaks(&plan)
            && dialogs.is_none()
            && selected_inputs.is_some();
        let measure = hooks.alerts && !canvas && origin.is_none() && !worker_engine;
        let sheet = measure && enabled(selection::dialog_sheet);
        let dialog_owner = sheet || measure && enabled(exact_apple_stamp::popovers::has_panel);
        sources.swift(dialog_owner, "swift/DialogOwner");
        own.config.uikit.sheet_return =
            sheet && enabled(|p| selection::has_node(p, exact_schema::NodeType::List));
        if own.config.uikit.sheet_return {
            header += "void *exact_clock_shown_list_anchor(void *, const ExactSceneTarget *);\n\
                       void exact_clock_shown_release_anchor(void *);\n\
                       bool exact_clock_shown_resolve_anchor(void *, const void *, ExactSceneTarget *, double *, bool *, bool *);\n";
            registry += include_str!("../../../swift/SheetReturn.swift");
        }
        if dialog_owner || (owner.reports_owners() && navigation) {
            sources.push(root().join("apple/swift/ControllerSample.swift"));
            let opening = enabled(|p| {
                selection::style_reads(p, |_, _, value| {
                    selection::inset_readers::grouped_section_top(value)
                })
            });
            registry += &format!("\nlet readsFirstSectionTop = {opening}\n");
            sources.sdk_swift(opening, "swift/ControllerBar", &sdk)?;
            sources.swift(owner.samples_bands(), "swift/NativeChain");
        }
        if worker_engine {
            header += swift_hooks::WORKER_ENGINE_C_HEADER;
            sources.push(root().join("apple/worker/CoreTextMeasure.swift"));
        }
        let fixed = own.config.uikit.button_metrics;
        if let Some(buttons) = button_metrics::select(&plan, reloadable && !canvas, fixed) {
            buttons.emit(worker_engine, &mut sources, &mut header, &mut registry);
        }
        let archives = (session_archive, canvas_config);
        own.emit_wall_clock(archives, worker_engine, &mut header, &mut registry);
        own.link_page(
            (&plan, &manifest),
            (worker_engine, is_resident),
            (session_archive, canvas_config, origin.as_ref()),
            (&mut header, &mut registry),
        );
        let activities = session_archive.is_some_and(|archive| archive.activities)
            || canvas_config.is_some_and(|canvas| canvas.activities);
        own.emit_activities(activities, app_dir, &manifest, (&mut header, &mut registry))?;
        if hooks.field && own.config.range_frames {
            let prefix = origin.as_ref().map(origin::Origin::view_prefix);
            let prefix = prefix
                .unwrap_or_else(|| CapturedInputs::session_prefix(selected_inputs, worker_engine));
            range_frames::emit(prefix, &mut header, &mut registry);
            sources.swift(true, "swift/RangeFrames");
        }
        if hooks.slider {
            emit_slider_limits(hooks.slider_limits, companion, &mut header, &mut registry);
        }
        hooks.emit_field_strings(companion, &mut header, &mut registry);
        if own.config.text_language {
            text_language::emit(companion, &mut header, &mut registry);
        }
        hooks.scroll_zoom = scroll && own.config.scroll_zoom;
        if hooks.scroll_zoom {
            scroll_zoom::emit(companion, &mut header, &mut registry);
            sources.swift(true, "scroll/ScrollZoom");
        }
        hover_look::emit_uikit(
            own.config.hover_look,
            own.config.focus_look,
            companion,
            hooks.scene_content,
            &mut sources,
            &mut header,
            &mut registry,
        );
        if own.config.scroll_clip {
            scroll_clip::emit(companion, &mut header, &mut registry);
            sources.swift(true, "clip/ScrollPaint");
        }
        text_size_limit::emit(&hooks, companion, &mut header, &mut registry);
        registry += frame_health;
        if hooks.surfaces && hooks.surface_colours {
            registry += surface::TRAITS;
        }
        own.emit_image_sizes(selected_inputs, worker_engine, &mut header, &mut registry);
        reader::emit(&hooks, selected_inputs, &mut header, &mut registry);
        let captured_inputs = selected_inputs.filter(|_| origin.is_none());
        let captured = captured_inputs.is_some();
        let placement = list_placement::select(&plan, captured, is_resident, &mut sources)?;
        if let Some(selected) = captured_inputs {
            if !app_worlds.is_empty() {
                selected.emit_worlds(hooks.surfaces, &mut header, &mut registry);
            }
            selected.emit_for_host(
                &mut header,
                &mut registry,
                captured_inputs::LinkSelection {
                    motion: hooks.motion,
                    native: own.native_inputs(native_hints, worker_engine),
                    reports,
                    development,
                    inspect: simulator,
                    companion,
                    accessible: hooks.accessibility,
                    navigation,
                    restoration_lookup: hooks.restoration_lookup,
                    back_history: hooks.back_history || own.config.playback.picture,
                    live_routes: hooks.live_routes(),
                    dialog_owner,
                    slot_owner: own.packages.slots,
                    core_in_app: hooks.in_app_abi,
                    styled: text_styles,
                    worker: worker_engine,
                },
                false,
                hooks.state_only_scene,
            );
            if hooks.resizable_split() || hooks.hides_panes() {
                selected.emit_split_width(&mut header, &mut registry);
            }
            if placement {
                list_placement::emit(selected, companion, &mut header, &mut registry);
            }
        }
        sources.swift(
            flags.authored_inert && !hooks.accessibility,
            "accessibility/Accessibility",
        );
        if hooks.test_identifiers {
            if origin.is_some() {
                origin_product::identifiers(&mut header, &mut registry);
            } else if let Some(selected) = selected_inputs {
                selected.emit_identifiers(&mut header, &mut registry, worker_engine);
            }
        }
        let style = if text_styles { "_styled" } else { "" };
        let mut create = match selected_inputs {
            _ if is_resident => format!("exact_host{style}_session"),
            Some(_) => {
                let prefix = CapturedInputs::publisher(companion);
                let scroll = if scroll || reports { "_inputs" } else { "" };
                format!("{prefix}create{style}{scroll}")
            }
            None => format!("exact_session_create{style}"),
        };
        let origin_prefix = origin.as_ref().map(origin::Origin::view_prefix);
        if let Some(prefix) = origin_prefix {
            let host = origin::HostCalls::of(
                native_input,
                native_hints,
                development && observed,
                hooks.state_only_scene,
            );
            host.bind(prefix, &mut header, &mut registry);
        }
        if let Some(mut dialogs) = dialogs {
            dialogs.prefix = origin_prefix.unwrap_or(dialogs.prefix);
            dialogs.emit(&mut create, &mut header, &mut registry, is_resident);
        }
        if hooks.list_acceptance {
            fs::write(bundle.join("fixtures.json"), list_fixtures(app_dir)?)
                .map_err(|e| e.to_string())?;
        }
        hooks.source_pictures = plan.has_pictures() || reloadable && transport;
        hooks.attach_image_sources(&mut sources, &own.config);
        let (measure_type, measure) = swift_hooks::measurement(text_styles);
        if !is_resident && captured && !worker_engine {
            header += &format!(
                "void *{create}(const uint8_t *, size_t, uint64_t, float, float, float, {measure_type}, void *);\n"
            );
        }
        match canvas_config {
            Some(canvas) => canvas.emit_clock(&mut header, &mut registry),
            None if origin.is_some() => {
                origin_product::startup(
                    &mut header,
                    &mut registry,
                    &mut sources,
                    options,
                    clock,
                    probe,
                    origin.as_ref().and_then(origin::Origin::signs_in),
                );
            }
            None if worker_engine => {
                registry += "func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { ";
                if own.config.uikit.grouped_rows {
                    registry += "_ = groupedSeparatorEnd; ";
                }
                registry += "return exact_worker_create_styled_ctx_inputs(b, n, id, w, h, font, createWorkerCoreTextContext, dropWorkerCoreTextContext, measureWorkerCoreText, appLinks(openAtCreation)) }\n";
            }
            None => registry += &swift_hooks::create_app_session(&create, measure, is_resident),
        }
        hooks.heading = navigation || selection::heading(&plan);
        let has_buttons = hooks.button || selection::native(&plan, "Pressable");
        let has_controls = hooks.inline_controls || hooks.text_controls || hooks.control_label;
        hooks.scroll_touch = scroll && (has_buttons || hooks.hrefs || has_controls);
        if has_buttons && !hooks.accessibility {
            registry += "@inline(__always) func hasButtonCaptions(_: Snapshot) -> Bool { true }\n";
        }
        if reports {
            sources.group("swift", &["Reports", "RowRecycle"]);
        }
        sources.swift(clock, "swift/Wake");
        sources.swift(
            hooks.button
                || hooks.field
                || hooks.field_decorations
                || hooks.select_control
                || hooks.colour_scopes
                || hooks.hrefs
                || hooks.window_tint,
            "swift/Control",
        );
        sources.swift(hooks.button, "swift/ButtonCaption");
        sources.swift(hooks.button, "swift/Button");
        sharing::emit(
            selected_inputs,
            sharing::Commands {
                origin: origin_prefix,
                companion,
                reveal: owner.element_scroll,
                scheme: (scheme || reloadable) && !canvas && origin.is_none(),
                ..commands
            },
            &mut sources,
            &mut header,
            &mut registry,
        );
        if hooks.field {
            sources.swift(own.config.field_length, "controls/FieldLength");
            let refuses = own.config.field_length || enabled(selection::field_refuses);
            sources.swift(refuses, "controls/FieldPaste");
            sources.swift(refuses, "controls/FieldLimit");
            sources.swift(own.config.field_graphemes, "controls/FieldGraphemes");
            captured_inputs::emit_field_entries(
                &mut sources,
                &mut header,
                &mut registry,
                captured_inputs::FieldEntries {
                    origin: origin_prefix,
                    canvas,
                    selected: selected_inputs,
                    companion,
                    submit: field_submit,
                    number: own.config.uikit.number_field,
                    next: enabled(selection::next_on_pad),
                    prompt_return: hooks.alerts
                        && hooks.alert_default
                        && (reloadable || flags.prompt_fields),
                    completion: enabled(selection::field_completion),
                    image_queue_probe: simulator
                        && matches!(action, BuildAction::LinkImageFieldProbe),
                    commands: commands.field_drain,
                    autofocus: enabled(selection::autofocus),
                    secure: canvas_config.map_or_else(
                        || reloadable || selection::secure_field_text(&plan),
                        |product| product.secure_field,
                    ),
                    shown: captured_inputs.is_some_and(|s| s.shown) || canvas_field_events,
                },
            );
        }
        captured_inputs::emit_session_installers(
            &mut header,
            &mut registry,
            swift(canvas, "exact_canvas_", CapturedInputs::publisher(false)),
            is_resident && !canvas,
            [
                // An account app is refused if it needs more of the policy than the limit, and its
                // archive has no installer.
                flags.field_policy && origin.is_none(),
                field_submit,
                keys,
                hooks.hover && hover_look::link_input(&plan, reloadable, &mut sources),
                hooks.gesture_commits && origin.is_none(),
            ],
            elapsed_only.then_some(swift(worker_engine, "worker", "session")),
        );
        sources.swift(hooks.field_keys, "keyboard/FieldKeys");
        sources.swift(
            hooks.field_keys && hooks.key_releases,
            "keyboard/KeyRelease",
        );
        sources.swift(key_surface, "keyboard/KeySurface");
        if separator_keys {
            registry += selection::separator_base(key_surface);
        }
        sources.swift(key_canvas, "keyboard/KeyCanvas");
        sources.focus(key_surface);
        let character = reloadable || plan.names_character();
        swift_link::context_sources(&mut sources, &hooks, character, own.is_tier2());
        hooks.add_field_checks(&mut sources, commands.selection_results, native_input);
        let large = scroll && hooks.viewport && enabled(selection::large_titles);
        sources.swift(large, "swift/LargeTitle");
        sources.swift(hooks.scroll_touch, "swift/ScrollTouch");
        sources.swift(hooks.scroll_touch && hooks.button, "swift/ScrollButton");
        sources.swift(hooks.group_opacity, "shadow/GroupOpacity");
        sources.swift(hooks.group_opacity && hooks.motion, "motion/GroupedMotion");
        sources.swift(hooks.heading, "swift/Heading");
        hooks.accessibility_acceptance =
            hooks.accessibility && development && (accessibility_fixture || is_resident && !canvas);
        sources.swift(hooks.access_options, "accessibility/AccessOptions");
        hooks.attach_accessibility(&out, &plan, (images, reloadable), &mut sources)?;
        hooks.scroll_policy(
            &plan,
            flags.back_guards || hooks.snap,
            &mut sources,
            &mut registry,
        );
        if app_http && (ibex_carrier || !app_code) {
            registry += http_reader_link(!own.config.data_actor.is_empty());
        }
        hooks.attach_optional_bridges(
            app_dir,
            simulator,
            &plan,
            reloadable || own.config.uikit.delivery_check || origin.is_some(),
            &mut header,
            &mut sources,
        );
        own.config.ibex_carrier = ibex_carrier;
        header += &delivery_header;
        own.select_plan_updates(
            own.config.uikit.delivery_check || is_resident,
            app_bytecode.as_deref(),
        );
        auth = auth::prepare(&manifest, &mut header, &mut sources)?;
        sources.swift(hooks.test_identifiers, "accessibility/TestIdentifiers");
        let ordinary_resident = resident.is_some_and(|recipe| !recipe.kind.draws());
        hooks = swift_hooks::SwiftHooks {
            appearance,
            typography,
            field_input: flags.field_input || resident.is_some_and(|recipe| recipe.kind.draws()),
            textarea,
            markdown,
            vectors,
            image_companion: companion,
            app_modules: own.packages.calls,
            background_calls: own.packages.background_calls,
            scroll_only_automation_seed: matches!(
                action,
                BuildAction::LinkScrollOnlyAutomationSeed
            ),
            worker_engine,
            scroll,
            fold_env,
            captured_shown: ordinary_resident || captured_inputs.is_some_and(|s| s.shown),
            captured_clock: ordinary_resident
                || canvas_config.is_some_and(|c| c.clock)
                || captured_inputs.is_some_and(|s| s.clock),
            frame_timers: enabled(selection::frame_timers),
            world_selector: world_surface_selector(&plan, default_world)
                + &drawn_selector(&app_worlds),
            contact_surfaces: contact_surfaces.clone().into_iter().collect(),
            canvas_field_events,
            observation: simulator_checks || hooks.notes_acceptance,
            simulator_nav_walk: simulator_checks && navigation && !is_resident,
            vector_acceptance,
            canvas_acceptance: canvas_product.is_some_and(|product| simulator && product.fixture),
            tier2_stress_lab: own.has_tier2_stress_lab(),
            delivery: delivery::hooks(&delivery_json, &origin, probe),
            auth: auth.as_deref().map(auth::hooks),
            ..hooks
        };
        hooks.icon_items = exact_apple_stamp::plist::ios_info_keys(&manifest.json)?
            .keys()
            .any(|key| key.starts_with("UIApplicationShortcutItems"));
        hooks.prepare_background(
            &identifier,
            &manifest,
            &plan,
            app_bytecode.as_deref(),
            own.packages.launches(),
        )?;
        if app_http && !hooks.background_tasks.is_empty() {
            header += http_links::WAKE_HTTP_HEADER;
            sources.swift(true, "background/WakeHTTP");
        }
        hooks.select_image_readers(&plan, reloadable);
        hooks.link_images(
            &own.config,
            flags.scene_admission,
            account_images,
            &mut header,
            &mut registry,
        )?;
        keyboard_host = hooks.keyboard_host();
        sources.swift(
            keyboard_host && enabled(selection::keyboard_drag),
            "keyboard/KeyboardDrag",
        );
        hooks.select_editors(search && origin.is_none(), keyboard_host, &mut sources);
        hooks.select_plan_chrome(
            &mut registry,
            &mut sources,
            &plan,
            &mut own.config,
            flags.nav_chrome,
            reloadable,
        );
        hooks.select_list_paint(&plan, dynamic_core || ordinary_resident, &mut sources);
        sources.element_actions();
        let sandbox = simulator || development;
        own.packages.link_notifications(
            sandbox,
            &plan,
            manifest.json["quiet_push_when_shown"] == true,
            hooks.window_host,
            &mut registry,
            &mut sources,
        );
        push_answers::link(&manifest, &identifier, &mut registry, &mut sources)?;
        sources.applier_sources(&hooks, app == "notes");
        if own.phone {
            reject_if!(worker_engine || piece != "inputs" => "Phone saves require the direct clock and shown-input session.");
            sources.swift(true, "phone/PhoneSaves");
            header += "bool exact_phone_save(void *, const uint8_t *, size_t, const uint8_t *, size_t);\n";
        }
        if hooks.checks_script() {
            header += "bool exact_ibex_update_loads(const uint8_t *, size_t, uint8_t *, size_t);\n";
        }
        hooks.link_control_focus(&mut sources, &mut header, &mut registry);
        hooks.emit(&mut registry);
        if origin.as_ref().is_some_and(|o| o.archive.widget_values) {
            header.push_str("int32_t exact_origin_view_widget_values(void *, const uint8_t *, size_t, const uint8_t **, size_t *);\n");
            registry
                .push_str("let exact_session_widget_values = exact_origin_view_widget_values\n");
        }
        own.link_companions(app_dir, &manifest, &plan, &mut registry, &mut sources)?;
        let haptic_commands = own.select_haptic_commands(&plan, &hooks);
        let prefix = haptics::action_prefix(origin.as_ref(), selected_inputs, worker_engine);
        if own.config.uikit.delivery_check {
            if worker_engine || canvas {
                header += "size_t exact_apple_check_update(const uint8_t *, size_t, const uint8_t *, size_t, uint8_t *, size_t);\n";
                let kinds = if canvas {
                    exact_core_link::kinds(&plan)?.join(" ")
                } else {
                    String::new()
                };
                registry += &format!("private let deliveryCanvasKinds = {kinds:?}\n");
            }
            own.config.link_checks(prefix, &mut header, &mut registry);
        }
        hooks.select_foreground_blur(&plan, reloadable, &mut registry, &mut sources);
        if own.config.clipboard_writer {
            clipboard::link(
                prefix,
                own.config.copy_image,
                &mut header,
                &mut registry,
                &mut sources,
            );
        }
        own.link_intersections(&mut registry, worker_engine);
        own.link_screen_requests(prefix, &mut header, &mut registry, &mut sources)?;
        own.link_streams(
            if account {
                "exact_account_view_"
            } else {
                prefix
            },
            &mut header,
            &mut registry,
            &mut sources,
        );
        own.link_sounds(
            prefix,
            &plan,
            &manifest.json,
            &mut header,
            &mut registry,
            &mut sources,
        );
        let press_feedback = haptics::link_press(&plan, reloadable, &mut registry, &mut sources);
        haptics.link(
            haptic_commands.then_some(prefix),
            press_feedback || hooks.gesture_cues || !app_worlds.is_empty(),
            &mut header,
            &mut registry,
            &mut sources,
        );
        let transport = account_origin::transport(transport, origin.as_ref());
        let launch_transport = transport::should_link(transport, reloadable, &plan);
        let live_reads = reloadable || plan.has_live_sources();
        let account_live = live_reads && account;
        sources.swift(
            origin.as_ref().is_some_and(|o| !o.account_actor.is_empty())
                && super::app_http(app_bytecode.as_deref()),
            "account-origin/swift/ActorHTTP",
        );
        sources.swift(account_live, "transport/ReplyProtocol");
        sources.swift(account_live, "account-origin/swift/AccountOriginProtocol");
        if hooks.source_pictures {
            images::link_source_pictures(&mut header, &mut registry, false, images, account);
        }
        launch_marks = development && launch_transport;
        if !embedded {
            registry += &swift_hooks::launch_hooks(
                launch_marks,
                audit_launch.is_some(),
                launch_transport,
                origin.as_ref().is_some_and(|o| o.account.is_none()) && simulator_checks,
                simulator_checks,
            );
        }
        if let Some(target) = app_target {
            share_target::link(&target.json, &identifier, &mut registry, &mut sources);
        }
        registry += world::motion_stub(&app_worlds);
        motion::link(
            &hooks,
            &own.config,
            companion,
            &mut header,
            &mut registry,
            &mut sources,
        );
        fs::write(out.join("Links.h"), header).map_err(|e| e.to_string())?;
        fs::write(out.join("Links.swift"), registry).map_err(|e| e.to_string())?;
        sources.push(out.join("Links.swift"));
        let headers = own.scene_headers(
            flags.scene_admission,
            vectors,
            native_hints,
            typography,
            images || companion,
        );
        scene_headers::write(&out, headers, own.is_tier2(), &hooks, &mut sources)?;
        sources.extend(appliers.map(|file| root().join("apple").join(file)));
        hooks.attach_window_sources(&mut sources);
        link_moments(&out, &mut sources).map_err(|e| e.to_string())?;
        if let BuildAction::Embed { swift, .. } = action {
            swift.finish(&out, &own, &hooks, &flags, captured_inputs, sources)?;
            return Ok(None);
        }
        if development {
            let origin = origin.as_ref();
            publication::stage_tables(&bundle, app_dir, &map, &bytes, origin, is_resident)?;
        }
        images::refresh_assets(
            &bundle,
            app_dir,
            (&plan, &map),
            images
                || canvas
                || media
                || own.config.sounds
                || !hooks.app_fonts.is_empty()
                || images::declared(&manifest)
                || own.packages.writes_clipboard_image()
                || selection::drag_assets(&plan)
                || exact_module_schema::local::maps::has_layers(&plan),
        )?;
        given.omit_shader_sources(&bundle)?;
        haptics.stage(&bundle)?;
        publication::stage_font_stacks(&bundle, &plan)?;
        delivery::stage_bundle_assets(
            &bundle,
            delivery_json.as_deref(),
            origin.as_ref(),
            &bytes,
            app_bytecode.as_deref(),
            own.config.event_streams.is_empty(),
        )?;
        if app == "notes" {
            fs::write(bundle.join("fixtures.json"), "[]").map_err(|e| e.to_string())?;
        }
        if simulator_dev && own.packages.selected() && !own.packages.can_reuse_host() && !hooks.sdui
        {
            cache = out.parent().map(Path::to_owned);
            jobs = own.packages.simulator_jobs(&out, &manifest.id)?;
        }
        #[cfg(test)]
        if let BuildAction::ListSwift(_, linked) = action {
            own.mark(&mut sources);
            linked.record(&sources, &hooks, &flags, &own)?;
            return Ok(None);
        }
        if launch_transport {
            let carrier_prefix = if worker_engine {
                Some("exact_worker_")
            } else {
                selected_inputs.map(captured_inputs::CapturedInputs::prefix)
            };
            transport::select(
                cache.as_deref().unwrap_or(&out),
                jobs.as_ref().map_or(&out, |j| &j.transport),
                &sdk,
                &triple,
                development,
                carrier_prefix,
                live_reads,
                hooks.source_pictures,
                &mut sources,
            )?;
        }
        hooks
    } else {
        sources.push(root().join("apple/swift/Reference.swift"));
        swift_hooks::SwiftHooks::without_a_plan(typography, native_hints, is_resident)
    };
    publication::add_launch_sources(&mut sources, &out, options, launch_marks, audit_launch)?;
    let keeps = simulator_dev && matches!(action, BuildAction::LinkPath { core: true, .. });
    let drawing = (&app_worlds, &given);
    let target = (!compile_only).then(|| catalogue::target(simulator));
    let keep_world = keeps && own.packages.selected();
    let packages = keeps
        .then(|| linked::packages(&mut own.packages, app_dir, &out))
        .transpose()?;
    let result = linked::compile_and_link(
        &swift_link::SwiftLinkInputs {
            share_code: share_code.as_ref(),
            flags,
            shared_host,
            manifest: &manifest,
            app,
            app_dir,
            out: &out,
            bundle: &bundle,
            executable: &executable,
            names: &names,
            identifier: &identifier,
            versions,
            sdk_name,
            sdk: &sdk,
            triple: &triple,
            minimum_os: &minimum_os,
            swift_cache_root: cache.as_deref().unwrap_or(&out),
            combined_simulator: simulator_dev && cache.is_some(),
            jobs: jobs.as_ref(),
            archive_root: &archive_root,
            options,
            platform,
            flavor,
            compile_only,
            unused,
            observed,
            launch_marks,
            launch_link,
            multiple_scenes,
            resident,
            canvas_product,
            origin: origin.as_ref(),
            probe,
            selected_inputs,
            app_worlds: &app_worlds,
            world_archive: world::prepare(app_dir, drawing, &out, target, keep_world)?,
            uniform: own.uniform_archive(
                &out,
                options,
                (&catalogue, target, piece),
                &minimum_os,
            )?,
            two_contacts: !contact_surfaces.is_empty(),
            delivery_json: delivery_json.as_deref(),
            auth: auth.as_deref(),
            own: &own,
            hooks,
            keyboard_host,
            session_archive,
            catalogue: &catalogue,
            piece,
        },
        sources,
        action,
        packages,
    )?;
    if let (Some(stage), Some(_)) = (stage, &result) {
        let record = stage.path().join("product.json");
        exact_native_cache::publish(stage, &[(&bundle, &out), (&record, &out)], None, |_| Ok(()))?;
    }
    Ok(result)
}
