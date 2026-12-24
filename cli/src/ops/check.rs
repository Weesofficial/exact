//! `exact check`: multi-file Contract compiler diagnostics with `exact fix`-compatible
//! structured edits and P15 editor grammar generation (`LLP 1209.009` D3, `LLP 1223.003` D2).

use contract::PortCompiled::{Collection, Ordinary};
use exact_apple_tool::admit as ios;
use exact_core_plan::{AdmissionHost, AdmissionSite};
use exact_diag::{ids, Applicability, Diagnostic, FileEdit, Fix, Id, Range, Replacement};
use exact_op::{Outcome, Request};
use serde_json::{json, Value};
use std::path::Path;

use super::check_admit::{self as admit, rel_display};
#[path = "check_overlays.rs"]
mod overlays;

const CANVAS_ROTATION: &str =
    "On a view, text, image or button with no children, rotate around the z axis. Supply a finite number of degrees as in rotate=(distance * 5), choose between literal angles or omit rotate.";
const ANDROID_DETENT: &str =
    "Remove `navigationDetent` from this element. Android applies it only to `dialog` sheets. A modal route declares its heights as `detents=\"medium large\"`.";

fn direct_profile(request: &Request) -> bool {
    request
        .args
        .get("profile")
        .and_then(|_| request.string("profile"))
        .is_none_or(|value| value.eq_ignore_ascii_case("direct"))
}

fn check_standalone(
    request: &Request,
    host: &str,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
) -> Result<Option<Diagnostic>, String> {
    let Some((manifest, _)) = map.admitted_manifest().filter(|(m, _)| {
        m.data_actor().is_some() || m.frame_health_core() || m.json.get("share_target").is_some()
    }) else {
        return Ok(None);
    };
    let arg = |name| request.args.get(name).and_then(|_| request.string(name));
    let flag = |name| request.flags.get(name) == Some(&true);
    let standalone = matches!(host, "ios" | "macos" | "preview")
        && arg("host-pack").is_none()
        && !flag("export-host-pack")
        && !flag("allow-unpinned-host-pack")
        && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none();
    let release = flag("release");
    let direct = direct_profile(request);
    if manifest.json.get("share_target").is_some() && !matches!(host, "web" | "preview") {
        if host != "ios" {
            return Err("Remove share_target for this host. Only the web and standalone iOS apps receive shares.".into());
        }
        if !release && (!standalone || !direct || arg("sign-identity").is_some()) {
            return Err("share_target needs a standalone iOS development build with the direct profile. Run `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` from source and sign device bundles separately.".into());
        }
    }
    manifest.admit_data_actor(standalone, !release && direct)?;
    manifest.admit_frame_health_host(
        host == "ios" && standalone && direct && arg("sign-identity").is_none(),
    )?;
    if host == "ios" && !release {
        let windows_build = cfg!(windows) && request.verb == "build";
        if !windows_build {
            exact_apple_stamp::classify::standalone_sdk(arg("sdk"), flag("unsigned"))?;
        }
        if manifest.data_actor().is_some() && (!windows_build || flag("plan")) {
            if let Err(why) = exact_apple_tool::build::actor::check(plan, map) {
                if windows_build && why.starts_with("app.ts [contract-ts-tools-missing]:") {
                    return Ok(Some(Diagnostic::new(ids::CHECK_FINDING, why)));
                }
                return Err(why);
            }
        }
    }
    Ok(None)
}

fn diag_id_for(error: &contract::CompileError) -> Id {
    match (error.is_warning(), error.id.as_str()) {
        (true, "lower-field-invisible") => ids::LOWER_FIELD_INVISIBLE,
        (true, "lower-termination-bound") => ids::LOWER_TERMINATION_BOUND,
        (true, _) => ids::CHECK_WARNING,
        (false, "analyze-read-after-assign") => ids::ANALYZE_READ_AFTER_ASSIGN,
        (false, "lower-control-unnamed") => ids::LOWER_CONTROL_UNNAMED,
        (false, "lower-control-image-unnamed") => ids::LOWER_CONTROL_IMAGE_UNNAMED,
        (false, "lower-press-not-control") => ids::LOWER_PRESS_NOT_CONTROL,
        _ => ids::CHECK_FINDING,
    }
}

