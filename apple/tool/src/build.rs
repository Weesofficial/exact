use crate::selection;
use crate::{artifact, ledger, root, run, run_swift, sdk_tool, strings, Failure, Result};
use exact_op::Outcome;
use exact_plan::EventKind;
use prebuilt::ResidentKind;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use swift_hooks::swift;

pub fn prebuild(simulator: bool) -> Result<()> {
    prepare_catalogue(simulator).map(drop)
}

pub(crate) use catalogue::prepare as prepare_catalogue;
pub use catalogue::{prepare_host as prebuild_host, HostInputs};
pub use exact_apple_stamp::plist::xml_escape;
pub use exact_module_schema::codegen::pascal_slug;
pub use session_archive::prebuild_ibex_carrier;
#[cfg(test)]
mod tier2_plan_check;
#[cfg(test)]
pub(crate) use tier2_plan_check::core_product_tier2_plan_check;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(crate) use catalogue::device_cargo;
#[cfg(target_os = "macos")]
pub use catalogue::inputs::build_environment;
pub fn prebuild_resident() -> Result<()> {
    prebuilt::prepare(|_| Ok(())).map(|_| ())
}

include!("build/archive_recipes.rs");

mod swift_hooks;
include!("build/modules.rs");

fn build_at(
    options: Options,
    (app, source): (&str, &Path),
    transport: bool,
    unused: bool,
    resident: Option<(&str, &Path, &prebuilt::Recipe)>,
    mut action: BuildAction<'_>,
    selected_canvas: Option<&canvas::CanvasProduct>,
) -> Result<Option<Product>> {
    let compile_only = matches!(action, BuildAction::Compile);
    let mut own = core_product::Selected::for_build(&action, options.development);
    let (qualify_origin, probe) = origin_product::qualification(&action);
    let embedded = own.embedded;
    let source = &std::path::absolute(source)?;
    let app_dir = source
        .parent()
        .ok_or("app source needs a parent directory")?;
    let manifest = if embedded {
        contract::Manifest::default()
    } else {
        contract::Manifest::read(app_dir)
            .map_err(Failure::check)?
            .for_ios()
    };
    let any = manifest
        .updates_use_any_expression("ios")
        .map_err(Failure::check)?;
    // Only a release that takes signed updates pays for them.
    own.config.any_expression =
        any && !options.development && app_dir.join("delivery.json").is_file();
    let shared_host = resident.is_some() || options.reference || own.is_shared_host();
    let frame_health = swift_link::frame_health(&manifest, shared_host)?;
    let manifest_id = publication::manifest_id(&action, &manifest, options)?;
    let products = if manifest.json.pointer("/host/ios/extensions").is_some() {
        let id = manifest_id
            .as_deref()
            .filter(|_| !shared_host)
            .ok_or_else(|| {
                Failure::check(
                    "host.ios.extensions needs a standalone iOS build with an explicit app.id.",
                )
            })?;
        extensions::check(app_dir, &manifest, id, options.simulator)?
    } else {
        Vec::new()
    };
    own.select_companions(&action, &manifest)?;
    if own.watch.is_some() {
        watch::require_target(options.simulator)?;
    }
    let versions = manifest_id
        .as_ref()
        .map(|_| exact_apple_stamp::plist::BundleOverrides::default().versions(&manifest))
        .transpose()
        .map_err(|error| Failure::check(error.message))?;
    let launch_link = launch_link(&manifest.json)?;
    let (mut app_worlds, contact_surfaces) = world::checked_contacts(app_dir, &manifest.json)
        .map_err(|finding| Failure::Admission(vec![finding]))?;
    let mut given = GivenToSurfaces::default();
    let simulator = options.simulator;
    let (platform, _, _) = catalogue::names(simulator);
    let mut admitted = admission::admit(
        &mut own,
        &mut action,
        admission::Request {
            source,
            app_dir,
            manifest: &manifest,
            options,
            platform,
            compile_only,
            qualify_origin,
            shared_host,
            resident,
            selected_canvas,
            app_worlds: &mut app_worlds,
            given: &mut given,
        },
    )?;
    let admission::Admitted {
        compiled,
        origin,
        app_bytecode,
        app_canvas,
        ..
    } = &mut admitted;
    let manifest = compiled
        .as_ref()
        .map_or(std::borrow::Cow::Borrowed(&manifest), |((plan, _), ..)| {
            activities::for_plan(&manifest, plan, origin.is_some())
        });
    let declares_activities = manifest.json.pointer("/live_activities/0").is_some();
    if let Some(origin) = origin.as_mut().filter(|_| own.config.any_expression) {
        origin.archive.code = origin.archive.code.with_any_expression();
    }
    // Account apps dispatch through the door. Their view is never a Session pointer.
    // A shared host links both before it has seen an app's code.
    let resident_live = resident.is_some_and(|(_, _, recipe)| recipe.live);
    let live = own.module_host || resident_live;
    let app_code_present = !shared_host
        && compiled
            .as_ref()
            .is_some_and(|((plan, _), ..)| app_code::uses_any(app_dir, plan));
    let app_code = app_code_present || resident_live;
    let ibex_carrier = live || origin.is_none() && app_bytecode.is_some();
    let app_direct = resident_live
        || (options.development && app_code_present && ibex_carrier)
        || app_code_present && ibex_carrier && app_direct(app_bytecode.as_deref());
    let app_http = live
        || ibex_carrier && app_http(app_bytecode.as_deref())
        || app_code_present && app_code::sends(&manifest.json);
    let app_upload = live || app_http && app_upload(app_bytecode.as_deref());
    let app_download = live || app_http && app_download(app_bytecode.as_deref());
    own.config.app_code = app_code;
    own.config.app_direct = app_direct;
    own.config.app_http = app_http;
    own.config.app_upload = app_upload;
    own.config.app_download = app_download;
    own.config.app_socket = app_socket(app_bytecode.as_deref(), &own.config.data_actor);
    own.config.app_secrets = ibex_carrier && app_secrets(app_bytecode.as_deref());
    let (dedicated, mut session_archive) = own.select_session_archive(
        compiled.as_ref().map(|((plan, _), _, _)| plan),
        origin.is_some() || resident.is_some() || !app_canvas.drawers.is_empty(),
        ibex_carrier,
        options.development.then_some(app_dir),
    );
    if let Some(archive) = &mut session_archive {
        archive.activities &= declares_activities;
        archive.app_direct = app_direct;
        archive.app_http = app_http;
        archive.app_upload = app_upload;
        archive.app_download = app_download;
        archive.app_secrets = own.config.app_secrets;
    }
    let inputs = BuildInputs {
        options,
        app,
        source,
        app_dir,
        transport,
        unused,
        resident,
        selected_canvas,
        own,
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
        session_archive,
    };
    match action {
        BuildAction::SignPath { out, prepare } => {
            actor::signed_product(inputs, out, prepare, products).map(Some)
        }
        _ => product_build::link(inputs, action),
    }
}

