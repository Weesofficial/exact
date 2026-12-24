//! Apple build admission for a compiled collection envelope.

use super::{Failure, Result};
use crate::selection::OriginArchive;
use contract::{CompileError, CompiledCollection, PortCompiled, SourceMap};
use exact_diag::{Applicability, Diagnostic, Fix, Range};
use exact_plan::{
    collection::{ORIGIN, SERVED},
    Plan,
};
use std::path::Path;

pub(super) enum Target<'a> {
    Standalone(&'a Path, bool),
    Resident,
    Core,
}

pub(super) struct Origin {
    pub(super) envelope: Vec<u8>,
    range: Option<Range>,
    /// The collection entries the product's archive compiles.
    pub(super) archive: OriginArchive,
    /// The sign-in record of an account product (`account_origin.rs`).
    pub(super) account: Option<String>,
    pub(super) account_images: bool,
    pub(super) account_sources: bool,
    pub(super) account_gestures: bool,
    pub(super) account_clipboard: bool,
    pub(super) account_files: bool,
}

/// Only the standard storage interface can use the account worker's file codec.
fn check_files(plan: &Plan, dir: &Path) -> std::result::Result<(), String> {
    let manifest = contract::Manifest::read(dir)?;
    reject_if!(!manifest.json["grants"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|g| g == "storage.files")) =>
        "Account files require storage.files in app.json grants.".into());
    reject_if!(plan
        .modules
        .iter()
        .any(|row| plan.str(row.package) != "local/storage")
        || !plan.views.is_empty()
        || exact_core_plan::app_sources(plan).is_empty()
        || !dir.join("app.ts").is_file() =>
        "The iOS account host supports local/storage from app.ts only.".into());
    let schema = std::fs::read_to_string(dir.join("modules/storage/module.contract"))
        .map_err(|e| e.to_string())?;
    let standard = exact_module_schema::local::install::files("storage")?
        .into_iter()
        .find(|(path, _)| path == "module.contract")
        .expect("storage has a contract")
        .1;
    reject_if!(!schema.split_whitespace().eq(standard.split_whitespace()) =>
        "Account files require the standard local/storage interface.");
    Ok(())
}

pub(super) fn compile(
    source: &Path,
    target: Target<'_>,
    compiler_error: impl Fn(Vec<CompileError>) -> Failure,
) -> Result<(Plan, SourceMap)> {
    compile_for_build(None, source, target, false, compiler_error).map(|(compiled, _)| compiled)
}

pub(super) fn compile_for_build(
    session: Option<&mut contract::CompileSession>,
    source: &Path,
    target: Target<'_>,
    qualify: bool,
    compiler_error: impl Fn(Vec<CompileError>) -> Failure,
) -> Result<((Plan, SourceMap), Option<Origin>)> {
    // A one-shot build needs the same call and handler locations as the editor.
    let compiled = session
        .unwrap_or(&mut contract::CompileSession::new())
        .compile_path_ported_for_target(source, "ios")
        .map_err(&compiler_error)?;
    let (plan, map) = match &compiled {
        PortCompiled::Ordinary(plan, map) => (plan, map),
        PortCompiled::Collection(app) => (app.plan.plan(), &app.map),
    };
    if let Some((manifest, _)) = map.admitted_manifest() {
        let standalone = !matches!(target, Target::Resident);
        manifest
            .admit_data_actor(standalone, true)
            .and_then(|_| manifest.admit_frame_health_host(standalone))
            .map_err(|why| Failure::finding(why, &["exact", "check", "ios"]))?;
    }
    contract::check_plan_target(plan, "ios", Some(map), source).map_err(compiler_error)?;
    match compiled {
        PortCompiled::Ordinary(plan, map) => {
            let mut plan = fixed_answers(map.compiled_app_root(), plan)
                .map_err(|why| Failure::finding(why, &["exact", "check", "ios"]))?;
            crate::admit::select_scroll_views(&mut plan, &map);
            Ok(((plan, map), None))
        }
        PortCompiled::Collection(compiled) => select_collection(source, target, compiled, qualify)
            .map(|(mapped, origin)| (mapped, Some(origin))),
    }
}

