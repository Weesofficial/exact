//! Link app-owned Android providers from the resolved plan (LLP 1172.008.003 D2–D3).
//! Kotlin checks the generated references against isolated provider sources.
mod account;
mod providers;
mod vision;
use providers::{
    clipboard_sources, google_client, granted, passkey_sources, permitted, retain_reached,
};
pub(crate) mod activities;
pub(crate) mod car;
mod catalog;
pub(crate) mod wear;
use crate::Result;
use exact_module_schema::codegen::{declared_ids, id_type, kotlin_id};
use exact_module_schema::local::bluetooth;
use exact_module_schema::{local, BundleContribution, ModuleSchema, Target, TypeRef};
use exact_pkg_clipboard as clipboard;
use exact_pkg_contacts as contacts;
use exact_pkg_device as device;
use exact_pkg_in_app_browser as browser;
use exact_pkg_local_auth as local_auth;
use exact_pkg_local_network as local_network;
use exact_pkg_location as location;
use exact_pkg_notifications as notifications;
use exact_pkg_passkeys as passkeys;
use exact_pkg_photos as photos;
use exact_pkg_sign_in as sign_in;
use library::Library;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;

const RUNTIME: &str = include_str!("../../../modules/android-runtime/ExactModules.kt");
const API: &str = "package exact.android.app\n\nimport exact.android.*\n\n";
/// How the generated entry calls the bindings of a provider.
const INVOKE: &str = "invokeExact(context, operation, arguments, command) { bytes, latest -> emitSample(context, bytes, latest) }";

/// The Kotlin type, reader and writer for one wire value.
fn codec(t: &TypeRef, value: &str, depth: usize) -> Result<(String, String, String)> {
    use TypeRef::*;
    let scalar = |ty: &str, method: &str| {
        (
            ty.into(),
            format!("args.{method}()"),
            format!("out.{method}({value})"),
        )
    };
    let var = format!("item{depth}");
    Ok(match t {
        Unit => scalar("Unit", "unit"),
        Bool => scalar("Boolean", "boolean"),
        Int { .. } => scalar("Long", "integer"),
        Float { .. } => scalar("Double", "number"),
        Id { entity } => {
            let ty = id_type(entity).to_string();
            let read = format!("{ty}(args.text())");
            (ty, read, format!("out.text({value}.value)"))
        }
        String { .. } => scalar("String", "text"),
        Bytes { .. } => scalar("ByteArray", "bytes"),
        Handle { .. } => return Err("Android local calls cannot encode handles".into()),
        Named { name } => (
            format!("`{name}`"),
            format!("get_{name}(args)"),
            format!("put_{name}(out, {value})"),
        ),
        Option { inner } => {
            if matches!(**inner, Option { .. }) {
                return Err("Android providers cannot distinguish nested options".into());
            }
            let (ty, read, write) = codec(inner, &var, depth + 1)?;
            (
                format!("{ty}?"),
                format!("args.option {{ {read} }}"),
                format!("out.option({value}) {{ {var} -> {write} }}"),
            )
        }
        List { item, max_len } => {
            let limit = max_len.unwrap_or(u32::MAX).min(i32::MAX as u32);
            let (ty, read, write) = codec(item, &var, depth + 1)?;
            (
                format!("List<{ty}>"),
                format!("args.list({limit}) {{ {read} }}"),
                format!("out.list({value}, {limit}) {{ {var} -> {write} }}"),
            )
        }
    })
}

