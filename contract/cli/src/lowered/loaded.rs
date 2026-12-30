//! One compile of a loaded file for its target: the admission of the app around the program,
//! then its lowering.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn compile_loaded_once(
    cx: &mut CompileCx<'_>,
    path: &Path,
    app_root: &Path,
    mut file: File,
    mut sources: sources::Sources,
    (capture, surfaces, profile, port, tier, host): Target<'_>,
    mut warned: Option<&mut Vec<CompileError>>,
    holes_out: Option<&mut TypedHoles>,
    refused: &mut sources::Refused,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    // Arms of different platforms can use different packages of one short name.
    let every_arm = cx.selected.is_some();
    crate::search_controls::check(&file, host)
        .and_then(|()| {
            if host.is_some_and(|host| !crate::module_targets::restores(host)) {
                if let Some(p) = file
                    .components
                    .iter()
                    .flat_map(|c| &c.persist)
                    .find(|p| p.restore)
                {
                    return Err(contract_lower::LowerError {
                        id: "lower-window-restore",
                        message: crate::module_targets::RESTORE_REMEDY.into(),
                        span: p.span,
                    });
                }
            }
            Ok(())
        })
        .and_then(|()| selection_actions(&mut file, host))
        .and_then(|()| sidebar_tabs(&file, host))
        .and_then(|()| multiple_selects(&file, host))
        .and_then(|()| alternates(&file))
        .and_then(|()| crate::text_ranges::refuse(&file, host))
        .map_err(|e| vec![sources.resolve(e.into())])?;
    if let Some(host) = host.filter(|h| !matches!(*h, "web" | "windows")) {
        let mut steps = file
            .tests
            .iter()
            .filter(|test| test.hosts.is_empty() || test.hosts.iter().any(|h| h == host))
            .flat_map(|test| &test.steps);
        if let Some(step) =
            steps.find(|s| matches!(s, contract_syntax::Step::ScreenshotRegion { .. }))
        {
            let error = contract_lower::LowerError {
                id: "screenshot-target",
                message: format!("`{host}` cannot compare screenshot regions. Mark this test `on web` and run `exact test web`, or `on windows` and run `exact test windows`."),
                span: step.span(),
            };
            return Err(vec![sources.resolve(error.into())]);
        }
    }
    if let Some(target @ ("ios" | "macos" | "android" | "linux" | "web" | "windows")) = host {
        if matches!(target, "linux" | "web") || file.collections().is_empty() {
            exact_module_schema::local::bind_native_calls(&mut file, target);
        }
    }
    let invalid_manifest = |message, file: &Path| {
        vec![CompileError {
            pass: "app",
            id: "app-manifest".into(),
            message,
            file: Some(file.into()),
            span: Span::default(),
            related: Box::new([]),
        }]
    };
    if sources.manifest.is_none() {
        let (manifest, file, errors, bytes) = Manifest::inspect(app_root);
        if !errors.is_empty() {
            let mut failures = invalid_manifest(Manifest::error_message(&errors), path);
            // The message holds every error, and the first with a value in the file gives the place.
            let mut spans = errors
                .iter()
                .filter_map(|e| Manifest::span_of(&bytes, &e.pointer));
            if let Some(span) = spans.next() {
                failures[0].span = span;
                failures[0].file = Some(file.into_boxed_path());
            }
            return Err(failures);
        }
        sources.manifest = Some(manifest);
        sources.manifest_bytes = bytes;
    }
    let manifest = sources
        .manifest
        .as_ref()
        .expect("compiler holds its manifest");
    if manifest.json["quiet_push_when_shown"] == true {
        let problem = if file.routes.is_none() {
            Some("Declare routes or remove quiet_push_when_shown from app.json.")
        } else if host.is_some_and(|h| !matches!(h, "ios" | "android")) {
            Some("Only iOS and Android support quiet_push_when_shown. Remove it from this target's app.json.")
        } else {
            None
        };
        if let Some(message) = problem {
            return Err(invalid_manifest(message.into(), &app_root.join("app.json")));
        }
    }
    if host == Some("ios") {
        crate::modules::background_tasks(&file, &manifest.json).map_err(|all| {
            all.into_iter()
                .map(|e| sources.resolve(e))
                .collect::<Vec<_>>()
        })?;
    }
    if sources.allow_web_options {
        manifest::admit_external_paths(&mut file, &manifest.json)
            .map_err(|message| invalid_manifest(message, &app_root.join("app.json")))?;
    }
    if manifest.json.get("ndjson_posts").is_some() {
        return Err(vec![CompileError {
            pass: "app",
            id: "ndjson-post-target".into(),
            message: "Build ndjson_posts with the Windows local-stream host. This target accepts only single replies to POST.".into(),
            file: Some(app_root.join("app.json").into()),
            span: Span::default(),
            related: Box::new([]),
        }]);
    }
    // Manifest admission knows the requested host even when checking all platform branches.
    let requested_host = host.or(cx.page_target.as_deref());
    if let Err(error) = manifest.check_sockets(&file, requested_host, sources.allow_web_options) {
        return Err(vec![sources.resolve(error.into())]);
    }
    let tests = host.is_none() && (cx.authored_test || capture == CaptureSites::Verification);
    let checking = holes_out.is_some();
    // An untargeted check validates the common plan before checking each named host.
    let account_actor =
        matches!(requested_host, Some("ios" | "macos")) || (requested_host.is_none() && checking);
    let streams = manifest.json.get("event_streams").is_some();
    let native = matches!(
        requested_host,
        Some("ios" | "macos" | "android" | "linux" | "windows")
    );
    if manifest.json["renderer"] == "uniform"
        && !matches!(
            host,
            None | Some("android" | "ios" | "linux" | "macos" | "windows")
        )
    {
        return Err(invalid_manifest(
            "Only the Mac, iOS, Android, Linux and Windows hosts draw with the uniform renderer yet. Remove `renderer` from app.json."
                .into(),
            &app_root.join("app.json"),
        ));
    }
    if streams && native {
        manifest
            .event_streams(file.components.first())
            .map_err(|message| invalid_manifest(message, &app_root.join("app.json")))?;
    }
    if streams && !tests && !sources.allow_web_options && !native {
        return Err(vec![CompileError {
            pass: "app",
            id: "event-stream-target".into(),
            message: "This target does not read event_streams. Remove the declaration and read a separate source that answers once.".into(),
            file: Some(app_root.join("app.json").into()),
            span: Span::default(),
            related: Box::new([]),
        }]);
    }
    if let (Some(streams), Some(root)) =
        (manifest.json.get("event_streams"), file.components.first())
    {
        let mut streamed = Vec::new();
        for resource in root
            .resources
            .iter()
            .filter(|r| streams.get(&r.name).is_some())
        {
            let Some(at) = (file.sources.iter()).position(|s| s.name == resource.source) else {
                continue;
            };
            let source = &file.sources[at];
            streamed.push(at);
            let live = contract_syntax::SourceForm::Live.word();
            if let Some(line) = source.lines.iter().find(|l| l.key == live) {
                let error = contract_lower::LowerError {
                    id: "source-line",
                    message: format!("Event stream `{}` already keeps its answer up to date. Remove `live` from `{}`.", resource.name, source.name),
                    span: line.span,
                };
                return Err(vec![sources.resolve(error.into())]);
            }
            let timeout = contract_syntax::SourceForm::Timeout.word();
            if let Some(line) = (source.lines.iter())
                .find(|l| l.key == timeout && matches!(l.timeout_ms(false), Ok(Some(_))))
            {
                let error = contract_lower::LowerError {
                    id: "source-line",
                    message: format!("Event stream `{}` stays open, so a limit on the whole request would end it. Remove `timeout` or clear the API default with `timeout none` on `{}`, and set `idle_ms` in `event_streams` to end a silent stream.", resource.name, source.name),
                    span: line.span,
                };
                return Err(vec![sources.resolve(error.into())]);
            }
            if let Some(line) = source.lines.iter().find(|l| {
                l.key == contract_syntax::SourceForm::Refusal.word()
                    && matches!(l.refusal_field(false), Ok(Some(_)))
            }) {
                let error = contract_lower::LowerError {
                    id: "source-line",
                    message: format!("Event stream `{}` does not read error bodies. Remove `refusal` or clear the API default with `refusal none` on `{}`.", resource.name, source.name),
                    span: line.span,
                };
                return Err(vec![sources.resolve(error.into())]);
            }
        }
        // Every other use reads the declared shape, so it cannot share the source of a stream
        // that adds `none`.
        for &at in &streamed {
            let source = &file.sources[at].name;
            let resources = file.components.iter().flat_map(|c| &c.resources);
            let readers = resources.filter(|r| r.source == *source).count();
            let streams = streamed.iter().filter(|&&s| s == at).count();
            let previews = crate::manifest::previews(&file, source);
            file.sources[at].streamed = readers == streams && !previews;
        }
    }
    let targets = (host, sources.allow_web_options);
    // A target without the port refuses a collection: what it reports first is the
    // types' refusals, then the port's.
    if !port && !file.collections().is_empty() {
        if let Some(ret) = cx.retention.as_mut() {
            ret.keep_paths(sources.paths());
        }
        let strings = strings::load_with_manifest(app_root, manifest)?;
        let (plan, sites) = compile_file_lowered_with_holes(
            cx,
            &file,
            (Some(app_root), None),
            strings,
            (capture, profile, false, ComponentTier::Defs),
            None,
            None,
            None,
            targets,
            BTreeMap::new(),
        )
        .map(ordinary)
        .map_err(|all| {
            all.into_iter()
                .map(|e| sources.resolve(e))
                .collect::<Vec<_>>()
        })?;
        let map = sites.map(|sites| SourceMap::new(sites, sources, app_root, file));
        return Ok((LoweredPlan::Ordinary(plan), map));
    }
    let app_root = app_root.to_path_buf();
    debug_assert!(refused.data_words.is_empty());
    let views = native::check(
        &file,
        manifest,
        &sources.views,
        &sources,
        &mut refused.data_words,
    )?;
    let declared_views: BTreeMap<String, DeclaredView> = views
        .iter()
        .map(|v| (v.tag.clone(), v.declared.clone()))
        .collect();
    if declared_views
        .values()
        .flat_map(|view| view.props.values())
        .any(|ty| contract_types::native_view::has_list_maximum(ty))
    {
        file.names.vnext_mut().bounded_view_props = true;
    }
    picker::check_manifest(&file, manifest)
        .and(orientationlock::check_manifest(&file, manifest))
        .and(reminders::check_manifest(&file, manifest))
        .and(pins::check_manifest(&file, manifest))
        .and(app_icons::check_manifest(&file, manifest))
        .map_err(|all| {
            all.into_iter()
                .map(|e| sources.resolve(e))
                .collect::<Vec<_>>()
        })?;
    // Surface findings join the compile's own refusals; neither hides the other.
    let surface: Vec<CompileError> = match surfaces.then(|| surface::arguments(&app_root)) {
        Some(declared) => match declared.map_err(|e| vec![e])? {
            Some(declared) => contract_analyze::check_surface_arguments(&file, &declared)
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|e| sources.resolve(e.into()))
                .collect(),
            None => Vec::new(),
        },
        None => Vec::new(),
    };
    let joined = |mut all: Vec<CompileError>| {
        all.extend(surface.iter().cloned());
        all
    };
    if let Some(ret) = cx.retention.as_mut() {
        ret.keep_paths(sources.paths());
    }
    let strings = strings::load_with_manifest(&app_root, manifest).map_err(joined)?;
    let answers = host.or(sources.hostless.then_some("web"));
    let finish = |plan: &mut Plan, account: bool| -> Result<(), Vec<CompileError>> {
        if manifest.json["renderer"] == "uniform"
            && matches!(host, Some("ios" | "macos"))
            && exact_core_plan::image_fade(plan)
        {
            return Err(invalid_manifest(
                "The uniform renderer cannot show an image’s `placeholder` or `fadeDuration`. Remove `renderer` from app.json to use the platform’s image view.".into(),
                &app_root.join("app.json"),
            ));
        }
        if plan.publishes_handoff() {
            if host.is_some_and(|target| target != "ios") || account {
                return Err(invalid_manifest(
                    "Use an ordinary iOS window host or remove handoff=true from the route.".into(),
                    path,
                ));
            }
            manifest
                .handoff_origin()
                .map_err(|why| invalid_manifest(why, &app_root.join("app.json")))?;
        }
        if manifest.json["quiet_push_when_shown"] == true
            && !exact_module_schema::local::subscribes_to_push(plan)
        {
            return Err(invalid_manifest("Call subscribePush() from @exact/notifications or remove quiet_push_when_shown from app.json.".into(), &app_root.join("app.json")));
        }
        if host.is_none_or(|host| matches!(host, "ios" | "android")) {
            let pushes = exact_module_schema::local::subscribes_to_push(plan);
            manifest
                .check_push_answers(&app_root, pushes && file.routes.is_some())
                .map_err(|why| invalid_manifest(why, &app_root.join("app.json")))?;
        }
        if matches!(
            host,
            Some("ios" | "macos" | "android" | "linux" | "windows")
        ) {
            contract_lower::native_palette(plan);
        }
        if let Some(routes) = &file.routes {
            let options = &manifest.json["web_routes"];
            if sources.allow_web_options {
                let invalid =
                    |path: &str| exact_route::loc::url::web_path_key(path, true).is_none();
                let refuse = |name: &str, span| {
                    let err = contract_lower::LowerError {
                        id: "route-pattern",
                        message: format!(
                            "Use valid UTF-8 escapes without separators or NUL in {name}"
                        ),
                        span,
                    };
                    vec![sources.resolve(err.into())]
                };
                for row in &routes.rows {
                    if row.pattern.contains('%') && invalid(&row.pattern) {
                        return Err(refuse(&row.pattern, row.span));
                    }
                }
                for row in &routes.redirects {
                    let from = &row.from_pattern;
                    if !from.contains('%') {
                        continue;
                    }
                    // The host matches literal redirects by spelling. In a capture
                    // pattern, empty literals between slashes are significant.
                    let path = exact_route::canonical(from);
                    if path.contains("/:")
                        && path
                            .split('/')
                            .any(|part| part.contains('%') && invalid(&format!("/{part}")))
                    {
                        return Err(refuse(&format!("redirect {from}"), row.span));
                    }
                }
            }
            if sources.allow_web_options {
                crate::separate_routes(&manifest.json, plan).map_err(|message| {
                    let err = contract_lower::LowerError {
                        id: "route-unknown",
                        message,
                        span: routes.span,
                    };
                    vec![sources.resolve(err.into())]
                })?;
            }
            let shared = exact_core_route::check_open_patterns(plan);
            if shared == Ok(true) {
                if let Some(why) = crate::shared_urls_refusal(plan) {
                    let (span, message) = [true, false]
                        .into_iter()
                        .find_map(|captures| contract_types::routes::shared_urls(&file, captures))
                        .map_or_else(
                            || (routes.span, why.into()),
                            |(span, pair)| (span, format!("{pair}. {why}.")),
                        );
                    let err = contract_lower::LowerError {
                        id: "route-pattern",
                        message,
                        span,
                    };
                    return Err(vec![sources.resolve(err.into())]);
                }
            }
            let web = sources.allow_web_options;
            let plain = plan.route_params.is_empty() && plan.redirects.is_empty();
            let reserved = options["reserved_literals"] == true && plain;
            let client_shell = web && options["client_shell"] == true;
            // Separate documents, and the option in a plain table, can use Unicode literals.
            // The publisher refuses a conflict of output paths.
            let patterns_only = plan.routes.iter().any(|r| {
                plan.str(r.pages) == exact_plan::STATIC_PAGES
                    || web && !client_shell && plan.str(r.pattern).contains(':')
            }) || web && reserved;
            let whole = checking || client_shell || reserved;
            let checked = match whole && !patterns_only {
                true => shared.and_then(|_| exact_core_route::canonical_url(plan, None).map(drop)),
                false => shared.map(drop),
            };
            if let Err(e) = checked {
                let row = routes.rows.iter().find(|row| row.name == e.detail);
                let err = contract_lower::LowerError {
                    id: "route-pattern",
                    message: contract_types::routes::conflict(
                        &file,
                        &exact_core_route::route_table(plan),
                        &e.detail,
                    )
                    .unwrap_or_else(|| e.to_string()),
                    span: row.map_or(routes.span, |row| row.span),
                };
                return Err(vec![sources.resolve(err.into())]);
            }
        }
        if let Some(target) = host.filter(|target| !matches!(*target, "ios" | "android")) {
            if plan
                .resources
                .iter()
                .any(|row| plan.str(row.source) == exact_plan::PLACED_WIDGETS)
            {
                return Err(vec![crate::placed::refusal(
                    format!("`placedWidgets` is unavailable on {target}. Remove the resource or build for iOS or Android."),
                    Default::default(),
                )]);
            }
        }
        crate::frames::check(&file, plan).map_err(|e| vec![sources.resolve(e)])?;
        if let Some(target) = answers {
            plan.bind_page_target(target)
                .map_err(|why| invalid_manifest(why.to_owned(), path))?;
        }
        let placed = package_views::placed(plan);
        let linked = sources
            .views
            .values()
            .filter(|v| !placed.contains(&v.tag) && sources.linked_locals.contains(&v.package));
        for v in views
            .iter()
            .filter(|v| placed.contains(&v.tag))
            .chain(linked)
        {
            let binds: Vec<&str> = v.binds.iter().map(String::as_str).collect();
            plan.add_view(
                &v.tag,
                (&v.extension, &v.package),
                v.displayed,
                &binds,
                &v.agent,
            );
        }
        if !every_arm {
            package_views::check_names(plan, &file, &sources)
                .map_err(|e| vec![sources.resolve(e.into())])?;
        }
        native::implementation_imports(path, &app_root, plan, &manifest.json)?;
        reach::from_manifest(
            path,
            &app_root,
            &file,
            plan,
            manifest,
            &sources,
            account && account_actor,
        )
    };
    let mut finalization_errors = None;
    const ACCOUNT_REFUSED: &str = "lower-account-admission";
    let mut finish_account = |plan: &mut Plan| {
        finish(plan, true).map_err(|errors| {
            finalization_errors = Some(errors);
            contract_lower::LowerError {
                id: ACCOUNT_REFUSED,
                message: "the account plan did not pass app admission".into(),
                span: Span::default(),
            }
        })
    };
    let target = (capture, profile, port, tier);
    let json = if manifest.declared {
        &manifest.json
    } else {
        &serde_json::Value::Null
    };
    let assets = (Some(app_root.as_path()), Some(json));
    let compiled = match warned.as_deref_mut() {
        Some(warned) => {
            let mut own = grants::check(&file, &app_root, strings.as_deref());
            own.extend(shortcut_warnings_with_manifest(
                &file,
                &app_root,
                Some(manifest),
                host,
            ));
            if let Some(why) = manifest.push_answer_warning(host) {
                let mut warning = invalid_manifest(why, &app_root.join("app.json"));
                warning[0].pass = "warning";
                own.append(&mut warning);
            }
            let ships_ios = || manifest.json.pointer("/host/ios").is_some();
            if host.map_or_else(ships_ios, |host| host == "ios") {
                use exact_core_plan::presentation::{native_pane_layout, PANE_LAYOUTS};
                let panes = contract_analyze::check_arranged_panes(
                    &file,
                    &PANE_LAYOUTS,
                    native_pane_layout,
                    |tag| {
                        contract_lower::tags::tag(tag)
                            .is_some_and(|t| t.node_type == exact_kernel_style::NodeType::View)
                    },
                );
                own.extend(panes.into_iter().map(|e| CompileError {
                    pass: "warning",
                    ..e.into()
                }));
            }
            let fallbacks = contract_lower::var_tokens::fallback_warning(&sources.var_fallbacks);
            own.extend(fallbacks.map(CompileError::warning));
            // A workspace's policy bounds what its compiler reads.
            #[cfg(feature = "ts-imports")]
            if cx.policy.is_none() {
                warned.extend(crate::module_scripts::check(&app_root));
            }
            let compiled = compile_file_lowered_with_holes(
                cx,
                &file,
                assets,
                strings,
                target,
                Some(&mut own),
                Some(&mut finish_account),
                holes_out,
                targets,
                declared_views,
            );
            warned.extend(own.into_iter().map(|e| sources.resolve(e)));
            compiled
        }
        None => compile_file_lowered_with_holes(
            cx,
            &file,
            assets,
            strings,
            target,
            None,
            Some(&mut finish_account),
            holes_out,
            targets,
            declared_views,
        ),
    };
    // An earlier try can leave errors that are not this result's.
    if let (Err(all), Some(errors)) = (&compiled, finalization_errors) {
        if all.iter().any(|e| e.id == ACCOUNT_REFUSED) {
            return Err(joined(errors));
        }
    }
    let (lowered, sites) = compiled.map_err(|mut all| {
        if all.iter().any(|e| e.id == "type-child-resource") {
            if let Some(error) = manifest::auth::missing_imported_account(&app_root, &file) {
                all.insert(0, error);
            }
        }
        joined(
            all.into_iter()
                .map(|e| sources.resolve(e))
                .collect::<Vec<_>>(),
        )
    })?;
    if !surface.is_empty() {
        return Err(surface);
    }
    // Check hosts without a partition before publishing the plan.
    let finish_without_account = |plan: &mut Plan| {
        if let Some(host) = host {
            manifest::auth::check_unsealed_headers(host, &file, &sources, manifest, plan)?;
        }
        finish(plan, false)
    };
    let mut sites = sites;
    if let Some((plan, _)) = sites.as_mut().and_then(|s| s.unpruned.as_deref_mut()) {
        finish_without_account(plan)?;
    }
    let lowered = match lowered {
        LoweredPlan::Ordinary(mut plan) => {
            finish_without_account(&mut plan)?;
            if let (Some(warnings), Some(grants)) = (warned.as_deref_mut(), &sources.fetch_grants) {
                warnings.extend(grants.warning(&file, &plan, &app_root));
            }
            LoweredPlan::Ordinary(plan)
        }
        LoweredPlan::Collection(collection, envelope)
            if collection.account_partition().is_none() =>
        {
            let mut plan = collection.plan().clone();
            finish_without_account(&mut plan)?;
            match plan == *collection.plan() {
                true => LoweredPlan::Collection(collection, envelope),
                false => enveloped(path, plan, &collection, envelope)?,
            }
        }
        account => account,
    };
    // A web build counts the warnings that `exact check web` shows.
    let grouped = checking || matches!(capture, CaptureSites::Publication { .. });
    if let (true, Some(sites), Some(warnings)) = (grouped, &sites, warned) {
        let plan = match &lowered {
            LoweredPlan::Ordinary(plan) => plan,
            LoweredPlan::Collection(plan, _) => plan.plan(),
        };
        crate::termination::group(plan, &file, (sites, &sources), path, &app_root, warnings);
    }
    Ok((
        lowered,
        sites
            .filter(|_| !checking)
            .map(|sites| SourceMap::new(sites, sources, &app_root, file)),
    ))
}