/// Resolve the sources an ordinary iOS product can answer before checking or building it.
pub fn fixed_answers(app: &Path, plan: Plan) -> std::result::Result<Plan, String> {
    use exact_static_web::rust_snapshot;

    if let Some(source) = plan.account_call() {
        return Err(format!(
            "On iOS, `{source}()` requires an origin collection with `partition account keep-sealed`. Display its rows in a virtualized list and build the standalone app, or remove the account calls."
        ));
    }
    let_or_return!(Some(package) = rust_snapshot::fixed_package(app).map_err(|e| e.detail)? =>
        Ok(plan));
    rust_snapshot::apply(app, &package, &plan).map_err(|error| {
        format!(
            "Rust snapshot failed. {}. Prepare rust/answers.json with exact-web-bake snapshot APP.",
            error.detail
        )
    })
}

pub(super) fn admit_mapped(
    (plan, map): &(Plan, SourceMap),
    origin: Option<&Origin>,
    fallback: impl FnOnce(String) -> Failure,
) -> Result<()> {
    use exact_core_link::IosArchive::*;
    let mut gaps = exact_core_link::ProductGaps::default();
    let archive = match origin {
        None => Standalone,
        Some(o) if o.account.is_some() => Account,
        Some(_) => Origin,
    };
    let images = exact_core_link::plan_uses_images(plan)
        || archive != Account && crate::selection::native(plan, "Image");
    exact_core_link::admit_ios_with_sites(plan, images, archive, &mut gaps)
        .map(drop)
        .map_err(|reason| {
            crate::admit::paint_failure(plan, map, &gaps).unwrap_or_else(|| fallback(reason))
        })
}

/// Apply the ordinary standalone iOS build's collection selection to the editor's compiled source.
pub fn admit_ios_collection(
    source: &Path,
    compiled: CompiledCollection,
) -> Result<(Plan, SourceMap)> {
    let app = compiled.directory.clone();
    let (mapped, origin) =
        select_collection(source, Target::Standalone(&app, false), compiled, false)?;
    admit_mapped(&mapped, Some(&origin), |why| {
        refusal(source, origin.range.clone(), why)
    })?;
    Ok(mapped)
}

pub(super) fn select_collection(
    source: &Path,
    target: Target<'_>,
    compiled: CompiledCollection,
    qualify: bool,
) -> Result<((Plan, SourceMap), Origin)> {
    let at_collection = |why| refusal(source, collection_declaration_range(&compiled.map), why);
    reject_if!(compiled.map.admitted_manifest().is_some_and(|(m, _)| m.frame_health_core()) =>
        at_collection("The iOS collection host cannot collect frame_health. \
            Set frame_health.mode to \"off\" in app.json.".into()));
    let account = super::account_origin::select_for(&compiled.directory, &compiled.plan, true)
        .map_err(at_collection)?;
    let (plan, mut origin) =
        Origin::select(source, target, compiled, collection_declaration_range)?;
    if let Some(account) = account {
        origin.account = Some(account.record);
        if super::native_views::local::has_calls(&plan.0) {
            check_files(&plan.0, plan.1.compiled_app_root())
                .map_err(|why| refusal(source, origin.range.clone(), why))?;
            origin.account_files = true;
        }
        origin.account_gestures = super::swift_hooks::needs_gesture_bridge(&plan.0);
        origin.account_clipboard = exact_core_plan::clipboard_writer_required(&plan.0);
        origin.account_images = crate::selection::native(&plan.0, "Image");
        origin.account_sources = !exact_core_plan::app_sources(&plan.0).is_empty()
            && plan.1.compiled_app_root().join("app.ts").is_file();
    } else {
        reject_if!(!qualify => origin.account_required(source));
        reject_if!(unsupported_dialogs(&plan.0, false) =>
            refusal(source, origin.range,
                "The iOS origin qualification archive does not support alerts, dialogs or Back guards. \
                 Remove them from the qualification app.".into()));
    }
    if !origin.account_sources {
        super::app_bytecode::admit_origin(&plan.0, &plan.1)?;
    }
    Ok((plan, origin))
}

pub(super) fn unsupported_dialogs(plan: &Plan, ios_account: bool) -> bool {
    exact_core_plan::back_guards_required(plan)
        || !ios_account
            && (crate::selection::alerts(plan) || exact_core_plan::dialog_commands_required(plan))
}

