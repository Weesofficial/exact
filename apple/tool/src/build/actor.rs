//! Standalone products link the selected source into a private archive.
use super::{app_bytecode, publication, BuildAction, Failure, Options, Product};
use crate::sign::Extensions;
use exact_apple_stamp::{
    plist::Entitlements,
    stamp::{SignBundle, Staged},
    SdkTarget, StampError,
};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::path::Path;

pub fn check(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Result<(), String> {
    check_module(plan, map, false)
}

pub fn check_module(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    release: bool,
) -> Result<(), String> {
    app_bytecode::resolve(map.compiled_app_root(), plan, map, !release, false).map(drop)
}

/// Link the app of `exact dev ios` that no prebuilt host runs. The next build in `out` keeps the
/// executable while nothing that the link reads changes.
pub fn link_interactive(app: &Path, out: &Path) -> super::Result<Product> {
    if !out.exists() {
        crate::first_build();
    }
    let action = BuildAction::LinkPath {
        core: true,
        out: Some(out),
    };
    Options::development(true).link_standalone("actor", &app.join("app.contract"), action)
}

pub fn has_widget_bundle(manifest: &contract::Manifest) -> bool {
    [
        "/widgets/0",
        "/live_activities/0",
        "/controls/0",
        "/host/ios/widgetBundle",
    ]
    .iter()
    .any(|key| manifest.json.pointer(key).is_some())
}

pub(super) type Prepare<'a> =
    dyn Fn(&Entitlements, Extensions) -> super::Result<Box<SignBundle>> + 'a;

pub(super) fn signing_error(error: StampError) -> Failure {
    use exact_diag::{ids, Applicability, Diagnostic, Fix};
    let unsigned = ["exact", "build", "ios", "--sdk", "device", "--unsigned"];
    Failure::Admission(vec![Diagnostic::new(
        ids::BUILD_SIGNING_UNAVAILABLE,
        error.to_string(),
    )
    .lost("No iOS app bundle was produced.")
    .fix(Fix::command(
        "Build for external signing",
        Applicability::PossiblyWrong,
        unsigned,
    ))])
}

pub fn link(
    request: &Request,
    prepare: impl Fn(&Path, &Entitlements, Extensions) -> Result<Box<SignBundle>, StampError>,
) -> super::Result<Outcome> {
    let (sdk, mut outcome) =
        exact_apple_stamp::classify::standalone_plan(request).map_err(Failure::check)?;
    return_if!(request.flag("plan") => Ok(outcome));
    let simulator = sdk == SdkTarget::Simulator;
    let signing = request.string("sign-identity").is_some();
    let out = crate::sign::ios_output(request, sdk);
    let options = if request.flag("release") {
        Options::release(simulator)
    } else {
        Options::development(simulator)
    };
    let source = request.cwd.join("app.contract");
    let signer =
        |app: &Entitlements, extensions| prepare(&out, app, extensions).map_err(signing_error);
    let action = if signing {
        BuildAction::SignPath {
            out: &out,
            prepare: &signer,
        }
    } else {
        BuildAction::LinkPath {
            core: true,
            out: Some(&out),
        }
    };
    let product = options.link_standalone("actor", &source, action)?;
    if !simulator && !signing {
        publication::signing_artifacts(&mut outcome, &product)?;
    }
    let bundle = product.bundle;
    outcome.result["bundle"] = json!(bundle);
    outcome.result["signed"] = json!(simulator || signing);
    outcome.text = format!("Linked {}", bundle.display());
    Ok(outcome)
}

pub(super) fn entitlements(
    own: &super::core_product::Selected,
    manifest: &contract::Manifest,
    identifier: &str,
    options: Options,
    origin: Option<&super::origin::Origin>,
) -> Entitlements {
    // Kept secrets live in the app's private Keychain group, as account records do.
    let account = origin.is_some_and(|origin| origin.account.is_some())
        || own.config.app_secrets
        || own
            .config
            .queries
            .as_deref()
            .is_some_and(super::queries::Selection::keeps_secrets);
    let sdk = if options.simulator {
        SdkTarget::Simulator
    } else {
        SdkTarget::Device
    };
    own.packages
        .ios_entitlements(manifest, identifier, sdk, options.development, account)
}

/// Only the verified app and its receipt leave the private build directory.
pub(super) fn signed_product(
    inputs: super::BuildInputs<'_>,
    out: &Path,
    prepare: &Prepare<'_>,
    compiled: Vec<super::extensions::Compiled>,
) -> super::Result<Product> {
    let identifier = inputs.manifest_id.as_deref().expect("checked signing ID");
    let mut app = entitlements(
        &inputs.own,
        &inputs.manifest,
        identifier,
        inputs.options,
        inputs.admitted.origin.as_ref(),
    );
    // The selected activities are known before the link emits their push registry.
    if inputs.manifest.takes_activity_pushes() {
        app.enable_push(true);
    }
    let reads = inputs
        .admitted
        .share_handler
        .as_ref()
        .is_some_and(|h| !h.secrets.is_empty());
    let extensions = publication::declared_extensions(
        &app,
        &inputs.manifest,
        reads,
        compiled,
        SdkTarget::Device,
    );
    let signer = prepare(&app, extensions)?;
    let stage = Staged::new(out, SdkTarget::Device, true).map_err(|e| Failure::check(e.message))?;
    let work = tempfile::tempdir_in(stage.path())?;
    let action = BuildAction::LinkSigned {
        out: work.path(),
        signer,
    };
    let mut signed =
        super::product_build::link(inputs, action)?.ok_or("signed build ended before linking")?;
    let bundle = signed.bundle;
    let name = bundle.file_name().unwrap();
    std::fs::rename(&bundle, stage.path().join(name))?;
    work.close()?;
    signed.bundle = out.join(name);
    signed.executable = signed.bundle.join(signed.executable.file_name().unwrap());
    let mut receipt = json!(signed);
    receipt["signed"] = true.into();
    receipt["distributable"] = false.into();
    publication::write_pretty(stage.path().join("product.json"), &receipt)?;
    stage.publish().map_err(|e| Failure::check(e.message))?;
    Ok(signed)
}