/// `provider` is the package and class of a standard provider, which has its own types.
fn bindings(
    schema: &ModuleSchema,
    pkg: &str,
    provider: Option<(&str, &str)>,
) -> Result<Option<String>> {
    // Generate the whole selected slice in wire name order, including unused operations.
    fn arg(f: &exact_module_schema::FieldDecl) -> (&str, Cow<'_, TypeRef>) {
        (&f.name, Cow::Borrowed(&f.ty))
    }
    let receiver = if provider.is_some() { "this" } else { pkg };
    let mut calls = BTreeMap::new();
    for op in &schema.operations {
        let args = op.args.iter().map(arg).collect();
        calls.insert(op.name.clone(), (args, &op.result, None));
    }
    for value in &schema.published_values {
        calls.insert(value.name.clone(), (Vec::new(), &value.ty, None));
    }
    for stream in &schema.streams {
        let name = &stream.name;
        let (ty, _, encode) = codec(&stream.item, "sample", 0)?;
        use exact_module_schema::StreamContract;
        let latest = matches!(stream.contract, StreamContract::LatestValue { .. });
        let args: Vec<_> = stream.args.iter().map(arg).collect();
        let passed: String = (0..args.len()).map(|i| format!(", a{i}")).collect();
        let call = format!("{receiver}.`{name}`(context{passed}) {{ sample: {ty} ->\n            val out = Answer()\n            {encode}\n            emit(out.finish(), {latest})\n        }}");
        calls.insert(name.clone(), (args, &stream.item, Some(call)));
    }
    for view in &schema.views {
        let tag = local::view_tag(&schema.package_id, &view.name);
        for cmd in &view.commands {
            // The view gets a map of names to values, where an ID is its string.
            let wire = |f| (arg(f).0, Cow::Owned(f.ty.wire()));
            let mut fields: Vec<_> = cmd.args.iter().map(wire).collect();
            let pairs = fields
                .iter()
                .enumerate()
                .map(|(i, (key, _))| format!("\"{key}\" to a{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let operation = &cmd.name;
            let target = fields.len();
            let mut call =
                format!("command(\"{tag}\", a{target}, \"{operation}\", mapOf({pairs}))");
            call += &match cmd.answers() {
                true => format!(" as {}", codec(&cmd.result, "", 0)?.0),
                false => ".let {}".into(),
            };
            let target = TypeRef::String { max_bytes: None };
            fields.push(("target", Cow::Owned(target)));
            let name = format!("{}.{}", view.name, cmd.name);
            calls.insert(name, (fields, &cmd.result, Some(call)));
        }
    }
    if calls.is_empty() {
        return Ok(None);
    }
    let mut src = format!("package {pkg}\n\nimport exact.android.ExactModuleContext\nimport exact.android.ExactCommand\nimport exact.android.app.Arguments\nimport exact.android.app.Answer\n\n");
    if let Some((package, _)) = provider {
        src.push_str(&format!("import {package}.*\n\n"));
    }
    let mut shapes: Vec<_> = schema.shapes.iter().collect();
    if provider.is_some() {
        let slices: Vec<_> = schema.slices.iter().map(|s| s.name.as_str()).collect();
        let types = exact_module_schema::codegen::reachable_types(schema, &slices);
        shapes = types.shapes;
        for e in types.enums {
            let name = &e.name;
            src.push_str(&format!(
                "private fun put_{name}(out: Answer, v: {name}) = out.text(v.wire)\n"
            ));
            let named = |ty: &TypeRef| matches!(ty, TypeRef::Named { name } if *name == e.name);
            let mut fields = schema.operations.iter().flat_map(|op| &op.args);
            if fields
                .any(|f| named(&f.ty) || matches!(&f.ty, TypeRef::Option { inner } if named(inner)))
            {
                src.push_str(&format!(
                    "private fun get_{name}(args: Arguments) = args.text().let {{ text -> {name}.values().first {{ it.wire == text }} }}\n"
                ));
            }
        }
    } else {
        for entity in declared_ids(schema) {
            src.push_str(&kotlin_id(entity));
        }
        for name in schema.enums.iter().map(|e| &e.name) {
            src.push_str(&format!("private fun put_{name}(out: Answer, v: String) = out.text(v)\nprivate fun get_{name}(args: Arguments) = args.text()\ninternal typealias `{name}` = String\n"));
        }
    }
    for shape in shapes {
        let name = &shape.name;
        let count = shape.fields.len();
        let mut fields = Vec::new();
        for f in &shape.fields {
            fields.push(format!("val `{}`: {}", f.name, codec(&f.ty, "", 0)?.0));
        }
        let mut read = Vec::new();
        let mut write = Vec::new();
        let mut wire_fields = shape.fields.iter().collect::<Vec<_>>();
        wire_fields.sort_by_key(|f| &f.name);
        for f in wire_fields {
            let (_, get, put) = codec(&f.ty, &format!("v.`{}`", f.name), 0)?;
            // Kotlin evaluates named arguments as written: in wire order.
            read.push(format!("`{}` = {get}", f.name));
            write.push(put);
        }
        if provider.is_none() {
            let class = if count == 0 { "class" } else { "data class" };
            src.push_str(&format!(
                "{class} `{name}`({})\nprivate fun get_{name}(args: Arguments) = args.record({count}) {{ `{name}`({}) }}\n",
                fields.join(", "), read.join(", ")
            ));
        }
        src.push_str(&format!(
            "private fun put_{name}(out: Answer, v: `{name}`) = out.record({count}) {{\n    {}\n}}\n",
            write.join("\n    ")
        ));
    }
    let owner = provider.map_or(String::new(), |(_, name)| format!("{name}."));
    src.push_str(&format!("internal suspend fun {owner}invokeExact(context: ExactModuleContext, operation: String, bytes: ByteArray, command: ExactCommand, emit: suspend (ByteArray, Boolean) -> Unit): ByteArray {{\n    val args = Arguments(bytes)\n    val out = args.answer()\n    when (operation) {{\n"));
    for (name, (args, result, command)) in calls {
        let count = args.len();
        src.push_str(&format!(
            "        \"{name}\" -> {{\n            args.start({count})\n"
        ));
        let mut params = vec!["context".to_string()];
        // Contract lowers keyword arguments to one record, ordered by public field name.
        let mut wire = args.iter().enumerate().collect::<Vec<_>>();
        wire.sort_by_key(|(_, (name, _))| *name);
        for (i, (_, field)) in wire {
            let (ty, read, _) = codec(field, "", 0)?;
            src.push_str(&format!("            val a{i}: {ty} = {read}\n"));
        }
        params.extend((0..args.len()).map(|i| format!("a{i}")));
        let invoke =
            command.unwrap_or_else(|| format!("{receiver}.`{name}`({})", params.join(", ")));
        let (ty, _, put) = codec(result, "value", 0)?;
        src.push_str(&format!(
            "            args.end()\n            val value: {ty} = {invoke}\n            {put}\n        }}\n"
        ));
    }
    src.push_str(
        "        else -> error(\"Unknown local operation\")\n    }\n    return out.finish()\n}\n",
    );
    Ok(Some(src))
}

/// The part of a package that one slice declares.
fn slice_of(schema: &ModuleSchema, name: &str) -> ModuleSchema {
    let mut part = schema.clone();
    part.slices.retain(|s| s.name == name);
    part.operations.retain(|op| op.slice == name);
    part.streams.retain(|s| s.slice == name);
    part
}

fn output(cmd: &mut Command, label: &str) -> Result<Vec<u8>> {
    #[cfg(not(test))]
    let output = cmd.output();
    #[cfg(test)]
    let output = sdk_tests::python::output(cmd);
    let output = output.map_err(|e| format!("{label}: {e}"))?;
    if !output.status.success() {
        bail!("{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(output.stdout)
}

fn write(dir: &Path, name: &str, src: impl AsRef<[u8]>) -> Result<()> {
    fs::write(dir.join(name), src).map_err(|e| format!("staging {name}: {e}"))
}

fn kotlin_literals<'a>(values: impl IntoIterator<Item = &'a String>) -> Result<String> {
    let names = values.into_iter().map(|s| protocol::literal(s));
    Ok(names.collect::<Result<Vec<_>>>()?.join(", "))
}

/// The branch that lets one operation ask for a permission after a press.
fn prompt(id: &str, operation: &str, permission: &str) -> String {
    format!("        \"{id}/{operation}\" -> setOf(\"{permission}\")\n")
}

/// An operation that shows something above the app, with the permissions that it can ask for.
fn presented(id: &str, operation: &str, permissions: &str) -> String {
    format!("        \"{id}/{operation}\" -> setOf<String>({permissions})\n")
}

fn needs_window_extensions(plan: &exact_plan::Plan) -> bool {
    use exact_plan::{bytecode::instructions, BindingKind, Opcode, StrId};

    if !plan.route_splits.is_empty() {
        return true;
    }
    let reads_fold = |id| {
        matches!(
            plan.str(plan.field(id).name),
            "devicePosture"
                | "horizontalViewportSegments"
                | "verticalViewportSegments"
                | "segments"
        )
    };
    if plan.resources.iter().any(|res| {
        plan.str(res.source) == "exactViewport" && plan.type_(res.ty).fields.iter().any(reads_fold)
    }) {
        return true;
    }

    // A style can interpolate a live value into a segment length. Follow its
    // inputs so a literal in a label alone never opts the app in.
    let mut pending: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Style)
        .map(|b| b.expr)
        .collect();
    let mut seen = HashSet::new();
    while let Some(code) = pending.pop() {
        if !seen.insert(code) {
            continue;
        }
        for ins in instructions(plan.code(code)).flatten() {
            let id = ins.args[0] as u32;
            match ins.op {
                Opcode::Str if plan.str(StrId(id)).contains("viewport-segment-") => return true,
                Opcode::LoadDerive => pending.push(plan.derives[id as usize].body),
                Opcode::LoadSlot => pending.push(plan.slots[id as usize].init),
                _ => {}
            }
        }
    }
    false
}

/// What the release record of an APK with this plan holds, for `exact module inspect`.
pub fn inspect(app: &Path, plan: &exact_plan::Plan) -> Result<local::Release> {
    match push::release(app, plan)? {
        Some(release) => Ok(release),
        None => local::inspect(app, plan, Target::Android),
    }
}

/// Whether the app starts this module with its process (LLP 1172.008.003 D2).
fn launches(app: &Path, schema: &ModuleSchema, library: Option<&Library>) -> Result<bool> {
    let launches = local::launches(app, schema)?;
    reject_if!(launches && library.is_some() =>
        "{} requires {}, which needs a provider written in Kotlin", schema.package_id, local::LAUNCH);
    Ok(launches)
}

/// Whether Android can reach a view of this package. An app's own module needs no Kotlin for the
/// views that the app shows only on other platforms.
pub(crate) fn shows_views(plan: &exact_plan::Plan, id: &str) -> bool {
    !local::app_owned(id) || plan.views.iter().any(|v| plan.str(v.package) == id)
}

/// Inspect selected modules without running Gradle or publishing provider files.
pub fn check_manifests(plan: &exact_plan::Plan, app: &Path, min_sdk: u32) -> Result<()> {
    crate::world_table::check_world(app, plan)?;
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    let packages = local::native_packages(plan)?;
    let routes = local::protocol_routes(&root)?;
    let web = protocol::web_links(&root)?;
    contract::native::check_protocol_routes(plan, &routes)?;
    let config = crate::hybrid_verify::app_config(app)?;
    let car = car::declared(app, &config)?;
    let wear = wear::declared(app, &config)?;
    let catalog = catalog::declared(app, &config)?;
    if push::used(plan) {
        push::settings(&root, &crate::hybrid_verify::hybrid_package(&config)?)?;
    }
    let has_module = packages.values().any(|id| local::app_owned(id));
    let mut libraries = if has_module {
        libraries::Libraries::for_app(&root, &routes, &web, car.is_some(), wear.is_some())?
    } else {
        Default::default()
    };
    for id in packages.into_values().filter(|id| id.starts_with("local/")) {
        if let local::media::PACKAGE_ID
        | app_icon::ID
        | clipboard::PACKAGE_ID
        | contacts::PACKAGE_ID
        | device::PACKAGE_ID
        | local_auth::PACKAGE_ID
        | local_network::PACKAGE_ID
        | bluetooth::PACKAGE_ID
        | location::PACKAGE_ID
        | notifications::PACKAGE_ID
        | passkeys::PACKAGE_ID
        | photos::PACKAGE_ID
        | sign_in::PACKAGE_ID
        | language_model::ID
        | vision::ID
        | scanner::ID = local::provider_interface(id)
        {
            granted(plan, id, &root)?;
            continue;
        }
        if local::provider_interface(id) == local::sensors::PACKAGE_ID {
            local::sensors::linked(plan, id)?;
            continue;
        }
        if id == local::MAPS_PROVIDER {
            let config = crate::hybrid_verify::app_config(app)?;
            maps::style(&config, &root)?;
            maps::points(plan, &config, &root)?;
            continue;
        }
        if !local::app_owned(id) {
            continue;
        }
        let module = root.join("modules").join(local::slug(id)?);
        let mut schema = local::load(&root, id, Target::Android)?;
        local::check_operation_modes(plan, &schema)?;
        let library = Library::select(&root, &schema)?;
        launches(&root, &schema, library.as_ref())?;
        if let Err(error) = libraries.inspect(&root, &module, None, &mut schema, min_sdk) {
            libraries.refusals.push(error);
        }
    }
    if car.is_some() || catalog.is_some() {
        car::check_descriptor(&mut libraries);
    }
    if let Some(browser) = catalog {
        browser.check(has_module)?;
    }
    if let Some(wear) = wear {
        wear.check(&mut libraries, has_module);
    }
    if let Some(car) = car {
        car::check(&car, &mut libraries);
    }
    if language_model::provider(plan).is_some() {
        language_model::shared_lock(&root, plan)?;
        libraries.check_package_removals(language_model::MANIFEST);
    }
    if vision::provider(plan).is_some() {
        libraries.check_package_removals(vision::MANIFEST);
    }
    libraries.check(&crate::hybrid_verify::hybrid_package(&config)?)
}

/// Stage a fresh directory outside the app. Publish it only after every provider passed.
pub fn stage_android_native_views(
    plan: &exact_plan::Plan,
    app: &Path,
    out: &Path,
) -> Result<usize> {
    stage_hybrid(plan, app, out, None).map(|(count, _)| count)
}

/// Return the API used to admit providers so the remaining build steps use the same minimum.
/// `module` is the bytecode of `app.ts`, unless the APK permits all plain HTTP.
pub fn stage_hybrid(
    plan: &exact_plan::Plan,
    app: &Path,
    out: &Path,
    module: Option<&[u8]>,
) -> Result<(usize, u32)> {
    stage_or_check(plan, app, Some(out), module, false)
}

pub(crate) fn stage_or_check(
    plan: &exact_plan::Plan,
    app: &Path,
    out: Option<&Path>,
    module: Option<&[u8]>,
    offline: bool,
) -> Result<(usize, u32)> {
    stage_or_check_with_cleartext(plan, app, out, module, offline, false)
}

/// Without an output directory, check whether the resource linker can build the
/// manifest on its own. It can set supportsRtl but cannot generate providers.
pub(crate) fn stage_or_check_with_cleartext(
    plan: &exact_plan::Plan,
    app: &Path,
    out: Option<&Path>,
    module: Option<&[u8]>,
    offline: bool,
    allow_cleartext: bool,
) -> Result<(usize, u32)> {
    let config = crate::hybrid_verify::app_config(app)?;
    let credentials = push::credential_manager(plan, &config)?;
    let icons = app_icon::read(app, &config)?;
    let world = crate::world_table::parse_worlds_value(&config)?;
    crate::world_table::surfaces::admit(&config, plan)?;
    // A shader canvas runs on every Android version that an app without one does.
    let draws = world.is_some() || !crate::world_table::surfaces::declared(&config)?.is_empty();
    let target = contract::Manifest::android_target(&config)?;
    let min_sdk = crate::hybrid_verify::minimum_sdk(&config, draws)?;
    let packages = local::native_packages(plan)?;
    let mut providers = String::new();
    let mut views = String::new();
    let mut calls = String::new();
    let mut presentations = String::new();
    let mut destroy = String::new();
    let mut sources = 0;
    let has_views = exact_core_link::plan_uses_native_views(plan);
    let routes = local::protocol_routes(app)?;
    let web = protocol::web_links(app)?;
    let open_url = exact_core_link::android_open_url(plan, app, false)
        .map_err(|(key, message)| format!("{key}: {message}"))?;
    let captures = crate::canvas_capture(plan, app)
        .map_err(|refusal| format!("{}: {}", refusal.key, refusal.message))?;
    let shown = crate::show_file(plan, app).map_err(|e| format!("{}: {e}", crate::SHOW_FILE))?;
    let orientation = crate::activity::orientation(app)?;
    let document = protocol::validate(plan, &routes, &web)?;
    let has_local = packages.values().any(|id| id.starts_with("local/"));
    let has_account = plan.account_call().is_some();
    let folds = needs_window_extensions(plan);
    let tabs = webkit::used(plan);
    // An app that calls nothing in its `app.ts` ships without the bytecode.
    let module = module.filter(|_| exact_core_plan::has_app_sources(plan));
    let app_code_present = crate::app_code::uses_any(app, plan);
    let app_code_sends = crate::app_code::sends_http(app, &config);
    if offline {
        network::check_offline_with_app_code(plan, module, app_code_present, app_code_sends)?;
    }
    let plain_http = if allow_cleartext {
        None
    } else {
        let http = network::with_video(
            crate::app_code::plain_http(app, &config)?,
            exact_core_plan::native_tables::video_start(plan),
        );
        network::config(network::sends(module)?, &http)
    };
    let picture = exact_core_plan::native_tables::android_picture(plan);
    let rtl = out.is_some() && crate::hybrid_verify::rtl_locale(plan);
    let car = car::declared(app, &config)?;
    let wear = wear::declared(app, &config)?;
    let catalog = catalog::declared(app, &config)?;
    let activities = activities::used(plan, &config);
    let needs_activity = (out.is_some() && target != crate::TARGET_SDK)
        || offline
        || !icons.is_empty()
        || activities
        || orientation.is_some()
        || open_url.is_some()
        || captures.is_some()
        || folds
        || plain_http.is_some()
        || picture
        || rtl
        || car.is_some()
        || catalog.is_some()
        || wear.is_some()
        || (out.is_some() && plan.locales.len() > 1);
    let linked = !(routes.is_empty() && web.is_empty());
    if !has_account && !has_views && !has_local && !linked && !needs_activity && !tabs {
        return Ok((0, min_sdk));
    }
    let out = out.ok_or(if icons.is_empty() {
        "Android resource linking does not support generated host providers."
    } else {
        "Build an app with alternate_icons for Android on macOS or Linux, or remove alternate_icons."
    })?;
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    let parent = out
        .parent()
        .ok_or("missing staging parent")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if parent.starts_with(&root) || out.symlink_metadata().is_ok() {
        return Err("Android staging requires a fresh directory outside the app".into());
    }
    let tmp = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
    let dir = tmp.path();
    let account = if has_account {
        sources += 1;
        account::stage(&root, plan, dir, &mut calls, &mut presentations)?
    } else {
        String::new()
    };
    let mut custom_tabs = false;
    let mut photo_picker = false;
    let mut photo_library = false;
    let mut chooses_icon = false;
    let mut scanned = false;
    let mut media_linked = false;
    let mut shared_take = false;
    let mut analyze_video = false;
    let pushes = push::used(plan);
    let mut prompts = String::new();
    let mut permissions = BTreeSet::new();
    let mut held = String::new();
    let mut closes = Vec::new();
    let mut camera = false;
    let mut bluetooth_manifest = None;
    let mut starts = String::new();
    let has_module = packages.values().any(|id| local::app_owned(id));
    let mut libraries = if has_module {
        libraries::Libraries::for_app(&root, &routes, &web, car.is_some(), wear.is_some())?
    } else {
        Default::default()
    };
    for (idx, (&ext, &id)) in packages.iter().enumerate() {
        if !id.starts_with("local/") {
            continue;
        }
        if local::provider_interface(id) == local::media::PACKAGE_ID {
            if media_linked {
                continue;
            }
            media_linked = true;
            let (schema, asked) = granted(plan, id, &root)?;
            if let Some(view) = schema.views.first() {
                let tag = local::view_tag(id, &view.name);
                views.push_str(&format!("            \"{tag}\" to exact.modules.exact_media.photo.viewfinder(context),\n"));
            }
            let staged = media::stage(id, &schema, &asked, dir)?;
            shared_take = staged.shared_take;
            calls.push_str(&staged.calls);
            presentations.push_str(&staged.presentations);
            held.push_str(&staged.held);
            closes.extend(staged.closes);
            sources += staged.sources;
            camera |= staged.camera;
            permissions.extend(asked);
            continue;
        }
        if local::provider_interface(id) == device::PACKAGE_ID {
            // Only the calls of `core` need the permission.
            let (schema, permission) = granted(plan, id, &root)?;
            let mut receivers = Vec::new();
            // Functions of the package answer these. The class below answers the network.
            let mut plain = schema.clone();
            plain.slices.retain(|slice| slice.name != device::CORE);
            plain.operations.retain(|op| op.slice != device::CORE);
            // Android only records exits of previous processes. The initial
            // list is the final answer for the lifetime of this process.
            for stream in plain.streams.drain(..).filter(|s| s.slice == device::EXITS) {
                plain
                    .operations
                    .push(exact_module_schema::OperationDecl::reading(
                        &stream.name,
                        &stream.slice,
                        stream.args,
                        stream.item,
                    ));
            }
            if !plain.slices.is_empty() {
                let slices: Vec<_> = plain.slices.iter().map(|s| s.name.as_str()).collect();
                let types = exact_module_schema::codegen::reachable_types(&schema, &slices);
                plain.shapes = types.shapes.into_iter().cloned().collect();
                plain.enums.clear();
                let package = "exact.modules.exact_device";
                receivers.push(package);
                let bindings = bindings(&plain, package, None)?.ok_or("Missing operation")?;
                write(dir, "DeviceCalls.kt", &bindings)?;
                sources += 1;
                for (slice, name, source) in [
                    (device::EXITS, "ExitReasons.kt", device::ANDROID_EXIT_SOURCE),
                    (device::PIN, "PinWidget.kt", device::ANDROID_PIN_SOURCE),
                ] {
                    if slices.contains(&slice) {
                        write(dir, name, source)?;
                        sources += 1;
                    }
                }
                for op in plain
                    .operations
                    .iter()
                    .filter(|op| op.requires_user_activation)
                {
                    presentations.push_str(&presented(id, &op.name, ""));
                }
            }
            if schema.slice(device::CORE).is_some() {
                // The permission is granted at install, so no call asks for it.
                permissions.extend(permission);
                let core = slice_of(&schema, device::CORE);
                let interface = exact_module_schema::codegen::generate_kotlin(&core, device::CORE)?;
                write(dir, "DeviceSlice.kt", &interface.content)?;
                write(dir, "ModuleRuntime.kt", RUNTIME)?;
                for (name, source) in device::ANDROID_SOURCES {
                    write(dir, name, source)?;
                }
                held.push_str(
                    "    private val device = exact.modules.exact_device.DeviceProvider()\n",
                );
                closes.push("device.close()");
                let provider = Some(("exact.modules.exact_device", "DeviceProvider"));
                let bindings = bindings(&core, "exact.android.app", provider)?
                    .ok_or("Missing device operations")?;
                write(dir, "DeviceBindings.kt", &bindings)?;
                sources += 5;
                receivers.push("device");
            }
            let call = match receivers[..] {
                [package, core] => {
                    let names = plain.operations.iter();
                    let named = names.map(|op| format!("operation == \"{}\"", op.name));
                    let named = named.collect::<Vec<_>>().join(" || ");
                    format!("if ({named}) {package}.{INVOKE} else {core}.{INVOKE}")
                }
                _ => format!("{}.{INVOKE}", receivers.concat()),
            };
            calls.push_str(&format!("        \"{id}\" -> {call}\n"));
            continue;
        }
        if local::provider_interface(id) == notifications::PACKAGE_ID {
            // An app that only removes reminders asks for nothing.
            let (schema, permission) = granted(plan, id, &root)?;
            write(dir, "ReminderProvider.kt", notifications::ANDROID_SOURCE)?;
            let settings = if pushes {
                // A build can override the package that app.json names.
                let package = crate::hybrid_verify::build_package()
                    .or_else(|_| crate::hybrid_verify::hybrid_package(&config))?;
                Some(push::settings(&root, &package)?)
            } else {
                None
            };
            let mut channels = channels::stage(&root, dir, settings)?;
            if pushes {
                push::sources(dir, &channels, !schema.streams.is_empty(), &config)?;
                channels = format!("{}.pushChannels", notifications::KOTLIN_PACKAGE);
            }
            if push::waits(plan) {
                write(
                    dir,
                    "ReminderAlarms.kt",
                    notifications::ANDROID_ALARMS_SOURCE,
                )?;
                channels = format!(
                    "{}, {}.ReminderAlarms()",
                    Some(channels.as_str())
                        .filter(|c| !c.is_empty())
                        .unwrap_or("emptyList()"),
                    notifications::KOTLIN_PACKAGE
                );
                // Without one of them, Android can deliver an alarm an hour late.
                for name in ["USE_EXACT_ALARM", "SCHEDULE_EXACT_ALARM"] {
                    let name = format!("android.permission.{name}");
                    if config["permissions"][&name].is_string() {
                        permissions.insert(name);
                    }
                }
            }
            held.push_str(&format!("    private val reminders = exact.modules.exact_notifications.ReminderProvider({channels})\n"));
            closes.push("reminders.close()");
            let mut targets = Vec::new();
            for (class, field, push) in [
                ("ReminderProvider", "reminders", false),
                ("PushProvider", "push", true),
            ] {
                let mut part = schema.clone();
                let serves = |slice: &str| matches!(slice, "push" | "events") == push;
                part.slices.retain(|s| serves(&s.name));
                part.operations.retain(|op| serves(&op.slice));
                part.streams.retain(|stream| serves(&stream.slice));
                let provider = Some((notifications::KOTLIN_PACKAGE, class));
                if let Some(bindings) = bindings(&part, "exact.android.app", provider)? {
                    let file = class.replace("Provider", "Bindings.kt");
                    write(dir, &file, &bindings)?;
                    targets.push(field);
                    sources += 2;
                }
            }
            if pushes {
                held.push_str("    private val push = exact.modules.exact_notifications.PushProvider(reminders)\n");
            }
            for op in &schema.operations {
                if op.requires_user_activation {
                    presentations.push_str(&presented(
                        id,
                        &op.name,
                        &kotlin_literals(&permission)?,
                    ));
                } else if matches!(op.name.as_str(), local::SCHEDULE | local::SUBSCRIBE) {
                    for name in &permission {
                        prompts.push_str(&prompt(id, &op.name, name));
                    }
                }
            }
            permissions.extend(permission);
            let receiver = match targets[..] {
                [_, _] => "(if (operation.contains(\"Push\", true)) push::invokeExact else reminders::invokeExact)".into(),
                [one] => format!("{one}.invokeExact"),
                _ => bail!("Missing reminder operations"),
            };
            calls.push_str(&format!("        \"{id}\" -> {receiver}(context, operation, arguments, command) {{ bytes, latest -> emitSample(context, bytes, latest) }}\n"));
            continue;
        }
        let mut library = None;
        let (schema, pkg, approved) = if local::provider_interface(id) == browser::PACKAGE_ID {
            let schema = local::browser_provider(plan, id, browser::schema())?;
            write(dir, "Browser.kt", browser::ANDROID_SOURCE)?;
            custom_tabs = true;
            sources += 1;
            (schema, browser::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == vision::ID {
            let (mut schema, _) = granted(plan, id, &root)?;
            retain_reached(&mut schema);
            for (name, source) in vision::sources(&root)? {
                write(dir, name, &source)?;
                sources += 1;
            }
            (schema, vision::PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == clipboard::PACKAGE_ID {
            let (schema, _) = granted(plan, id, &root)?;
            for (name, source) in clipboard_sources(&schema) {
                write(dir, name, source.as_bytes())?;
                sources += 1;
            }
            if local::sanitizes_clipboard(plan, clipboard::WRITE_PNG) {
                libraries.declare(clipboard::android_pictures());
            }
            (schema, clipboard::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == app_icon::ID {
            let (schema, _) = granted(plan, id, &root)?;
            write(dir, "AppIcon.kt", local::app_icon::ANDROID_SOURCE)?;
            sources += 1;
            chooses_icon = true;
            (schema, local::app_icon::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == local::sensors::PACKAGE_ID {
            let schema = local::sensors::linked(plan, id)?;
            write(
                dir,
                "Hinge.kt",
                include_str!("../../../modules/packages/sensors/android/Hinge.kt"),
            )?;
            sources += 1;
            (schema, "exact.modules.exact_sensors".into(), Vec::new())
        } else if local::provider_interface(id) == contacts::PACKAGE_ID {
            let (schema, _) = granted(plan, id, &root)?;
            write(dir, "Contacts.kt", contacts::ANDROID_SOURCE)?;
            sources += 1;
            (schema, contacts::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == photos::PACKAGE_ID {
            let (mut schema, permission) = granted(plan, id, &root)?;
            write(dir, "PhotoFiles.kt", photos::ANDROID_FILES)?;
            write(dir, "PhotoSelection.kt", photos::ANDROID_SELECTION)?;
            sources += 2;
            if schema.slice(photos::PICKER).is_some() {
                photo_picker = true;
                write(dir, "Picker.kt", photos::ANDROID_PICKER)?;
                sources += 1;
            }
            if schema.slice(photos::LIBRARY).is_some() {
                photo_library = true;
                write(dir, "Library.kt", photos::ANDROID_LIBRARY)?;
                sources += 1;
                // Each Android version asks for the one that it has.
                let asked = [photos::READ_IMAGES, photos::READ_STORAGE].join("\", \"");
                prompts.push_str(&prompt(id, photos::QUERY_LIBRARY, &asked));
                permissions.extend(permission);
                permissions.extend([photos::READ_STORAGE, photos::READ_SELECTED].map(String::from));
            }
            retain_reached(&mut schema);
            (schema, photos::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == local_auth::PACKAGE_ID {
            let (schema, permission) = permitted(plan, id, &root)?;
            // The permission is granted at install, so no call asks for it.
            permissions.insert(permission);
            write(dir, "LocalAuth.kt", local_auth::ANDROID_SOURCE)?;
            sources += 1;
            (schema, local_auth::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == local_network::PACKAGE_ID {
            reject_if!(offline => "Remove @exact/local-network or omit --offline.");
            let (schema, permission) = permitted(plan, id, &root)?;
            // The permission is granted at install, so no call asks for it.
            permissions.insert(permission);
            write(dir, "LocalNetwork.kt", local_network::ANDROID_SOURCE)?;
            sources += 1;
            (schema, local_network::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == bluetooth::PACKAGE_ID {
            let (schema, asked) = granted(plan, id, &root)?;
            write(
                dir,
                "Bluetooth.kt",
                include_str!("../../../modules/packages/bluetooth/android/Bluetooth.kt"),
            )?;
            write(
                dir,
                "Central.kt",
                include_str!("../../../modules/packages/bluetooth/android/Central.kt"),
            )?;
            sources += 2;
            bluetooth_manifest = schema.slices[0]
                .contributions
                .iter()
                .find(|c| matches!(c, BundleContribution::AndroidBluetoothScanNeverForLocation))
                .cloned();
            (schema, "exact.modules.exact_bluetooth".into(), asked)
        } else if local::provider_interface(id) == location::PACKAGE_ID {
            let (schema, permission) = permitted(plan, id, &root)?;
            write(dir, "Location.kt", location::ANDROID_SOURCE)?;
            sources += 1;
            prompts.push_str(&prompt(id, location::POSITION, &permission));
            (schema, location::KOTLIN_PACKAGE.into(), vec![permission])
        } else if matches!(
            local::provider_interface(id),
            passkeys::PACKAGE_ID | language_model::ID
        ) {
            let (mut schema, _) = granted(plan, id, &root)?;
            retain_reached(&mut schema);
            let (package, files) = if schema.package_id == language_model::ID {
                permissions.insert(language_model::BIND.into());
                (language_model::PACKAGE, language_model::sources(&schema)?)
            } else {
                (passkeys::KOTLIN_PACKAGE, passkey_sources(&schema)?)
            };
            for (name, source) in files {
                write(dir, name, source)?;
                sources += 1;
            }
            (schema, package.into(), Vec::new())
        } else if local::provider_interface(id) == sign_in::PACKAGE_ID {
            let (mut schema, _) = granted(plan, id, &root)?;
            retain_reached(&mut schema);
            write(dir, "GoogleSignIn.kt", sign_in::ANDROID_SOURCE)?;
            write(dir, "GoogleClient.kt", google_client(&config)?)?;
            if matches!(credentials, Some(push::Credentials::Google)) {
                write(dir, "LegacyGoogle.kt", sign_in::ANDROID_LEGACY)?;
            } else {
                write(dir, "PlatformOnly.kt", sign_in::ANDROID_PLATFORM_ONLY)?;
            }
            sources += 3;
            (schema, sign_in::KOTLIN_PACKAGE.into(), Vec::new())
        } else if id == local::SCANNER_PROVIDER {
            // The view and the calls are two extensions of the package.
            if std::mem::replace(&mut scanned, true) {
                continue;
            }
            // The view asks for the camera itself.
            let (schema, permission) = granted(plan, id, &root)?;
            permissions.extend(permission);
            for (name, source) in scanner::sources(&schema) {
                write(dir, name, source)?;
                sources += 1;
            }
            (schema, scanner::KOTLIN_PACKAGE.into(), Vec::new())
        } else if id == local::MAPS_PROVIDER {
            for (name, source) in maps::sources(plan, &config, &root)? {
                write(dir, name, &*source)?;
                sources += 1;
            }
            let schema = local::maps::projected(local::maps::Level::of(plan));
            (schema, maps::KOTLIN_PACKAGE.into(), Vec::new())
        } else {
            if ext != id {
                bail!("invalid local Android binding for {id}");
            }
            let mut schema = local::load(&root, id, Target::Android)?;
            local::check_operation_modes(plan, &schema)?;
            let slug = local::slug(id)?;
            let module = root.join("modules").join(slug);
            let pkg = local::kotlin_package(slug);
            library = Library::select(&root, &schema)?;
            if launches(&root, &schema, library.as_ref())? {
                starts.push_str(&format!("        {pkg}.launch(app)\n"));
            }
            let paths = schema.slices[0]
                .adapter_sources(Target::Android)
                .ok_or_else(|| format!("missing Android source for {id}"))?;
            // Keep source names in stack traces and R8 maps even when two modules use the same name.
            let provider = dir.join(format!("provider_{slug}"));
            fs::create_dir(&provider).map_err(|e| e.to_string())?;
            // The one source of a library is not Kotlin.
            for path in paths.iter().filter(|_| library.is_none()) {
                let src = fs::read_to_string(module.join(path))
                    .map_err(|e| format!("{id}/{path}: {e}"))?;
                let (_, name) = path.rsplit_once('/').ok_or("missing Kotlin file name")?;
                analyze_video |= src.contains("attachVideoAnalyzer");
                write(&provider, name, &src)?;
                sources += 1;
            }
            let approved = match libraries.inspect(&root, &module, Some(dir), &mut schema, min_sdk)
            {
                Ok(names) => names,
                Err(error) => {
                    libraries.refusals.push(error);
                    continue;
                }
            };
            (schema, pkg, approved)
        };
        let names = kotlin_literals(&approved)?;
        for op in &schema.operations {
            if op.requires_user_activation {
                presentations.push_str(&presented(id, &op.name, &names));
            }
        }
        permissions.extend(approved.into_iter().filter(|name| {
            schema.package_id != bluetooth::PACKAGE_ID
                || !bluetooth::LEGACY.contains(&name.as_str())
        }));
        let shown = shows_views(plan, id);
        for view in schema.views.iter().filter(|_| shown) {
            let tag = local::view_tag(id, &view.name);
            views.push_str(&format!(
                "            \"{tag}\" to ExactNativeFactory.bind(m{idx}, \"{}\"),\n",
                view.name
            ));
        }
        if shown && !schema.views.is_empty() {
            providers.push_str(&format!(
                "        private val m{idx} = lazy<ExactModule> {{ {pkg}.exactModule(context) }}\n"
            ));
            destroy.push_str(&format!("            if (m{idx}.isInitialized()) runCatching {{ m{idx}.value.destroy() }}\n"));
        }
        let source = if let Some(library) = library {
            write(dir, "RustModule.kt", library::KOTLIN)?;
            sources += 1;
            if library.has_streams() {
                write(dir, "RustStream.kt", library::STREAM_KOTLIN)?;
                sources += 1;
            }
            Some(library.kotlin())
        } else {
            bindings(&schema, &pkg, None)?
        };
        if let Some(src) = source {
            write(dir, &format!("bindings_{idx}.kt"), &src)?;
            calls.push_str(&format!("        \"{id}\" -> {pkg}.{INVOKE}\n"));
        }
    }
    reject_if!(analyze_video && !shared_take =>
        "attachVideoAnalyzer requires both Viewfinder and startVideoRecording from @exact/media");
    if shared_take {
        media::stage_take(dir, analyze_video)?;
        sources += 1;
    }
    // Link after the app's modules so none can use a standard package's approvals.
    let shared =
        language_model::link_shared(&mut libraries, &root, plan, credentials, dir, min_sdk)?;
    if !shared && vision::provider(plan).is_some() {
        libraries.link_package(
            vision::ID,
            &vision::PROJECT,
            vision::MANIFEST,
            Some(vision::NATIVE),
            dir,
            min_sdk,
        )?;
    }
    if !shared {
        if pushes {
            push::link(&mut libraries, credentials, dir, min_sdk)?;
        }
        if let Some(credentials) = credentials {
            libraries
                .link_package(
                    if matches!(credentials, push::Credentials::Google) {
                        sign_in::PACKAGE_ID
                    } else {
                        passkeys::PACKAGE_ID
                    },
                    credentials.project(),
                    credentials.manifest(),
                    None,
                    dir,
                    min_sdk,
                )
                .map_err(|e| {
                    format!("This Android app links Credential Manager with Gradle. {e}")
                })?;
        }
    }
    if push::waits(plan) {
        let manifest = notifications::ANDROID_ALARMS_MANIFEST;
        push::link_receiver(&mut libraries, manifest, dir, min_sdk)?;
    }
    if pushes && config.get("notification_actions").is_some() {
        let manifest = notifications::ANDROID_ANSWERS_MANIFEST;
        push::link_receiver(&mut libraries, manifest, dir, min_sdk)?;
    }
    if sharing::used(plan) {
        libraries.declare(sharing::provider());
        write(dir, "SharedPngs.kt", sharing::PROVIDER)?;
    }
    if shown.is_some() {
        libraries.declare(sharing::shown_provider());
        write(dir, "ShownFiles.kt", sharing::SHOWN_PROVIDER)?;
    }
    if sharing::used(plan) || shown.is_some() {
        write(dir, "LentFiles.kt", sharing::LENT_FILES)?;
    }
    if tabs {
        webkit::link(&mut libraries, dir, min_sdk)?;
    }
    if scanner::used(plan) {
        scanner::link(&mut libraries, dir, min_sdk)?;
    }
    if !shared && maps::used(plan) {
        maps::link(&mut libraries, dir, min_sdk)?;
    }
    if car.is_some() || catalog.is_some() {
        car::check_descriptor(&mut libraries);
    }
    if let Some(browser) = &catalog {
        browser.check(has_module)?;
        browser.stage(dir, &mut libraries)?;
    }
    if let Some(wear) = wear {
        wear.stage(dir, &mut libraries, has_module)?;
    }
    if let Some(car) = &car {
        car::stage(car, dir, &mut libraries)?;
        permissions.extend(car::permission(&car.category));
    }
    if activities {
        activities::stage(&root, dir)?;
        permissions.extend(activities::PERMISSIONS.map(String::from));
    }
    let playback =
        exact_core_link::android_background_playback(plan, config["audio_session"].as_str())?;
    let (mut contributions, package) = libraries.publish(dir, permissions, playback, rtl)?;
    if photo_library {
        // Android 13 replaced the permission with one for each kind of media.
        contributions.push(BundleContribution::AndroidReadExternalStorageThrough32);
    }
    if has_views && views.is_empty() {
        return Err("A native view tag alone has no Android implementation. Import the view from local/<slug> and add its provider under modules/<slug>/android/".into());
    }
    if !views.is_empty() {
        write(dir, "nv_entry.kt", &format!(
            "{API}class GeneratedExactModuleEntry : ExactModuleEntry {{\n    override fun create(context: ExactModuleContext) = object : ExactModule(context) {{\n{providers}        override val views = mapOf(\n{views}        )\n        override fun destroy() {{\n{destroy}        }}\n    }}\n}}\n"
        ))?;
    }
    if !calls.is_empty() {
        write(dir, "LocalValues.kt", include_str!("LocalValues.kt"))?;
        let header = if held.is_empty() {
            " {".to_string()
        } else {
            let closes = closes.join("; ");
            format!(", AutoCloseable {{\n{held}    override fun close() {{ {closes} }}\n")
        };
        if !prompts.is_empty() {
            prompts = format!("    override fun prompts(packageId: String, operation: String, slot: ExactPromptSlot) {{\n        slot.allow(when (\"$packageId/$operation\") {{\n{prompts}        else -> return\n        }})\n    }}\n");
        }
        write(dir, "calls.kt", &format!("{API}class GeneratedLocalCalls : ExactOperationEntry{header}\n{account}{prompts}    override fun presentation(packageId: String, operation: String): Set<String>? = when (\"$packageId/$operation\") {{\n{presentations}        else -> null\n    }}\n    override suspend fun invoke(context: ExactModuleContext, packageId: String, operation: String, arguments: ByteArray, command: ExactCommand): ByteArray = when (packageId) {{\n{calls}        else -> error(\"Unknown local package\")\n    }}\n}}\n"))?;
    }
    if !starts.is_empty() {
        // A module without `launch(app)` does not compile here.
        write(dir, "launch.kt", format!("package exact.android.app\n\nimport android.app.Application\nimport java.util.function.Consumer\n\nclass GeneratedLaunch : Consumer<Application> {{\n    override fun accept(app: Application) {{\n{starts}    }}\n}}\n"))?;
    }
    if has_local && views.is_empty() && calls.is_empty() {
        return Err("no supported Android call or view for the selected local package".into());
    }
    if car.is_some() || catalog.is_some() {
        write(dir, "CarHosts.kt", include_str!("native_views/CarHosts.kt"))?;
        contributions.push(car::metadata(
            car.as_ref(),
            catalog.is_some(),
            &dir.join(channels::RESOURCES),
        )?);
    }
    let declares_extensions = contributions.iter().any(|item| {
        matches!(item, BundleContribution::AndroidComponent(c) if c.element == "uses-library"
            && c.name == crate::hybrid_verify::WINDOW_EXTENSIONS)
    });
    if folds && !declares_extensions {
        contributions.push(BundleContribution::AndroidManifestFragment {
            path: "src/native_views/window-extensions.xml".into(),
            xml: include_str!("native_views/window-extensions.xml").into(),
        });
    }
    if camera {
        // The permission alone would make the camera a condition for the installation.
        for name in [
            "android.hardware.camera",
            "android.hardware.camera.autofocus",
        ] {
            let feature = BundleContribution::AndroidFeature {
                name: name.into(),
                required: false,
            };
            // The barcode scanner declares the same.
            if !contributions.contains(&feature) {
                contributions.push(feature);
            }
        }
    }
    let mut base = crate::hybrid_verify::hybrid_manifest(min_sdk, target);
    if offline {
        network::omit_permissions(&mut base, &contributions)?;
    }
    let legacy: &[&str] = if bluetooth_manifest.is_some() && min_sdk <= 30 {
        &bluetooth::LEGACY
    } else {
        &[]
    };
    contributions.extend(bluetooth_manifest);
    let mut manifest = exact_module_schema::android::assemble_with_legacy_permissions(
        &base,
        &contributions,
        legacy,
    )?;
    if let Some(package) = &package {
        manifest = manifest.replace("${applicationId}", package);
    }
    for intents in [
        custom_tabs.then_some(browser::SERVICE_QUERY),
        photo_picker.then_some(photos::PICKER_QUERIES),
    ]
    .into_iter()
    .flatten()
    {
        let query = format!("{intents}\n    <application");
        manifest =
            manifest
                .replacen("<application", &query, 1)
                .replacen("</queries><queries>", "", 1);
    }
    let mut launch = |attribute: String| {
        let name = r#"android:name="exact.android.ExactActivity""#;
        let (before, after) = manifest
            .split_once(name)
            .ok_or("missing Android launch activity")?;
        manifest = format!("{before}{name} {attribute}{after}");
        Ok::<_, String>(())
    };
    if picture {
        launch(crate::activity::PICTURE.into())?;
    }
    if let Some((name, _)) = orientation {
        launch(format!(r#"android:screenOrientation="{name}""#))?;
        if name == "nosensor" {
            write(dir, "natural-orientation", "")?;
        }
    }
    if let Some(grants) = open_url {
        // Direct startActivity needs no package queries, even on Android 11+.
        // Only registered inbound protocols also get a VIEW filter.
        let schemes = grants.iter().chain(routes.keys()).collect::<BTreeSet<_>>();
        let names = kotlin_literals(schemes)?;
        let grants = format!(
            "package exact.android\n\ninternal const val OPENS_URLS = {}\ninternal val openUrlGrants: Set<String> = setOf({names})\n",
            exact_core_plan::open_url_required(plan)
        );
        fs::create_dir(dir.join("url")).map_err(|e| e.to_string())?;
        write(dir, "url/OpenUrlGrants.kt", &grants)?;
    }
    // An app that shows a file also has the URL grants, so the folder is there.
    if let Some(folders) = shown {
        let folders = kotlin_literals(&folders)?;
        let grants = format!("package exact.android\n\ninternal val showFileGrants: List<String> = listOf({folders})\n");
        write(dir, "url/ShowFileGrants.kt", &grants)?;
    }
    if let Some(folders) = captures {
        let folders = kotlin_literals(&folders)?;
        fs::create_dir(dir.join("capture")).map_err(|e| e.to_string())?;
        write(
            dir,
            "capture/CaptureGrants.kt",
            &format!("package exact.android\n\ninternal val captureGrants: List<String> = listOf({folders})\n"),
        )?;
    }
    let mut manifest = protocol::stage(dir, manifest, &routes, &web, document, pushes)?;
    if let Some(config) = &plain_http {
        manifest = network::stage(&dir.join(channels::RESOURCES), &manifest, config)?;
    }
    if pushes {
        manifest = channels::name_icon(&root, &manifest)?;
    }
    crate::activity::stage_languages(plan, &dir.join(channels::RESOURCES), &mut manifest)?;
    if chooses_icon || !icons.is_empty() {
        app_icon::stage(dir, &dir.join(channels::RESOURCES), &icons)?;
    }
    channels::pack(dir)?;
    write(dir, "AndroidManifest.xml", &manifest)?;
    if let Some(release) = push::record(&root, plan)? {
        let linked = libraries.resources.link(dir, &release, package.is_some())?;
        let notices = if libraries.notices.is_empty() {
            None
        } else {
            write(dir, "ExactNotices.txt", &libraries.notices)?;
            Some(Sha256::digest(&libraries.notices).into())
        };
        libraries.runtime.add_resources(dir, &libraries.resources)?;
        let receipt = libraries.runtime.receipt(dir)?;
        let marker = release_class(
            &release,
            linked.inventory.as_deref(),
            notices,
            linked.components,
            &libraries.runtime.services,
            receipt.as_deref(),
        );
        if let Some(digest) = linked.components {
            write(dir, "component-digest", digest)?;
        }
        if receipt.is_some() {
            write(dir, "consumer-marker", &marker)?;
        }
        let class = libraries::release_source(&marker, &contributions);
        write(dir, "release.kt", &class)?;
        write(dir, "ExactModules.json", release)?;
    }
    // After the preview, so that the release covers only what a library adds.
    if rtl {
        manifest = crate::hybrid_verify::with_rtl(&manifest);
    }
    if !icons.is_empty() {
        manifest = app_icon::aliases(&manifest, &icons)?;
    }
    write(dir, "AndroidManifest.xml", &manifest)?;
    fs::rename(dir, out).map_err(|e| format!("cannot publish Android sources: {e}"))?;
    Ok((sources, min_sdk))
}

// The APK must contain the carrier compiled for these native inputs, even when a
// previous build used the same provider package and the same Kotlin entry names.
const RELEASE_CLASS: &str = "ExactModuleRelease_";
const CONSUMER_CLASS: &str = "ExactConsumerRelease_";
pub(crate) const SERVICES: &str = "META-INF/services/";
pub(crate) type Services = BTreeMap<String, Vec<String>>;

/// `assets/ExactKeep.json`: the digest of the consumer rules, the classes that they keep by name,
/// the rules that no build applies and the SHA-256 of each file that the package takes from an
/// archive: a native library by its name, and an asset by its path with `assets/`.
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Receipt(
    pub String,
    pub Vec<String>,
    pub Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub BTreeMap<String, String>,
);

pub(crate) fn receipt(bytes: &[u8]) -> Result<Receipt> {
    serde_json::from_slice(bytes)
        .map_err(|_| "Invalid ExactKeep.json. Rebuild with the approved Android libraries.".into())
}

/// The assets of archives that the receipt names, or the native libraries.
pub(crate) fn packaged(bytes: Option<&[u8]>, assets: bool) -> Result<BTreeMap<String, String>> {
    let mut files = match bytes {
        Some(bytes) => receipt(bytes)?.3,
        None => BTreeMap::new(),
    };
    files.retain(|name, _| name.starts_with("assets/") == assets);
    Ok(files)
}

pub(crate) fn release_class(
    release: &[u8],
    resources: Option<&[u8]>,
    notices: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    services: &Services,
    receipt: Option<&[u8]>,
) -> String {
    let mut hash = Sha256::new();
    hash.update(release);
    hash.update([0]);
    hash.update(resources.unwrap_or_default());
    if let Some(digest) = notices {
        hash.update([0]);
        hash.update(digest);
    }
    if let Some(digest) = components {
        hash.update(b"\0components\0");
        hash.update(digest);
    }
    if !services.is_empty() {
        hash.update(b"\0services\0");
        hash.update(serde_json::to_vec(services).expect("string map"));
    }
    if let Some(bytes) = receipt {
        hash.update(b"\0consumer\0");
        hash.update(bytes);
        return format!("{CONSUMER_CLASS}{:x}", hash.finalize());
    }
    format!("{RELEASE_CLASS}{:x}", hash.finalize())
}

pub(crate) fn check_release_class(
    classes: &HashSet<String>,
    release: Option<&[u8]>,
    resources: Option<&[u8]>,
    notices: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    services: &Services,
    receipt: Option<&[u8]>,
) -> Result<()> {
    if components.is_some() && release.is_none() {
        bail!("Unexpected Android component, protocol filter or exported activity. Rebuild with approved libraries.");
    }
    if !services.is_empty() && release.is_none() {
        bail!("Unexpected service descriptor without Android providers. Remove the service.");
    }
    for name in services.keys().chain(services.values().flatten()) {
        if !classes.contains(name) {
            bail!(
                "Missing service class {name} in Android DEX. Rebuild the app with its providers."
            );
        }
    }
    if let Some(bytes) = receipt {
        let Receipt(_, required, ..) = self::receipt(bytes)?;
        if let Some(name) = required.iter().find(|name| !classes.contains(*name)) {
            bail!(
                "Consumer rule requires {name} in Android DEX. Rebuild with the library's rules."
            );
        }
        if release.is_none() {
            bail!("Unexpected ExactKeep.json without Android providers. Rebuild the app.");
        }
    }
    let expected = release
        .map(|bytes| release_class(bytes, resources, notices, components, services, receipt));
    let mut markers = classes
        .iter()
        .filter_map(|name| name.strip_prefix("exact.android.app."))
        .filter(|name| name.starts_with(RELEASE_CLASS) || name.starts_with(CONSUMER_CLASS));
    if markers.next() != expected.as_deref() || markers.next().is_some() {
        return Err(
            "Android provider DEX disagrees with the module release, manifest components, services, resources or ExactNotices.txt. Rebuild the app.".into(),
        );
    }
    Ok(())
}

pub(crate) mod app_icon;
pub(crate) mod channels;
mod gradle;
mod language_model;
mod libraries;
pub(crate) mod library;
mod maps;
mod media;
pub(crate) mod network;
pub(crate) mod protocol;
pub(crate) mod push;
pub(crate) mod resources;
mod scanner;
pub(crate) mod sharing;
mod webkit;

#[cfg(test)]
pub(crate) mod sdk_tests;
