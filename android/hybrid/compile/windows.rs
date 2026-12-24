//! Select and build the plain Android host for a Windows development APK.
use crate::build::{cargo, io};
use crate::hybrid_verify::HYBRID_ACTIVITY;
use crate::sdk::{self, run, Sdk, RUST_TARGET};
use crate::Result;
use exact_core_link as link;
use exact_core_plan::{vocab::PropId, BindingKey};
use exact_plan::Plan;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const KOTLIN: &str = "android/hybrid/app/src/main/java/exact/android";

#[derive(Default)]
pub(crate) struct Features {
    localized: bool,
    stub_inputs: bool,
    field_length: bool,
    field_scheme: bool,
    caret: bool,
    keyboard: bool,
    tap_positions: bool,
    images: bool,
    image_sizes: bool,
    paragraphs: bool,
    inline_controls: bool,
    link_role: bool,
    progress: bool,
    decoration: bool,
    overflow: bool,
    scroll_snap: bool,
    rounded_clips: bool,
    gradients: bool,
    backdrop_blur: bool,
    material_backdrop: bool,
    child_order: bool,
    select: bool,
    tier2: bool,
    colours: bool,
    viewport_scheme: bool,
    material: Option<String>,
    pub link_flags: Vec<&'static str>,
}

fn kotlin_files(src: &Path) -> Result<Vec<PathBuf>> {
    let mut sources = Vec::new();
    for entry in io(fs::read_dir(src), "list Kotlin sources")? {
        let file = io(entry, "read Kotlin source")?.path();
        if file.extension().is_some_and(|ext| ext == "kt") && file.is_file() {
            sources.push(file);
        }
    }
    Ok(sources)
}

impl Features {
    pub(crate) fn for_plan(plan: &Plan) -> Self {
        let images = link::plan_uses_images(plan);
        let image_sizes = exact_core_plan::native_tables::uses_image_sizes(plan);
        let tier2 = link::plan_needs_tier2_text(plan);
        let colours = link::plan_uses_android_palette(plan);
        let material = link::material_sp(plan);
        let decoration = link::plan_uses_text_decoration(plan);
        let typography =
            tier2 || images || material.is_some() || link::plan_uses_android_typography(plan);
        let keyboard = crate::uses_ime(plan);
        let scheme = link::plan_uses_color_scheme(plan);
        let caret = link::binds_style(plan, &[exact_core_plan::vocab::StyleId::CaretColor]);
        let admission = caret || scheme || link::plan_uses_accent_color(plan);
        let mut flags = vec!["--cfg=exact_android_canvas", "--cfg=exact_native"];
        flags.extend(
            plan.takes_mouse_record()
                .then_some("--cfg=exact_press_detail"),
        );
        let localized = plan.locale.is_some();
        if localized {
            flags.extend(["--cfg=exact_localized", "--cfg=exact_wall_clock"]);
        }
        flags.extend((!colours).then_some("--cfg=exact_no_scene_colours"));
        flags.extend(typography.then_some("--cfg=exact_typography"));
        flags.extend(decoration.then_some("--cfg=exact_text_decoration"));
        flags.extend(tier2.then_some("--cfg=exact_tier2_text"));
        flags.extend(images.then_some("--cfg=exact_canvas_images"));
        flags.extend(image_sizes.then_some("--cfg=exact_android_image_sizes"));
        flags.extend(admission.then_some("--cfg=exact_scene_admission"));
        flags.extend(caret.then_some("--cfg=exact_caret_color"));
        Self {
            localized,
            stub_inputs: !crate::uses_single_line_inputs(plan),
            field_length: exact_core_plan::native_tables::uses_field_length(plan),
            keyboard,
            field_scheme: scheme && keyboard,
            caret,
            tap_positions: plan.uses_tap_positions(),
            images,
            image_sizes,
            tier2,
            gradients: link::plan_uses_gradient(plan),
            backdrop_blur: link::plan_uses_progressive_blur(plan),
            material_backdrop: crate::needs_material_backdrop(plan),
            overflow: link::plan_uses_android_overflow(plan),
            scroll_snap: exact_core_plan::native_tables::uses_scroll_snap(plan),
            rounded_clips: link::plan_uses_android_rounded_clips(plan),
            child_order: crate::needs_child_order(plan),
            select: link::plan_uses_select(plan),
            paragraphs: link::plan_uses_paragraphs(plan),
            inline_controls: link::plan_uses_inline_controls(plan),
            link_role: link::plan_uses_link_role(plan),
            progress: link::plan_uses_android_progress(plan),
            decoration,
            colours,
            viewport_scheme: crate::reads_viewport_scheme(plan),
            material,
            link_flags: flags,
        }
    }