fn to_diag_fix(cwd: &Path, fix: &contract::DiagnosticFix) -> Fix {
    let applicability = match fix.applicability {
        contract::FixApplicability::MachineApplicable => Applicability::MachineApplicable,
        contract::FixApplicability::PossiblyWrong => Applicability::PossiblyWrong,
        contract::FixApplicability::None => Applicability::None,
    };
    let files = fix
        .files
        .iter()
        .map(|f| FileEdit {
            file: rel_display(cwd, &f.file),
            revision: f.revision.clone(),
            replacements: f
                .replacements
                .iter()
                .map(|r| Replacement {
                    start: r.start,
                    end: r.end,
                    text: r.text.clone(),
                })
                .collect(),
        })
        .collect();
    Fix::edit(fix.title.clone(), applicability, files)
}

pub fn run(request: &Request) -> Outcome {
    let mut overlays = None;
    if request.flag("overlays-stdin") {
        if request.host.as_deref() != Some("web")
            || ["stdin", "grammar-textmate", "grammar-treesitter"]
                .iter()
                .any(|name| request.flag(name))
            || request.string("stdin-as").is_some()
        {
            return Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED,
                "Use exact check web <entry> --overlays-stdin with a JSON buffer set as its only input mode.")]);
        }
        overlays = match overlays::read(&request.cwd, std::io::stdin()) {
            Ok(session) => Some(session),
            Err(message) => {
                return Outcome::refused(vec![Diagnostic::new(
                    ids::CLI_ARGUMENT_MALFORMED,
                    message,
                )])
            }
        };
    }
    if request.flag("grammar-textmate") {
        let grammar = contract_lower::editor_grammar::generate_textmate_grammar();
        let text = serde_json::to_string_pretty(&grammar).unwrap_or_default();
        return Outcome::new(
            json!({ "file": null, "ok": true, "errors": 0, "holes": [], "grammar": grammar }),
            text,
        );
    }
    if request.flag("grammar-treesitter") {
        let grammar = contract_lower::editor_grammar::generate_treesitter_grammar();
        return Outcome::new(
            json!({ "file": null, "ok": true, "errors": 0, "holes": [], "grammar": Value::String(grammar.clone()) }),
            grammar,
        );
    }

    let target = request
        .string("stdin-as")
        .or(request.target.as_deref())
        .unwrap_or("app.contract");
    if request.host.is_none() {
        if let Some(out) = configured(request, target, request.flag("stdin")) {
            return out;
        }
    }
    check_source(request, target, request.flag("stdin"), overlays).0
}

/// Each target can select different imports and providers. Read the editor
/// buffer once and give every target its own compilation of the same text.
pub(super) fn configured(request: &Request, target: &str, stdin: bool) -> Option<Outcome> {
    let path = request.cwd.join(target);
    if path.file_name()? != "app.contract" {
        return None;
    }
    let manifest = contract::Manifest::read(path.parent()?).ok()?;
    let mut hosts = ["ios", "macos", "android", "web", "linux", "windows"]
        .into_iter()
        .filter(|&host| manifest.json["host"][host].is_object())
        .collect::<Vec<_>>();
    if hosts.is_empty() && (manifest.data_actor().is_some() || manifest.frame_health_core()) {
        hosts.push("ios");
    }
    if hosts.is_empty() {
        return None;
    }
    let buffer = match stdin.then(check_stdin).transpose() {
        Ok(text) => text,
        Err(out) => return Some(out),
    };
    let run = |host| {
        let mut check = request.clone();
        check.verb = "check";
        check.host = host;
        let overlay = buffer.as_ref().map(|text| {
            let mut session = contract::CompileSession::new();
            session.set_contract_overlay(&path, text.as_str());
            session
        });
        check_source(&check, target, false, overlay).0
    };
    let mut out = run(None);
    let common = out.findings.len();
    for host in hosts {
        for mut d in run(Some(host)).findings {
            if !out.findings[..common].contains(&d) {
                d.message = format!("[{host}] {}", d.message);
                out.findings.push(d);
            }
        }
    }
    if out.findings.len() > common {
        if common == 0 {
            out.text.clear();
        }
        let errors = out
            .findings
            .iter()
            .filter(|d| d.severity == exact_diag::Severity::Error)
            .count();
        out.result["errors"] = json!(errors);
        out.result["ok"] = json!(errors == 0);
    }
    Some(out)
}