/// The collection envelope of `plan`, which the checks after lowering changed.
fn enveloped(
    path: &Path,
    plan: Plan,
    collection: &CollectionPlan,
    original: Vec<u8>,
) -> Result<LoweredPlan, Vec<CompileError>> {
    let refused = |e: exact_plan::collection::Error| CompileError {
        pass: "lower",
        id: "lower-collection-envelope".into(),
        message: format!("{e:?}"),
        span: Span::default(),
        file: Some(path.into()),
        related: Box::new([]),
    };
    let declaration = collection.declaration();
    if original.get(4..12) == Some(&SERVED_PAGED_DIGEST.to_le_bytes()) {
        let (_, paging) =
            CollectionPlan::decode_paged(&original, Admission::Open).map_err(refused)?;
        let (collection, envelope) =
            CollectionPlan::from_plan_paged(plan, declaration.clone(), &paging).map_err(refused)?;
        return Ok(LoweredPlan::Collection(collection, envelope));
    }
    let declarations = std::slice::from_ref(declaration);
    let envelope = CollectionPlan::encode(&plan, declarations).map_err(refused)?;
    let collection =
        CollectionPlan::decode_extended(&envelope, Admission::Open).map_err(refused)?;
    Ok(LoweredPlan::Collection(collection, envelope))
}