    pub(crate) fn jni_map(&self) -> String {
        let mut map = String::from("{ global: Java_exact_android_Native_*;");
        if self.localized {
            map.push_str(" Java_exact_android_WallClockNative_*;");
        }
        if self.viewport_scheme {
            map.push_str(" Java_exact_android_WindowScheme_setDark;");
        }
        if self.colours {
            map.push_str(" Java_exact_android_DynamicPaletteNative_*;");
        }
        if self.image_sizes {
            map.push_str(" Java_exact_android_images_ImageNative_report;");
        }
        map.push_str(" local: *; };");
        map
    }

    pub(crate) fn kotlin_sources(&self, src: &Path, dir: &Path) -> Result<Vec<PathBuf>> {
        let mut sources = kotlin_files(src)?;
        if self.link_flags.contains(&"--cfg=exact_press_detail") {
            sources.retain(|p| !p.ends_with("PressDetailStub.kt"));
            sources.push(src.join("press/PressDetail.kt"));
        }
        if self.stub_inputs {
            sources.retain(|p| !p.ends_with("InputEditText.kt"));
            sources.push(src.join("fields/InputEditTextStub.kt"));
        }
        if self.tier2 {
            sources.retain(|p| !p.ends_with("Tier2HostStub.kt"));
            sources.extend(kotlin_files(&src.join("tier2"))?);
        } else if src.join("Tier2HostStub.kt").is_file() {
            sources.retain(|p| !p.ends_with("Tier2Shaper.kt"));
        }
        if self.localized {
            sources.push(src.join("clock/OffsetWakeStub.kt"));
            sources.push(src.join("clock/InstalledVersionStub.kt"));
            sources.push(src.join("clock/PreferredLanguages.kt"));
        }
        let hit_test = self.inline_controls || self.rounded_clips;
        for (selected, directory, name) in [
            (self.localized, "clock", "ExactWallClock"),
            (self.overflow, "scroll", "WheelScroll"),
            (self.overflow, "scroll", "SceneOverflow"),
            (self.scroll_snap, "scroll", "ScrollSnap"),
            (self.rounded_clips, "scroll", "RoundedClips"),
            (self.child_order, "order", "ChildOrder"),
            (self.select, "pickers", "SelectMenu"),
            (self.gradients, "gradients", "ExactGradients"),
            (self.material_backdrop, "glass", "MaterialBackdrop"),
            (self.progress, "controls", "Progress"),
            (self.backdrop_blur, "backdrop", "ExactBackdropBlur"),
            (self.colours, "colours", "ExactDynamicPalette"),
            (self.viewport_scheme, "scheme", "WindowScheme"),
            (self.paragraphs, "paragraph", "Paragraph"),
            (self.inline_controls, "paragraph", "InlineControls"),
            (self.link_role, "links", "LinkRole"),
            (self.images && self.image_sizes, "images", "ImageSizes"),
            (hit_test, "geometry", "VirtualHitTest"),
            (self.decoration, "text", "TextDecoration"),
            (self.keyboard, "keyboard", "KeyboardMotion"),
            (self.tap_positions, "gestures", "TapPositions"),
            (self.field_length, "fields", "FieldLength"),
            (self.field_scheme, "fields", "FieldScheme"),
            (self.caret, "fields", "Caret"),
        ] {
            if selected {
                let stub = format!("{name}Stub.kt");
                sources.retain(|p| !p.ends_with(&stub));
                sources.push(src.join(directory).join(format!("{name}.kt")));
            }
        }
        if let Some(samples) = &self.material {
            sources.retain(|p| !p.ends_with("WindowFont.kt"));
            let font = dir.join("WindowFont.kt");
            let template = include_str!("../app/src/material/WindowFont.kt");
            let body = format!("{template}\nprivate val materialSp = intArrayOf({samples})\n");
            io(fs::write(&font, body), "stage Android font samples")?;
            sources.push(font);
        }
        if self.images {
            sources.retain(|p| {
                !p.ends_with("ExactSymbolStub.kt") && !p.ends_with("ImageStoreStub.kt")
            });
            sources.push(src.join("symbols/ExactSymbolRenderer.kt"));
            for name in [
                "AppFiles.kt",
                "AppImages.kt",
                "ImageDiskCache.kt",
                "ImageStore.kt",
            ] {
                sources.push(src.join("images").join(name));
            }
            let hybrid = Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid");
            sources.push(sdk::tool_path(&hybrid.join("compile/ImageResultsStub.kt"))?);
        }
        sources.sort();
        Ok(sources)
    }
}

