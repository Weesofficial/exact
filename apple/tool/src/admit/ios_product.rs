use super::*;

/// What a passed check says about `apple.permissions`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PurposeAdvice {
    /// The keys that no selected provider writes to `Info.plist`.
    pub unused: Vec<String>,
    /// The fields that [`local::Packages::short_purposes`] names, with its messages.
    pub short: Vec<(String, String)>,
}

/// Only a checked account partition has a door to fill stream headers.
pub fn check_ios_product(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
    account: bool,
    check_links: bool,
    release: bool,
) -> Result<PurposeAdvice, Vec<IosAdmissionRefusal>> {
    let app_error = |key, message, guidance| IosAdmissionRefusal {
        key,
        message,
        guidance,
        ..Default::default()
    };
    let manifest = contract::Manifest::read(app_dir).map_err(|message| {
        vec![app_error(
            None,
            message,
            Some("repair app.json before checking iOS".into()),
        )]
    })?;
    let manifest = manifest.for_ios();
    let mut refusals = Vec::new();
    if let Err(message) = fresh_entry(plan, &manifest.json) {
        refusals.push(app_error(
            Some("start_url".into()),
            message,
            Some("use a path declared in the app's routes".into()),
        ));
    }
    if let Err(message) = build::haptics::Patterns::for_plan(app_dir, &manifest.json, plan) {
        refusals.push(app_error(
            Some("apple.haptics".into()),
            message,
            Some("check the cue and bundle-relative resource paths in app.json".into()),
        ));
    }
    let tier2 = !is_origin && selection::needs_tier2_text(plan);
    match build::check_worlds(app_dir, &manifest.json) {
        Ok((mut rows, _)) => {
            match build::apple_shaders(plan, app_dir, !is_origin) {
                Ok(shaders) => rows.extend(shaders.rows()),
                Err(why) => refusals.push(app_error(Some("shader".into()), why, None)),
            }
            if let Err(message) = build::capture_folders(plan, &manifest.json, &rows) {
                refusals.push(app_error(
                    Some("command.captureScreenshot".into()),
                    message,
                    None,
                ));
            }
            refusals.extend(
                build::canvas_refusals(plan, &rows)
                    .into_iter()
                    .map(|message| app_error(Some("surfaces".into()), message, None)),
            );
        }
        Err(finding) => {
            let mut error = app_error(finding.actual, finding.message, finding.expected);
            error.range = finding.range;
            refusals.push(error);
        }
    }
    if let Err(message) = build::queries::ios(app_dir, &manifest, plan, is_origin) {
        refusals.push(app_error(Some("rust.module.package".into()), message, None));
    }
    let has_world = build::draws_with_gpu(&manifest, plan);
    let canvas = !has_world && selection::app_drawers_requested(plan, app_dir, false);
    if let Err(message) = build::app_code::check_ios(app_dir, plan, &manifest, is_origin, canvas) {
        let key = build::app_code::file_name_in(app_dir).to_owned();
        refusals.push(app_error(Some(key), message, None));
    }
    let standalone = !is_origin && !canvas && !has_world;
    if release || !standalone || build::widgets::alarms::other_widgets(&manifest) {
        if let Err(message) = classify::alarm_countdown(app_dir, plan, false) {
            refusals.push(app_error(Some("local/alarms".into()), message, None));
        }
    }
    if let Err(message) = build::widgets::check(&manifest, plan, standalone) {
        refusals.push(app_error(Some("controls".into()), message, None));
    }
    if let Err(error) = build::widgets::own::check(app_dir, &manifest) {
        refusals.push(app_error(
            Some("widgetBundle".into()),
            error.to_string(),
            None,
        ));
    }
    let shares = (!is_origin || account) && !canvas && !has_world;
    if let Err(message) = build::share_target::check(&manifest.json, plan, shares) {
        refusals.push(app_error(Some("share_target".into()), message, None));
    }
    if let Err(message) = manifest.admit_data_actor(shares, !release) {
        refusals.push(app_error(Some("dataActor".into()), message, None));
    }
    let stream =
        build::streams::ios_refusal(&manifest, plan, standalone, shares && account, release);
    refusals.extend(stream);
    if let Err(message) = build::clipboard::select(plan, &manifest.json, standalone) {
        let key = if exact_core_plan::copy_image_required(plan) {
            "command.copyImage"
        } else {
            "command.copyText"
        };
        refusals.push(app_error(Some(key.into()), message, None));
    }
    if let Some((key, message)) =
        build::delivery::check_ios(plan, || build::delivery::configured(app_dir))
    {
        refusals.push(app_error(Some(key.into()), message, None));
    }
    let mut check = |refusal: Option<(&str, &str)>| {
        if let Some((key, message)) = refusal {
            refusals.push(app_error(Some(key.into()), message.into(), None));
        }
    };
    if has_world && exact_core_plan::show_file_required(plan) {
        check(Some(build::sharing::SHOW_FILE));
    }
    check(build::sharing::command_refusal(plan, canvas, is_origin));
    if selection::tab_targets(plan).any(|id| {
        last_prop(plan, &plan.node(id), PropId::DropAccept)
            .and_then(|b| b.direct_text(plan))
            .is_some_and(|t| t != "x-exact/file" && exact_core_plan::file_drop_filter(t))
    }) {
        check(Some(("dropAccept", "Put the file filter on a view. A native iOS tab takes only a local type such as `x-exact/card`.")));
    }
    if !standalone {
        check(classify::unlinked_list_strip(plan));
    }
    if canvas || is_origin {
        check(selection::unlinked_file_drops(plan));
        check(classify::unlinked_list_placement(plan));
    }
    if canvas {
        if let Err(message) = uikit_motion(plan, canvas) {
            check(Some(("animation", message)));
        }
        for refusal in selection::canvas_traits(plan) {
            check(Some(refusal));
        }
    }
    if canvas || has_world {
        check(classify::unlinked_list_pins(plan));
        check(classify::unlinked_list_selection(plan));
        check(classify::unlinked_geometry(plan));
    }
    if standalone && tier2 {
        check(classify::tier2_atom_faces(plan));
    }
    if !standalone {
        match classify::local_push_registration(app_dir, &manifest, plan) {
            Ok(true) => check(Some(("grants", "A module with `requires notifications.push` needs a standalone iOS app. Remove the requirement or build without collections, Canvas or a world."))),
            Err(message) => check(Some(("packages", &message))),
            Ok(false) => {}
        }
        if manifest.maps_spotlight() {
            check(Some(("grants", "app.spotlight needs a standalone iOS app. Remove the provider or build without collections, Canvas or a world.")));
        }
        check(classify::unlinked_wakelock(plan));
        check(classify::unlinked_brightness(plan));
        check(classify::unlinked_scene_capture(plan));
        check(classify::unlinked_sounds(plan));
        check(classify::unlinked_field_decorations(plan));
        check(classify::unlinked_atom_faces(plan));
        check(classify::unlinked_orientationlock(plan));
        check(classify::unlinked_pane_choice(plan));
        check(classify::unlinked_sidebar(plan));
        check(classify::unlinked_reader(plan));
    }
    if is_origin {
        refusals.extend(
            exact_module_schema::local::standalone_ios_refusals(plan)
                .map(|(message, fix)| app_error(Some("modules.send".into()), message, Some(fix))),
        );
    }
    let session = match (is_origin, account) {
        (true, true) => Some(Unlinked::AccountCollection),
        (true, false) => Some(Unlinked::Collection),
        _ => canvas.then_some(Unlinked::Drawers),
    };
    refusals.extend(
        session
            .into_iter()
            .flat_map(|session| unlinked_providers(plan, &manifest, session)),
    );
    if let Some((node, message)) = build::button_metrics::target_error(plan, &manifest) {
        let binding = plan
            .node(node)
            .bindings
            .iter()
            .find(|&id| exact_core_plan::button_size_binding(&plan.binding(id)));
        refusals.push(IosAdmissionRefusal {
            nodes: vec![node],
            binding,
            key: Some("style.control_size".into()),
            message: message.into(),
            guidance: Some(message.into()),
            ..Default::default()
        });
    }
    if exact_core_plan::opens_find(plan) && !exact_core_link::reader::selected(plan) {
        refusals.push(app_error(
            Some("command.openFind".into()),
            "On iOS, `openFind` needs an `iframe` in the app.".into(),
            Some("Add an `iframe` with the requested id or remove `openFind`.".into()),
        ));
    }
    if standalone {
        if let Err(message) = build::reader::uikit_documents(plan, app_dir) {
            let nodes = plan.nodes.iter().enumerate();
            let frames = nodes.filter(|(_, n)| n.node_type == NodeType::WebView as u8);
            refusals.push(IosAdmissionRefusal {
                // The message speaks of one of them.
                nodes: match frames.map(|(id, _)| NodesId(id as u32)).collect::<Vec<_>>() {
                    one if one.len() == 1 => one,
                    _ => Vec::new(),
                },
                key: Some("host.ios.unpresented-iframe".into()),
                message,
                guidance: Some(FRAME_HINT.into()),
                ..Default::default()
            });
        }
    }
    refusals.extend(paste_refusals(plan, canvas, is_origin));
    refusals.extend(inspect_scene(plan, canvas, has_world).refusals);
    if selection::has_node(plan, NodeType::Svg) {
        let (_, vector_refusals) = exact_vector::lower::lower_plan(plan, None);
        refusals.extend(
            vector_refusals
                .into_iter()
                .map(|issue| IosAdmissionRefusal {
                    key: Some("host.ios.vector".into()),
                    message: format!("UIKit cannot draw {}", issue.what),
                    guidance: Some(issue.fix),
                    nodes: vec![NodesId(issue.site)],
                    binding: issue.binding,
                    ..Default::default()
                }),
        );
    }
    let styles = selection::style_refusals_for_product(plan, tier2, canvas);
    let mut styles: BTreeSet<_> = styles.into_iter().collect();
    if is_origin {
        // An origin product links no Tier-2 renderer, so its build refuses each promotion.
        let promotions = selection::tier2_text_promotions(plan);
        styles.extend(promotions.iter().map(|p| (p.node, p.property)));
    }
    for (site, name) in styles {
        let action = touch_action_refusal(plan, site, name);
        let touch_binding = action.as_ref().map(|&(id, _)| id);
        let style = match name {
            "content_transition" => "-exact-content-transition".into(),
            _ => name.replace('_', "-"),
        };
        let binding = touch_binding.or_else(|| style_binding(plan, site, name));
        refusals.push(IosAdmissionRefusal {
            nodes: binding.map(|_| NodesId(site)).into_iter().collect(),
            binding,
            key: Some(format!("host.ios.node.{site}.style.{name}")),
            message: match action {
                Some((_, message)) => message,
                None if binding.is_some() => format!("UIKit cannot present `{style}` here"),
                None => format!("UIKit cannot present `{style}` on plan node {site}"),
            },
            guidance: Some(match name {
                _ if touch_binding.is_some() => TOUCH_ACTION_HINT.into(),
                _ if name.ends_with("DragFor") => format!("Give {name} one literal ancestor id and bind its release action on the handle. A photo also needs transformgeometry and a clipping parent."),
                "rotate" | "rotate_axis" | "layout_transition" if canvas => {
                    let attr = if name == "layout_transition" { "-exact-layout-transition" } else { "rotate" };
                    format!("Remove {attr} from this node or use a product without a Canvas drawer.")
                }
                "rotate" | "rotate_axis" => ROTATION_HINT.into(),
                "transition" => {
                    transition_guidance(plan, binding.map(|id| plan.binding(id)).into_iter())
                }
                "transform_origin" => SCALE_ORIGIN_HINT.into(),
                "content_transition" => exact_apple_stamp::classify::NUMERIC_HINT.into(),
                "overflow_wrap" => WRAP_HINT.into(),
                _ => format!("remove `{style}` from this node"),
            }),
            ..Default::default()
        });
    }
    let mut advice = PurposeAdvice {
        unused: manifest.json["apple"]["permissions"]
            .as_object()
            .map(|entries| entries.keys().cloned().collect())
            .unwrap_or_default(),
        short: Vec::new(),
    };
    let mut requests = local::legacy_requests(plan, exact_module_schema::Target::Ios);
    if is_origin {
        requests.uses.clear();
    }
    let first_mode = refusals.len();
    refusals.extend(
        modules::refused_background_modes(&manifest.json).map(|(index, message)| {
            let entry = format!("/host/ios/backgroundModes/{index}");
            IosAdmissionRefusal {
                range: build::manifest_range(app_dir, &entry),
                ..app_error(Some("host.ios.backgroundModes".into()), message, None)
            }
        }),
    );
    // The checks below name the first refused mode again, after their other findings.
    let named = refusals.get(first_mode).map(|r| r.message.clone());
    let is_new = |message: &String| named.as_ref() != Some(message);
    let background = modules::requests_background_audio(&manifest.json);
    // `playback` stops at the background mode of a shared player.
    if background && !standalone {
        refusals.extend(
            classify::unlinked_video_poster(plan)
                .into_iter()
                .chain(classify::unlinked_automatic_picture(plan))
                .map(|(key, m)| app_error(Some(key.into()), m.into(), Some(m.into()))),
        );
    }
    let mode_error = match playback(plan, &manifest.json, standalone) {
        Err((_, message)) if background => Some(message.to_owned()),
        Err((key, message)) => {
            refusals.push(app_error(
                Some(key.into()),
                message.into(),
                Some(message.into()),
            ));
            None
        }
        Ok(elements) if background => modules::ios_background_audio(
            &manifest.json,
            modules::provider_ids(plan),
            elements.audio || elements.video_policy || elements.picture,
        )
        .err(),
        Ok(_) => None,
    }
    .filter(is_new);
    let info_keys = exact_apple_stamp::plist::ios_info_keys(&manifest.json);
    let invalid = [
        ("host.ios.backgroundModes", mode_error),
        ("host.ios.infoPlist", info_keys.err()),
    ];
    if invalid.iter().any(|(_, message)| message.is_some()) {
        for (key, message) in invalid {
            refusals.extend(message.map(|m| app_error(Some(key.into()), m, None)));
        }
        // Package resolution would report the invalid setting again. Check links
        // with the same provider declarations as the iOS build plan.
        if let Err(message) = classify::check_protocols(app_dir, &manifest, plan) {
            refusals.push(app_error(Some("protocol_handlers".into()), message, None));
        }
    } else if build::widgets::own::product(&manifest).is_some()
        || !requests.hatches.is_empty()
        || !requests.uses.is_empty()
        || manifest.json.get("protocol_handlers").is_some()
        || manifest.json["share_target"]["claim"] == "acknowledged"
        || (!is_origin
            && (link::plan_uses_native_views(plan)
                || local::has_calls(plan)
                || local::has_views(plan)))
    {
        match local::check_with_requests(
            plan,
            app_dir,
            exact_module_schema::Target::Ios,
            requests,
            None,
        ) {
            Ok(mut packages) => {
                if let Err(message) = build::widgets::check_shortcuts(
                    &build::activities::for_plan(&manifest, plan, is_origin),
                    plan,
                    &packages,
                ) {
                    refusals.push(app_error(Some("packages".into()), message, None));
                }
                if let Err(message) = packages.check_widget_product(&manifest) {
                    refusals.push(app_error(
                        Some("widgetBundle.product".into()),
                        message,
                        None,
                    ));
                }
                if let Err(message) = packages.select_share_claim(plan, &manifest.json, is_origin) {
                    refusals.push(app_error(Some("share_target.claim".into()), message, None));
                }
                advice
                    .unused
                    .retain(|key| !packages.purposes.contains_key(key));
                advice.short = packages.short_purposes();
                if packages.has_hatches() && !standalone {
                    refusals.push(app_error(
                        Some("host.ios.hatches.standalone".into()),
                        "UIKit element hatches require a standalone UIKit app".into(),
                        Some(
                            "remove `modules/apple/*.swift` hatches or build a standalone UIKit app"
                                .into(),
                        ),
                    ));
                }
            }
            Err(errors) => {
                let errors = errors.into_iter().filter(|error| is_new(&error.message));
                refusals.extend(errors.map(IosAdmissionRefusal::from));
            }
        }
    } else if let Err(message) = modules::check_ios_background(&manifest.json, &BTreeSet::new())
        .and_then(|()| modules::ios_remote_notification(&manifest.json, plan))
    {
        if is_new(&message) {
            refusals.push(app_error(None, message, None));
        }
    }
    if standalone && !check_links {
        if let Err(message) = link::check_decorations(plan, exact_core_plan::AdmissionHost::UIKit) {
            refusals.push(app_error(Some("prop.decorations".into()), message, None));
        }
        if let Err(message) = link::check_atoms(plan) {
            refusals.push(app_error(Some("prop.atomFaces".into()), message, None));
        }
    }
    return_if!(is_origin || !check_links => refusals.is_empty().then_some(advice).ok_or(refusals));
    let images = build::images::uses_images(plan) || selection::native(plan, "Svg");
    let scene_admission = selection::native(plan, "Head")
        || selection::landmarks(plan)
        || selection::colour_scopes(plan)
        || link::plan_uses_set_scheme(plan);
    // Preflight discards the generated tables. The shared selector covers
    // every presenter that the linker requires on UIKit.
    let native_hints = scene_admission
        || selection::native_hints(plan)
        || classify::unlinked_geometry(plan).is_some();

    let mut paint_gaps = link::ProductGaps::default();
    if let Err(raw) = link::emit_apple_product(
        plan,
        images,
        tier2,
        exact_core_plan::AdmissionHost::UIKit,
        native_hints.then_some(scene_admission),
        link::Reach::Plan,
        build::lower_app_intents(&manifest, plan, standalone, app_dir).is_ok_and(|v| v.is_some()),
        &mut paint_gaps,
    ) {
        reject_if!(collect_product_refusals(plan, &paint_gaps, &mut refusals) => refusals);
        let (key, guidance) = format_refusal_guidance(&raw);
        let message = match &guidance {
            Some(hint) => format!("exact-core-link did not admit plan whole: {raw}; fix: {hint}"),
            None => format!("exact-core-link did not admit plan whole: {raw}"),
        };
        refusals.push(app_error(key, message, guidance));
    }

    refusals.is_empty().then_some(advice).ok_or(refusals)
}