struct BuildInputs<'a> {
    options: Options,
    app: &'a str,
    source: &'a Path,
    app_dir: &'a Path,
    transport: bool,
    unused: bool,
    resident: Option<(&'a str, &'a Path, &'a prebuilt::Recipe)>,
    selected_canvas: Option<&'a canvas::CanvasProduct>,
    own: core_product::Selected,
    probe: Option<origin_product::Probe<'a>>,
    shared_host: bool,
    frame_health: &'static str,
    manifest_id: Option<String>,
    versions: Option<(String, String)>,
    launch_link: bool,
    app_worlds: BTreeMap<String, String>,
    contact_surfaces: BTreeMap<String, u8>,
    given: GivenToSurfaces,
    manifest: std::borrow::Cow<'a, contract::Manifest>,
    admitted: admission::Admitted,
    declares_activities: bool,
    ibex_carrier: bool,
    dedicated: bool,
    session_archive: Option<SessionArchive>,
}

mod product_build;

#[path = "../../transport/build.rs"]
mod transport;
pub use transport::{byte_specimens, carrier_bindings};

#[cfg(test)]
#[path = "launch_link_tests.rs"]
mod launch_link_tests;

#[cfg(test)]
mod origin_tests;

#[cfg(test)]
mod origin_product_tests;

#[cfg(test)]
mod prebuilt_reader_tests;