pub(crate) fn check_host_api<'a>(
    entries: impl Iterator<Item = Result<crate::verify::Entry<'a>>>,
    exports: &str,
    min_sdk: u32,
    from_jars: bool,
) -> Result<()> {
    use crate::hybrid_verify::{dex_entry_index, order_dex, HYBRID_LIB};
    let mut library = None;
    let mut plan = None;
    let mut dex = Vec::new();
    for item in entries {
        let item = item?;
        if item.name == HYBRID_LIB {
            if library.replace(item.data).is_some() {
                return Err(format!("Duplicate {HYBRID_LIB}. Restage the Android host."));
            }
        } else if item.name == crate::hybrid_verify::HYBRID_PLAN {
            plan = Some(Plan::decode(item.data).map_err(|e| format!("Invalid Android plan: {e}"))?);
        } else if let Some(index) = dex_entry_index(item.name) {
            dex.push((index, item.data));
        }
    }
    let lib = library.ok_or("Missing Android library. Restage the host pack.")?;
    check_native_api(lib, crate::verify::elf(lib)?, min_sdk)?;
    order_dex(&mut dex)?;
    let mut classes = std::collections::HashSet::new();
    for &(_, bytes) in &dex {
        crate::game::collect_dex_classes(bytes, &mut classes)?;
    }
    let plan = plan.ok_or("Missing app.plan. Restage the Android host.")?;
    crate::plan::check_scene_wire(&plan, &classes, exports)?;
    check_host_dex(&classes, &dex, min_sdk, from_jars)
}

pub(crate) fn check_host_dex(
    dex_classes: &std::collections::HashSet<String>,
    dex: &[(usize, &[u8])],
    min_sdk: u32,
    from_jars: bool,
) -> Result<()> {
    // D8 can produce a valid DEX from one populated JAR and one empty JAR.
    if from_jars {
        for class in [
            "exact.android.ExactApplication",
            HYBRID_ACTIVITY,
            "exact.android.Native",
            "kotlin.jvm.internal.Intrinsics",
        ] {
            if !dex_classes.contains(class) {
                return Err(format!("Restage the host pack. DEX lacks {class}."));
            }
        }
    }
    // DEX 039 alone does not distinguish API 29 from higher minimums.
    for &(index, bytes) in dex {
        let mut markers = dex_markers(bytes, from_jars).peekable();
        if index != 1 && markers.peek().is_none() {
            continue;
        }
        if !markers.eq([u64::from(min_sdk)]) {
            return Err(format!("Restage the Android host for API {min_sdk}. The D8 or R8 marker in DEX {index} must match the app minimum."));
        }
    }
    Ok(())
}

// collect_dex_classes already checked the bounds of the string ID table.
fn dex_markers(dex: &[u8], from_jars: bool) -> impl Iterator<Item = u64> + '_ {
    use crate::verify::word;
    let start = word(dex, 0x3c) as usize;
    (0..word(dex, 0x38) as usize).filter_map(move |i| {
        let data = dex.get(word(dex, start + i * 4) as usize..)?;
        let size = data.iter().take(5).position(|b| b & 128 == 0)? + 1;
        let string = &data[size..];
        let json = string.strip_prefix(b"~~D8").or_else(|| {
            if from_jars {
                None
            } else {
                string.strip_prefix(b"~~R8")
            }
        })?;
        let end = json.iter().position(|&b| b == 0)?;
        let marker: serde_json::Value = serde_json::from_slice(&json[..end]).ok()?;
        marker["min-api"].as_u64()
    })
}