impl Origin {
    pub(super) fn check_view(&self, styled: bool, scrolling: bool) -> Result<()> {
        reject_if!(!scrolling => "An origin collection requires scroll reports.");
        // AccountOriginStartup passes measureText. OriginStartup needs measureStyledText.
        reject_if!(self.account.is_none() && !styled =>
            "Origin qualification requires styled text.");
        Ok(())
    }

    /// The prefix of the view entries the product's session view, fields included, calls.
    pub(super) fn view_prefix(&self) -> &'static str {
        match self.account {
            Some(_) => "exact_account_view_",
            None => "exact_origin_view_",
        }
    }

    pub(super) fn select(
        source: &Path,
        target: Target<'_>,
        compiled: CompiledCollection,
        locate: impl FnOnce(&SourceMap) -> Option<Range>,
    ) -> Result<((Plan, SourceMap), Self)> {
        let declaration = compiled.plan.declaration();
        let name = &declaration.name;
        let range = locate(&compiled.map);
        let message = match (declaration.authority, target) {
            (SERVED, _) => {
                format!("Apple builds do not yet carry the served collection `{name}`.")
            }
            (ORIGIN, Target::Resident) => {
                format!("Apple's resident host does not yet carry the collection `{name}`.")
            }
            (ORIGIN, Target::Core) => {
                format!("The Apple incremental-core product does not yet carry the collection `{name}`.")
            }
            (ORIGIN, Target::Standalone(app_dir, compile_only)) => {
                let plan = compiled.plan.plan();
                if !crate::selection::app_drawers_requested(plan, app_dir, compile_only) {
                    let archive = OriginArchive::for_envelope(&compiled.envelope)
                        .map_err(|reason| refusal(source, range.clone(), reason.to_string()))?;
                    return Ok((
                        (plan.clone(), compiled.map),
                        Self {
                            envelope: compiled.envelope,
                            range,
                            archive,
                            account: None,
                            account_images: false,
                            account_sources: false,
                            account_files: false,
                            account_gestures: false,
                            account_clipboard: false,
                        },
                    ));
                }
                format!("Apple Canvas products do not yet carry the collection `{name}`.")
            }
            (other, _) => {
                return Err(format!("unexpected authority {other} for collection `{name}`").into())
            }
        };
        Err(refusal(source, range, message))
    }

    pub(super) fn account_required(self, source: &Path) -> Failure {
        let repair = "Keep the same id, fields and order. Add `partition account keep-sealed` after `order`. \
            Declare an `exactAccount()` resource in the root component and configure `oauth2-pkce` in the `auth` block of `app.json`.";
        let message = format!("iOS requires an account partition for origin collections. {repair}");
        Failure::Findings(vec![
            diagnostic(source, self.range, message).expected(repair)
        ])
    }
}

/// The product's own entries for native interactions, under the names that the host calls.
pub(super) fn native_entries(prefix: &str, header: &mut String, registry: &mut String) {
    header.push_str(&format!("bool {prefix}native(void *, const ExactSceneTarget *, uint32_t, uint64_t, const uint8_t *, size_t);\nbool {prefix}native_decision(void *, ExactSceneNativeDecision *);\n"));
    registry.push_str(&format!("let exact_session_native = {prefix}native\nlet exact_session_native_decision = {prefix}native_decision\n"));
}

/// The range of the collection declaration in the source bytes used for this build.
pub fn collection_declaration_range(map: &SourceMap) -> Option<Range> {
    let (file, text, span) = map.collection_source()?;
    let (start, end) = contract::edits::span_byte_range(text, span)?;
    // Apple admission prints the same UTF-8 byte column as the Contract compiler.
    Some(Range {
        file: file.to_string_lossy().into_owned(),
        start,
        end,
        line: span.line as usize,
        column: span.col as usize,
    })
}

fn diagnostic(source: &Path, range: Option<Range>, message: String) -> Diagnostic {
    let message = if range.is_some() {
        message
    } else {
        format!("{}: {message}", source.display())
    };
    let mut diagnostic =
        Diagnostic::new(crate::failure::CHECK_FAILED, message).lost("No Apple app was built.");
    diagnostic.range = range;
    diagnostic
}

fn refusal(source: &Path, range: Option<Range>, message: String) -> Failure {
    let fix = Fix::command(
        "Use an Apple toolchain that carries this collection on the selected product",
        Applicability::None,
        std::env::args(),
    );
    Failure::Findings(vec![diagnostic(source, range, message).fix(fix)])
}