/// Apple development packs and Android host packs can bypass source admission.
/// Check the provider after option validation and before resolving the pack.
pub(super) fn browser_refusal(
    request: &Request,
    manifest: Option<&contract::Manifest>,
) -> Option<Outcome> {
    if !manifest?.lists_package(exact_module_schema::local::browser::PACKAGE_ID) {
        return None;
    }
    let target = "app.contract";
    let path = request.cwd.join(target);
    let mut report = contract::check_path(&path);
    let (checked, _) = check_report(request, target, path, Default::default(), &mut report);
    // Target compilation also checks for unused packages. Only a target refusal
    // takes precedence over a missing host or signing prerequisite.
    let apple_plan = request.host != Some("android") && request.flag("plan");
    if !apple_plan
        && !report.ok
        && !report
            .diagnostics
            .iter()
            .any(|d| d.error.id == "contract-module-target-unsupported")
    {
        return None;
    }
    (exact_op::Verdict::of(&checked.findings, request.flag("strict")) != exact_op::Verdict::Pass)
        .then(|| Outcome::refused(checked.findings))
}

/// Android and iOS release builds already run the full target check.
/// Other packagers need a Contract check only for a candidate grant.
pub(super) fn build_grant_warning(request: &Request) -> Option<Diagnostic> {
    if matches!(request.host, Some("android" | "windows"))
        || (request.host == Some("ios") && request.flag("release"))
        || request.string("store-input").is_some()
        || request.string("expect").is_some()
    {
        return None;
    }
    let source = admit::read_entry(&request.cwd).ok()?;
    let export = exact_js_ts_build::check_app_grants(&source).ok()??;
    if export.fetch.is_empty() {
        return None;
    }
    let report = contract::check_path(&request.cwd.join("app.contract"));
    let warning = report
        .diagnostics
        .iter()
        .find(|d| d.error.id == "grant-stateless-fetch")?;
    let range = Range::in_text("app.ts", &source, export.range.start, export.range.end);
    Some(compiler_diagnostic(ids::CHECK_WARNING, &warning.error).range(range))
}

fn compiler_diagnostic(id: Id, err: &contract::CompileError) -> Diagnostic {
    if id == ids::CHECK_FINDING || id == ids::CHECK_WARNING {
        Diagnostic::new(id, format!("[{}] {}", err.id, err.message)).actual(format!("[{}]", err.id))
    } else {
        Diagnostic::new(id, err.message.clone())
    }
}

/// Share the source index across findings for one file.
pub(super) fn located<'a>(
    file: &str,
    text: &'a str,
) -> impl FnMut(&contract::CompileError) -> Diagnostic + 'a {
    let mut locate = contract::edits::diagnostic_ranges(file.into(), text);
    move |err| {
        let mut diag = compiler_diagnostic(ids::CHECK_FINDING, err);
        diag.range = locate(err.span);
        diag
    }
}

/// A missing compiler must not suppress later source checks or change their verdict.
pub(super) fn check_source(
    request: &Request,
    target: &str,
    stdin: bool,
    overlays: Option<contract::CompileSession>,
) -> (Outcome, Option<Diagnostic>) {
    let path = request.cwd.join(target);
    let read_stdin = stdin && overlays.is_none();
    let mut session = overlays.unwrap_or_default();
    let source = if read_stdin {
        match check_stdin() {
            Ok(s) => Some(s),
            Err(out) => return (out, None),
        }
    } else {
        session
            .contract_overlay(&path)
            .map(str::to_owned)
            .or_else(|| std::fs::read_to_string(&path).ok())
    };
    let mut report = match source {
        Some(text) => session.check_path_source_for_target(&path, &text, request.host),
        None => contract::check_path(&path),
    };

    check_report(request, target, path, session, &mut report)
}