pub(crate) fn check_native_api(bytes: &[u8], headers: &[u8], min_sdk: u32) -> Result<()> {
    use crate::verify::{wide, word};
    let mut api = None;
    for header in headers.chunks_exact(56).filter(|h| word(h, 0) == 4) {
        let start = wide(header, 8);
        let end = start.saturating_add(wide(header, 32));
        let mut notes = bytes
            .get(start as usize..end as usize)
            .ok_or("Invalid ELF notes. Restage the Android host.")?;
        while !notes.is_empty() {
            let invalid = "Invalid ELF note. Restage the Android host.";
            let head = notes.split_off(..12).ok_or(invalid)?;
            let name = word(head, 0) as usize;
            let len = word(head, 4) as usize;
            let owner = notes.split_off(..name.next_multiple_of(4)).ok_or(invalid)?;
            let data = notes.split_off(..len.next_multiple_of(4)).ok_or(invalid)?;
            if &owner[..name] == b"Android\0" && word(head, 8) == 1 {
                if len < 4 || api.replace(word(data, 0)).is_some() {
                    return Err(invalid.into());
                }
            }
        }
    }
    if api != Some(min_sdk) {
        return Err(format!("Restage the Android host for API {min_sdk}. The ELF Android API note must match the app minimum."));
    }
    Ok(())
}

fn linker(sdk: &Sdk, min_sdk: u32) -> Result<PathBuf> {
    let clang = sdk
        .clang
        .with_file_name(format!("{RUST_TARGET}{min_sdk}-clang"));
    sdk::executable(
        clang,
        "install the Android NDK or choose a supported host.android.minSdkVersion",
    )
}

pub(crate) fn check_source(root: &Path, sdk: &Sdk, app: Option<&Path>) -> Result<()> {
    let config = app
        .map(crate::hybrid_verify::app_config)
        .transpose()?
        .unwrap_or_default();
    if config.pointer("/worlds/world").is_some() {
        return Err("Windows Android builds do not support embedded worlds.".into());
    }
    linker(sdk, crate::minimum_sdk(&config, false)?)?;
    crate::kotlin_lib(&root.join(KOTLIN)).map(drop)
}

pub(crate) fn compile_rust(
    root: &Path,
    sdk: &Sdk,
    dir: &Path,
    input: &Path,
    features: &Features,
    min_sdk: u32,
) -> Result<()> {
    let clang = linker(sdk, min_sdk)?;
    let step = "prepare Android source inputs";
    let links = dir.join("core-links.rs");
    let map = dir.join("jni.map");
    io(fs::write(&map, features.jni_map()), step)?;
    let target = dir.join("target");
    let command = |op: &str, package: &str| {
        let mut cmd = cargo(root, sdk);
        cmd.args([op, "--frozen", "--profile", "host-dev", "-p", package])
            .arg("--target-dir")
            .arg(&target)
            .env_remove("RUSTFLAGS")
            .env_remove("EXACT_CORE_LINKS");
        cmd
    };
    let mut flags = features.link_flags.clone();
    run(
        command("run", "exact-core-link")
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .arg("--")
            .arg(input)
            .arg(&links)
            .args(features.images.then_some("--images"))
            .args(features.tier2.then_some("--tier2")),
        "generate Android core links",
    )?;
    for (selected, flag) in [
        (features.field_length, "--cfg=exact_field_length"),
        (features.field_scheme, "--cfg=exact_field_scheme"),
        (!features.stub_inputs, "--cfg=exact_single_line_inputs"),
        (features.colours, "--cfg=exact_dynamic_colours"),
        (features.viewport_scheme, "--cfg=exact_viewport_scheme"),
        (features.child_order, "--cfg=exact_android_child_order"),
        (features.select, "--cfg=exact_select_control"),
        (features.gradients, "--cfg=exact_gradients"),
        (features.material_backdrop, "--cfg=exact_material_backdrop"),
        (features.backdrop_blur, "--cfg=exact_backdrop_blur"),
        (features.material.is_some(), "--cfg=exact_material_type"),
    ] {
        if selected {
            flags.push(flag);
        }
    }
    let script = format!("-Clink-arg=--version-script={}", map.display());
    flags.extend([
        "--cfg=exact_core_product",
        "--cfg=exact_android_diagnostics",
        "-Cforce-unwind-tables=no",
        "-Clink-arg=-Wl,--gc-sections,--icf=all,--no-eh-frame-hdr",
        "-Clink-arg=-Wl,--pack-dyn-relocs=android+relr,--use-android-relr-tags",
        "-Clink-arg=-Wl,--exclude-libs,ALL,-z,max-page-size=16384,--build-id=sha1",
        "-Clink-arg=-Xlinker",
        &script,
    ]);
    run(
        command("build", "exact-android")
            .args(features.paragraphs.then_some("--features=inline-text"))
            .args(features.tier2.then_some("--features=tier2-text"))
            .args(features.select.then_some("--features=select"))
            .args(["--target", RUST_TARGET])
            .args(["--config", "profile.host-dev.strip=false"])
            .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", clang)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .env("EXACT_CORE_LINKS", links),
        "compile Android Rust host",
    )?;
    let lib = target
        .join(RUST_TARGET)
        .join("host-dev/libexact_android.so");
    io(fs::rename(lib, dir.join("host.so")), step)
}

/// Check the installed recipe without fetching the builder. Setup checks Hello itself.
pub fn check_installed(root: &Path, app: Option<&Path>) -> Result<()> {
    let example = root.join("examples/hello");
    let app = app.unwrap_or(&example);
    crate::check_plain_app(app)?;
    let sdk = |dir: &Path| crate::minimum_sdk(&contract::Manifest::read(dir)?.json, false);
    let api = sdk(&example)?;
    if sdk(app)? != api {
        return Err(format!(
            "Select a host with the app's minimum SDK. This Android host requires API {api}."
        ));
    }
    compile_for(app, Some(&root.join("android")), true, true)
        .map(drop)
        .map_err(|e| {
            format!("{e} Select a toolchain with a matching Android host or use --host-pack STAGE.")
        })
}

pub fn compile(app: &Path, pack: Option<&Path>, relink: bool) -> Result<Plan> {
    compile_for(app, pack, relink, false).map(|(plan, _)| plan)
}

fn compile_for(
    app: &Path,
    pack: Option<&Path>,
    relink: bool,
    installed: bool,
) -> Result<(Plan, Option<PathBuf>)> {
    let source = app.join("app.contract");
    let Ok(contract::PortCompiled::Ordinary(mut plan, map)) =
        contract::compile_path_ported_for_target(&source, "android")
    else {
        return Err("The Windows Android builder requires a plain Contract app.".into());
    };
    map.select_native_scroll_views(&mut plan, "android", |_, _| ());
    let pack = pack.map(|root| {
        // The directory selects a candidate. Compatibility still requires the full plan check.
        if installed && link::plan_uses_images(&plan) {
            root.join("card")
        } else if installed && crate::uses_single_line_inputs(&plan) {
            root.join("editor")
        } else if installed && !plan.handlers.is_empty() {
            root.join("counter")
        } else {
            root.to_owned()
        }
    });
    if pack.is_some() && !relink {
        return Ok((plan, pack));
    }
    if pack.is_none() {
        crate::check_plain_app(app)?;
    }
    if link::plan_uses_custom_fonts(&plan)
        || link::plan_uses_vectors(&plan)
        || link::plan_uses_video(&plan)
        || link::plan_uses_native_views(&plan)
        || plan.account_call().is_some()
        || !plan.package_extensions().is_empty()
    {
        return Err(
            "Android resource linking requires a plain Contract app with text or images.".into(),
        );
    }
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let providers = scratch.path().join("providers");
    crate::stage_android_native_views(&plan, app, &providers)?;
    if providers.exists() {
        return Err("Android resource linking does not support generated host providers.".into());
    }
    crate::hybrid_verify::package::check_resources(pack.as_deref(), &plan, installed)?;
    images(app, &plan, None)?;
    Ok((plan, pack))
}