fn check_report(
    request: &Request,
    target: &str,
    path: std::path::PathBuf,
    mut session: contract::CompileSession,
    report: &mut contract::CheckReport,
) -> (Outcome, Option<Diagnostic>) {
    let mut tools = None;
    let is_error = |d: &Diagnostic| d.severity == exact_diag::Severity::Error;
    let mut findings = Vec::with_capacity(report.diagnostics.len());
    let calculations = |ctx: &admit::AdmissionContext, errors: &mut Vec<Diagnostic>| {
        let links = contract::target_links(ctx.host, ctx.plan).0;
        let mut summary = None;
        for issue in exact_core_link::length_refusals(ctx.plan, links) {
            summary.get_or_insert_with(|| format!("{} {}", issue.message, issue.repair));
            let ranges = admit::refusal_ranges(ctx, Some(&issue.key), &issue.sites);
            errors.push(admit::host_finding(
                issue.message,
                Some(issue.key),
                Some(issue.repair),
                ranges,
            ));
        }
        summary
    };
    let mut target_findings = Vec::new();
    const FORMAT: &str = "command.format";
    let mut linux_gap = None;
    let preview = request.host.is_none() && request.flag("strict");
    let host = request.host.or(preview.then_some("preview"));
    let admission_plan = host.and_then(|host| {
        // A named target checks grants again after selecting the account product.
        // Keep the original error unless admission supplies a more specific refusal.
        let blocks_admission = |d: &contract::CheckDiagnostic| {
            !d.error.is_warning() && d.error.id != "app-auth-source-secret"
        };
        if !report.ok && (preview || report.diagnostics.iter().any(blocks_admission)) {
            return None;
        }
        // Admission needs the same entry the editor checked, even before the first save.
        session.set_contract_overlay(&path, report.files[&report.file].as_str());
        if host == "web" {
            target_findings = exact_static_web::check_session(&path, &mut session);
            if !report.ok && target_findings.iter().any(is_error) {
                report.diagnostics.retain(|d| d.error.is_warning());
            }
            return None;
        }
        let compiled = session.check_target(&path, request.host, &mut report.files);
        let (plan, map, is_origin) = match compiled {
            Ok(Ordinary(plan, map)) if host == "ios" => {
                match exact_apple_tool::build::fixed_answers(map.compiled_app_root(), plan) {
                    Ok(plan) => Some((plan, map, false)),
                    Err(why) => {
                        target_findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
                        None
                    }
                }
            }
            Ok(Ordinary(plan, map)) => Some((plan, map, false)),
            Ok(Collection(coll)) if host == "ios" => {
                match exact_apple_tool::build::admit_ios_collection(&path, coll) {
                    Ok((plan, map)) => Some((plan, map, true)),
                    Err(failure) => {
                        target_findings = failure.outcome().findings;
                        None
                    }
                }
            }
            Ok(Collection(coll)) => {
                let admission = match host {
                    "linux" => {
                        super::linux::collection(&coll.map, coll.envelope, &coll.plan, false, false)
                            .map(|_| ())
                    }
                    "macos" => exact_macos::admit::admit_collection(&coll),
                    "windows" => Err(super::windows::COLLECTION.into()),
                    _ => Ok(()),
                };
                match admission {
                    Ok(()) => {}
                    Err(msg) if host == "linux" && msg.contains(FORMAT) => linux_gap = Some(msg),
                    Err(message) => {
                        if host == "macos" {
                            let ctx = admit::AdmissionContext {
                                plan: coll.plan.plan(),
                                map: &coll.map,
                                cwd: &request.cwd,
                                host,
                            };
                            // Replace the account product's first link error with all its binding sites.
                            if calculations(&ctx, &mut findings).as_ref() == Some(&message) {
                                return None;
                            }
                        }
                        let mut finding = Diagnostic::new(ids::CHECK_FINDING, message);
                        finding.range =
                            exact_apple_tool::build::collection_declaration_range(&coll.map);
                        target_findings.push(finding);
                        return None;
                    }
                }
                Some((coll.plan.into_plan(), coll.map, true))
            }
            Err(errors) => {
                report.diagnostics.retain(|d| d.error.is_warning());
                report.ok = false;
                report.diagnostics.extend(errors.into_iter().map(|error| {
                    contract::CheckDiagnostic {
                        error,
                        hole: None,
                        fixes: Vec::new(),
                    }
                }));
                None
            }
        }?;
        // Scroll view selection also checks the app's bundle resources.
        if host == "macos"
            && (!direct_profile(request) || request.flags.get("unsigned") == Some(&true))
        {
            if let Err(why) = exact_macos::build::require_no_helper(map.compiled_app_root()) {
                target_findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
                return None;
            }
        }
        Some((host, plan, map, is_origin))
    });
    let mut holes = Vec::new();
    let mut unmapped = Vec::new();
    let mut activities = None;
    let mut regions = None;

    let mut ranges = std::collections::BTreeMap::<&Path, _>::new();
    let mut locate = |file, text, span: contract_syntax::Span| {
        let lookup = ranges.entry(file).or_insert_with_key(|path| {
            let name = rel_display(&request.cwd, &path.to_string_lossy());
            contract::edits::diagnostic_ranges(name, text)
        });
        lookup(span)
    };
    if let (Some(host), Some(text)) = (request.host, report.files.get(&report.file)) {
        for span in unsupported_bursts(text, target, host) {
            let why = exact_session_api::burst_refusal(host);
            let mut diag = Diagnostic::new(ids::CHECK_FINDING, why);
            diag.range = locate(&path, text, span);
            findings.push(diag);
        }
        if !findings.is_empty() {
            report
                .diagnostics
                .retain(|d| d.error.id != "analyze-no-component");
        }
    }
    let mut source_range = |file, span| {
        let text = report.files.get(Path::to_string_lossy(file).as_ref())?;
        locate(file, text.as_str(), span)
    };
    for item in &report.diagnostics {
        let err = &item.error;
        if let Some(finding) = err.module_finding() {
            findings.push(finding);
            continue;
        }
        let id = diag_id_for(err);
        let is_generic = id == ids::CHECK_FINDING || id == ids::CHECK_WARNING;
        let mut diag = compiler_diagnostic(id, err);
        let file = err.file.as_deref().unwrap_or(Path::new(&report.file));
        let key = file.to_string_lossy();
        if let Some(info) = &item.hole {
            diag = diag.expected(info.expected.clone()).actual("?");
            let mut h = contract::edits::hole_info_json(info);
            h["file"] = json!(rel_display(&request.cwd, &key));
            h["line"] = json!(err.span.line);
            h["col"] = json!(err.span.col);
            h["end_col"] = json!(err.span.end_col);
            holes.push(h);
        }
        diag.range = source_range(file, err.span);
        for related in &err.related {
            let path = related.file.as_deref().unwrap_or(file);
            if let Some(range) = source_range(path, related.span) {
                diag = diag.related(range, &related.note);
            }
        }

        if item.fixes.is_empty() && !is_generic {
            diag = diag.fix(Fix::command(
                format!("Explain `{}`", id.name),
                Applicability::None,
                ["exact", "explain", id.name],
            ));
        }
        diag.fixes
            .extend(item.fixes.iter().map(|fix| to_diag_fix(&request.cwd, fix)));
        if diag.range.is_none() {
            let rel_file = rel_display(&request.cwd, &key);
            unmapped.push(format!("{rel_file}:{}: {}", err.span.line, id.name));
        }
        findings.push(diag);
    }

    for mut diagnostic in target_findings {
        if let Some(range) = &mut diagnostic.range {
            if !range.file.starts_with("exact:") {
                let file = path.parent().unwrap_or(&request.cwd).join(&range.file);
                range.file = rel_display(&request.cwd, &file.to_string_lossy());
            }
        }
        findings.push(diagnostic);
    }
    if let Some((host, mut plan, ref map, is_origin)) = admission_plan {
        if !is_origin {
            match host {
                "ios" => ios::select_scroll_views(&mut plan, map),
                "macos" => exact_macos::admit::select_scroll_views(&mut plan, map),
                "android" => map.select_native_scroll_views(&mut plan, host, |_, _| ()),
                "linux" => super::linux::select_scroll_views(map, &mut plan),
                "windows" => {
                    super::windows::select_scroll_views(map.compiled_app_root(), map, &mut plan)
                }
                _ => (),
            }
        }
        let app_dir = map.compiled_app_root();
        let manifest_file;
        if let Some((manifest, bytes)) = map.admitted_manifest().filter(|_| host == "android") {
            let play =
                request.args.contains_key("profile") && request.string("profile") == Some("play");
            if matches!(request.verb, "check" | "build") && !play {
                if let Err(message) =
                    exact_android_tool::HybridVerifyOptions::check_apk_version(manifest)
                {
                    findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                }
            }
            let world = manifest.json.pointer("/worlds/world").is_some();
            match exact_android_tool::minimum_sdk(&manifest.json, world) {
                // Packaging checks these alongside the libraries produced by Gradle.
                Ok(api) if request.verb == "check" || request.flags.get("plan") == Some(&true) => {
                    if let Err(message) = exact_android_tool::check_manifests(&plan, app_dir, api) {
                        findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                    }
                }
                Ok(_) => {}
                Err(message) => {
                    manifest_file = app_dir.join("app.json");
                    let mut finding = Diagnostic::new(ids::CHECK_FINDING, message);
                    finding.range =
                        contract::Manifest::android_minimum_span(bytes).and_then(|span| {
                            locate(&manifest_file, std::str::from_utf8(bytes).ok()?, span)
                        });
                    findings.push(finding);
                }
            }
        }
        match check_standalone(request, host, &plan, map) {
            Ok(missing) => tools = missing,
            Err(why) => findings.push(Diagnostic::new(ids::CHECK_FINDING, why)),
        }
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map,
            cwd: &request.cwd,
            host,
        };
        let android_url = (host == "android")
            .then(|| exact_core_link::android_open_url(&plan, app_dir, is_origin))
            .and_then(Result::err);
        let mut gaps = None;
        if !matches!(host, "linux" | "windows") && (preview || !is_origin) {
            let mut sites = admit::Sites::new();
            let (links, admission_host) = if preview {
                let accounts = is_origin && plan.needs_account_classification();
                let links = exact_core_plan::Links {
                    native: Some(&exact_core_plan::native_tables::NativeTables::PREVIEW),
                    ..exact_core_link::development(
                        &plan,
                        exact_core_plan::StyleColumn::Web,
                        accounts,
                    )
                }
                .with_clipboard_writer(exact_core_plan::clipboard_writer_required(&plan));
                (links, AdmissionHost::CURRENT)
            } else {
                contract::target_links(host, &plan)
            };
            let admission = links.admit_on(admission_host, &plan, |id, key| {
                sites.entry(key.to_owned()).or_default().insert(id);
            });
            match admission {
                Ok(adm) if !adm.missing.is_empty() => gaps = Some((adm.missing, sites)),
                Err(err) => findings.push(Diagnostic::new(ids::CHECK_FINDING, err.to_string())),
                _ => {}
            }
        }
        let engine_admitted = gaps.is_none() && !findings.iter().any(is_error);
        if host == "ios" && !engine_admitted {
            calculations(&ctx, &mut findings);
        }
        let mut ios_refusals = Vec::new();
        if host == "ios" {
            // Prepared archives supply their own Info.plist, checked at export.
            let from_source = request.verb == "check"
                || (request.verb == "build" && request.string("store-input").is_none());
            match ios::check_ios_plan(&plan, app_dir, is_origin, engine_admitted) {
                Err(errors) => {
                    for error in errors {
                        if let Some(mut range) = error.range {
                            range.file = rel_display(
                                &request.cwd,
                                &app_dir.join(range.file).to_string_lossy(),
                            );
                            findings.push(admit::host_finding(
                                error.message,
                                error.key,
                                error.guidance,
                                vec![range],
                            ));
                        } else {
                            ios_refusals.push(error);
                        }
                    }
                }
                Ok(omitted) if from_source => {
                    for key in omitted {
                        let field = format!("apple.permissions.{key}");
                        let message = format!(
                            "No selected iOS provider copies {field:?} from app.json to Info.plist. Check the supported grants in modules/AUTHORING.md or remove the unused entry."
                        );
                        findings.push(Diagnostic::new(ids::CHECK_WARNING, message).actual(field));
                    }
                }
                Ok(_) => {}
            }
        }
        if let Some((mut missing, mut sites)) = gaps {
            if host == "ios" {
                admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut ios_refusals);
            }
            admit::push_admission_missing(
                &ctx,
                &missing,
                &sites,
                |k, count, remaining| match (preview, host, k) {
                    (true, _, "command.openURL.reply") => Some(
                        "The preview cannot report whether a URL opened. Call openURL(url).".into(),
                    ),
                    (true, _, _) => None,
                    (_, "ios", "style-binding.computed") => {
                        exact_core_link::uikit_filter_repair(&plan, count, remaining?)
                    }
                    (_, "android", "command.openURL.reply") => {
                        android_url.as_ref().map(|(_, message)| message.clone())
                    }
                    (_, "android", "value.style.rotate" | "value.style.rotate_axis") => {
                        Some(CANVAS_ROTATION.into())
                    }
                    (_, "android", "prop.navigationDetent") => Some(ANDROID_DETENT.into()),
                    _ => exact_macos::format_refusal_guidance(k).1,
                },
                &mut findings,
            );
        }
        if !is_origin {
            findings.extend(admit::app_module(&ctx, request.verb));
        }
        let previous = findings.len();
        let mut refuse = |message: String, key: Option<String>, hint: Option<String>, sites| {
            let ranges = admit::refusal_ranges(&ctx, key.as_deref(), &sites);
            if admit::reported_host_style(&findings[..previous], key.as_deref(), &ranges) {
                return;
            }
            findings.push(admit::host_finding(message, key, hint, ranges));
        };
        if host == "linux" {
            if !is_origin {
                match super::linux::check(map, &plan) {
                    Ok(app) => {
                        if app.provider(&plan).has_activities() {
                            use exact_linux_api::activity;
                            activities = Some((activity::summary(&app), activity::report(&app)));
                        }
                        regions = app.regions;
                    }
                    Err(message) if message.starts_with(exact_linux_api::VIDEO_REFUSAL) => {
                        let hint = "Omit the player and its controls from the Linux entry.".into();
                        refuse(message, Some("node.video".into()), Some(hint), [].into());
                    }
                    Err(message) if message.contains(FORMAT) => linux_gap = Some(message),
                    Err(message) => refuse(message, None, None, Default::default()),
                }
            }
            // The presenter reports all missing engine bindings together.
            if linux_gap.is_some()
                || exact_core_plan::any_command(&plan, |name, _| name == "format")
            {
                let hint = admit::FORMAT_REPAIR;
                let reason = linux_gap.as_deref().unwrap_or("Linux cannot run `format`");
                let message = format!("{reason}. {hint}");
                refuse(
                    message,
                    Some(FORMAT.into()),
                    Some(hint.into()),
                    Default::default(),
                );
            }
        } else if host == "windows" {
            for refusal in super::windows::check(app_dir, map, &plan) {
                refuse(
                    refusal.message,
                    None,
                    None,
                    refusal.sites.into_iter().collect(),
                );
            }
        } else if host == "android" {
            if let Err(message) = exact_js_ts_build::calls::check_android(app_dir) {
                refuse(message, Some("exact:http".into()), None, Default::default());
            }
            if request.args.get("host-pack").is_some_and(Option::is_some) {
                let mut unsupported = |feature: &str| {
                    refuse(
                        format!("Android host packs do not support {feature}."),
                        None,
                        Some("Build this app on macOS or Linux without --host-pack.".into()),
                        Default::default(),
                    );
                };
                if exact_core_plan::has_app_sources(&plan) {
                    unsupported("app sources");
                }
                if exact_core_link::plan_uses_native_views(&plan) {
                    unsupported("native views");
                }
                for row in &plan.modules {
                    let id = plan.str(row.package);
                    if id.starts_with("local/") {
                        let name = plan.str(row.declared);
                        let package = exact_module_schema::local::provider_interface(id);
                        unsupported(&format!("{name} from {package}"));
                    }
                }
            }
            if plan.account_call().is_some() {
                if let Err(reason) = exact_android_tool::account_provider(app_dir) {
                    refuse(reason, Some("auth.android".into()), None, [].into());
                }
            }
            for issue in exact_core_link::android_presenter_refusals(&plan) {
                refuse(
                    issue.message,
                    Some(issue.key),
                    Some(issue.repair),
                    issue.sites,
                );
            }
            if exact_core_link::plan_uses_vectors(&plan) {
                let (_, issues) = exact_vector::lower::lower_catalogue(
                    &plan,
                    None,
                    exact_vector::Catalogue::Android,
                );
                for issue in issues {
                    let node = exact_plan::NodesId(issue.site);
                    let site = issue.binding.map_or(AdmissionSite::Node(node), |id| {
                        AdmissionSite::NodeBinding(node, id)
                    });
                    refuse(
                        format!(
                            "Android cannot draw this SVG ({}). {}",
                            issue.what, issue.fix
                        ),
                        Some("host.android.vector".into()),
                        Some(issue.fix),
                        [site].into(),
                    );
                }
            }
            let files: std::collections::BTreeSet<_> = exact_core_plan::file_inputs(&plan)
                .map(AdmissionSite::Node)
                .collect();
            if !files.is_empty() {
                refuse(
                    "Android has no document picker for `input type=\"file\"`.".into(),
                    Some("input.file".into()),
                    None,
                    files,
                );
            }
            if let Some((key, message)) = android_url {
                if is_origin || key != "command.openURL.reply" {
                    refuse(message, Some(key.into()), None, [].into());
                }
            }
        } else if host == "macos" {
            if let Err(refusals) = exact_macos::admit::check_macos_plan(
                &plan,
                app_dir,
                Some(map),
                is_origin,
                engine_admitted,
            ) {
                for r in refusals {
                    refuse(r.message, r.key, r.guidance, r.sites);
                }
            }
        }
        if preview || host == "android" {
            if let Err(message) =
                exact_core_link::app_clipboard_writer(&plan, &app_dir.join("app.json"))
            {
                refuse(message, Some("command.copyText".into()), None, [].into());
            }
        }
        for r in ios_refusals {
            let sites = r.sites().collect();
            refuse(r.message, r.key, r.guidance, sites);
        }
    }

    let error_count = findings.iter().filter(|d| is_error(d)).count();
    let overall_ok = report.ok && error_count == 0;
    let mut text = if overall_ok && findings.is_empty() {
        match request.host.as_deref() {
            Some(host) => format!("{target} ({host}): ok"),
            None => format!("{target}: ok"),
        }
    } else {
        unmapped.join("\n")
    };
    let mut result = json!({ "file": target, "ok": overall_ok, "errors": error_count, "holes": holes, "grammar": null });
    if let Some((message, report)) = activities {
        text.push('\n');
        text.push_str(&message);
        result["activities"] = report;
    }
    if let Some(profile) = regions {
        text.push('\n');
        text.push_str(&profile.summary());
        result["regions"] = profile.report();
    }
    let mut out = Outcome::new(result, text);
    out.findings = findings;
    (out, tools)
}