/// Validate before the CLI creates the output directory. Keep the checked plan
/// for staging and the final APK comparison.
pub fn prepare<'a>(
    app: &'a Path,
    pack: Option<&'a Path>,
    explicit: bool,
    link_resources: bool,
) -> Result<impl FnOnce(&Path) -> Result<()> + 'a> {
    let installed = pack.is_some() && !explicit;
    let relink = !explicit || link_resources;
    let (plan, pack) = compile_for(app, pack, relink, installed)?;
    if installed
        && pack
            .as_ref()
            .is_some_and(|dir| !dir.join("dex/classes.dex").is_file())
    {
        return Err("Missing installed Android DEX. Reinstall the Android builder.".into());
    }
    Ok(move |apk: &Path| {
        let dir = apk.parent().ok_or("Missing APK output directory")?;
        let assets = relink.then(|| stage(app, dir, &plan)).transpose()?;
        crate::hybrid_verify::package::package(
            pack.as_deref(),
            app,
            apk,
            Some(&plan),
            assets.as_deref(),
            installed,
        )
        .map(drop)
    })
}

pub fn stage(app: &Path, dir: &Path, plan: &Plan) -> Result<PathBuf> {
    let payload = dir.join("resources");
    let assets = payload.join("assets");
    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    let bytes = plan.encode();
    fs::write(assets.join("app.plan"), &bytes).map_err(|e| e.to_string())?;
    if let Some(manifest) = exact_loader::exls::encode_for_plan(&bytes) {
        fs::write(assets.join("launch.exls"), manifest).map_err(|e| e.to_string())?;
    }
    images(app, plan, Some(&assets.join("app_assets")))?;
    Ok(payload)
}

fn images(app: &Path, plan: &Plan, dest: Option<&Path>) -> Result<()> {
    let mut required = std::collections::BTreeSet::new();
    let mut dynamic = false;
    for binding in plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ImageSource))
    {
        if let Some(src) = binding.direct_text(plan) {
            if let Some(path) = src.trim_start_matches("./").strip_prefix("assets/") {
                required.insert(path);
            }
        } else {
            dynamic = true;
        }
    }
    if required.is_empty() && (!dynamic || dest.is_none()) {
        return Ok(());
    }
    let input = app.join("assets");
    if input.try_exists().map_err(|e| e.to_string())? {
        visit_images(&input, &mut |file| {
            let relative = file.strip_prefix(&input).unwrap();
            let path = relative.to_str().unwrap().replace('\\', "/");
            let referenced = required.remove(path.as_str());
            // A prebuilt host can select a bundled path at runtime.
            if let Some(out) = dest.filter(|_| referenced || dynamic) {
                let output = out.join(relative);
                fs::create_dir_all(output.parent().unwrap())?;
                fs::copy(file, output)?;
            }
            Ok(())
        })
        .map_err(|e| format!("Read Android images: {e}"))?;
    }
    if let Some(path) = required.first() {
        return Err(format!(
            "Expected a nonempty bundled image at assets/{path}."
        ));
    }
    Ok(())
}

fn excluded(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can also lead outside the app.
        const HIDDEN: u32 = 0x2;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & (HIDDEN | REPARSE_POINT) != 0
    }
    #[cfg(unix)]
    meta.is_symlink()
}

pub(crate) fn visit_images(
    src: &Path,
    visit: &mut impl FnMut(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    if excluded(&src.symlink_metadata()?) {
        return Ok(());
    }
    for item in fs::read_dir(src)? {
        let path = item?.path();
        let name = path
            .file_name()
            .unwrap()
            .to_str()
            .ok_or(std::io::ErrorKind::InvalidData)?;
        let meta = path.symlink_metadata()?;
        if name.starts_with('.') || excluded(&meta) {
            continue;
        }
        if meta.is_dir() {
            visit_images(&path, visit)?;
        } else if meta.is_file() && meta.len() > 0 && crate::hybrid_verify::bundled_image(name) {
            visit(&path)?;
        }
    }
    Ok(())
}