/// Maximum bytes accepted from `stdin` for `exact check --stdin` (16 MiB).
const MAX_CHECK_STDIN_BYTES: usize = 16 * 1024 * 1024;

// An app can include hostless tests. Only check the selected test file
// or a case that explicitly asks for this host.
fn unsupported_bursts(text: &str, target: &str, host: &str) -> Vec<contract_syntax::Span> {
    if !text.contains("burst") {
        return Vec::new();
    }
    let Some(file) = contract_syntax::parse_source_partial(text, 0)
        .map_or_else(|partial| partial.file.map(|file| *file), Some)
    else {
        return Vec::new();
    };
    let tests_only = file.components.is_empty() || target.ends_with(".test.contract");
    file.tests
        .iter()
        .filter(|t| {
            if t.hosts.is_empty() {
                tests_only
            } else {
                t.hosts.iter().any(|h| h == host)
            }
        })
        .flat_map(|t| &t.steps)
        .filter_map(|s| match s {
            contract_syntax::Step::Burst { span, .. } => Some(*span),
            _ => None,
        })
        .collect()
}

fn check_stdin() -> Result<String, Outcome> {
    // Input that is not UTF-8 or is over the bound is the caller's, as for
    // `--overlays-stdin`: a usage refusal, never `cli.internal`.
    read_bounded_stdin(std::io::stdin(), MAX_CHECK_STDIN_BYTES).map_err(|e| {
        Outcome::refused(vec![Diagnostic::new(
            ids::CLI_ARGUMENT_MALFORMED,
            format!("cannot read stdin: {e}"),
        )
        .expected("UTF-8 text of at most 16 MiB")])
    })
}

fn read_bounded_stdin<R: std::io::Read>(reader: R, limit: usize) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut raw = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut raw)?;
    if raw.len() > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("stdin exceeds {limit} byte limit"),
        ));
    }
    String::from_utf8(raw).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
