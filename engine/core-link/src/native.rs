use super::{link_product, Admission, AdmissionHost, StyleColumn, DYNAMIC_LITERAL_COLOURS};
use exact_core_plan::{AdmissionSite, BindingKey};
use exact_kernel_style::StyleId;
use exact_plan::{BindingsId, BindingsRow, EventKind::Scrolldragstart, NodesId, Plan};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

/// The declarations of a computed style that the product's own parser reads.
pub(super) fn product_forms(
    plan: &Plan,
    binding: &BindingsRow,
    links: super::Links,
) -> Option<Vec<(exact_plan::Value, exact_core_plan::Declaration)>> {
    exact_core_plan::guarded_forms::<{ super::STYLE_CHOICES }>(plan, binding, links.styles?.parse)
}

/// A Rust expression for the plan's runtime links. Matching the complete
/// wire body prevents a different plan's operand from selecting stale code.
pub fn emit(p: &Plan) -> Result<String, String> {
    emit_current(p, false, false, false)
}

/// Emit product-scoped runtime links for a host whose scene catalogue carries
/// image nodes and sources (`exact_canvas_images`), even when the build tool
/// itself is compiled without that cfg.
pub fn emit_images(p: &Plan) -> Result<String, String> {
    emit_current(p, true, false, false)
}

/// Emit product-scoped Tier-2 runtime links selecting `driver_*_tier2` for `p`'s exact
/// solver set (`LLP 1236.000` D1, `P9`, `P18`).
pub fn emit_tier2(p: &Plan) -> Result<String, String> {
    emit_current(p, false, true, false)
}

/// Emit product-scoped Tier-2 runtime links with image nodes enabled (`LLP 1236.000` D1).
pub fn emit_images_tier2(p: &Plan) -> Result<String, String> {
    emit_current(p, true, true, false)
}

// The Android build uses the general emitters. Its compiled configuration
// selects the canvas tables. An explicit terminal or Apple target takes precedence.
fn emit_current(p: &Plan, images: bool, tier2: bool, development: bool) -> Result<String, String> {
    let canvas = (cfg!(exact_native)
        && AdmissionHost::CURRENT.presenter() == AdmissionHost::AndroidCanvas)
        .then_some(NativeTarget {
            host: AdmissionHost::CURRENT,
            scene_admission: None,
        });
    let images = images || exact_core_plan::IMAGE_NODES;
    emit_for(p, false, images, tier2, canvas, false, development).map(|(src, _)| src)
}

/// Generate canvas links on a build host without Android configuration flags.
pub fn emit_android(p: &Plan) -> Result<String, String> {
    let canvas = NativeTarget {
        host: AdmissionHost::AndroidCanvas,
        scene_admission: None,
    };
    emit_for(p, false, false, false, Some(canvas), false, false).map(|(src, _)| src)
}

/// Emit product-scoped links for a target native archive whose `exact_native` /
/// `exact_scene_admission` cfgs are known at build time (independent of the host tool's cfgs).
pub fn emit_native(
    p: &Plan,
    with_images: bool,
    tier2: bool,
    native: bool,
    scene_admission: bool,
) -> Result<String, String> {
    emit_native_with_colours(p, with_images, tier2, native, scene_admission, false)
}

/// Like [`emit_native`], optionally forcing literal-colour admission (`literal_colours = true`)
/// for target archives compiled with `--cfg exact_no_scene_colours` (`LLP 1252` D2.2).
pub fn emit_native_with_colours(
    p: &Plan,
    images: bool,
    tier2: bool,
    native: bool,
    scene: bool,
    colours: bool,
) -> Result<String, String> {
    let target = native.then_some(NativeTarget {
        scene_admission: Some(scene),
        host: AdmissionHost::Portable,
    });
    emit_for(p, false, images, tier2, target, colours, false).map(|(src, _)| src)
}

#[derive(Clone, Copy)]
pub(super) struct NativeTarget {
    pub scene_admission: Option<bool>,
    pub host: AdmissionHost,
}

// Both Apple archives use literal colours. Development builds select the
// same presenters as release builds and supply their own expression bodies.
macro_rules! apple_emitter {
    ($name:ident, $host:ident, $development:literal) => {
        pub fn $name(
            p: &Plan,
            with_images: bool,
            tier2: bool,
            native: bool,
            scene_admission: bool,
        ) -> Result<String, String> {
            let target = Some(NativeTarget {
                scene_admission: native.then_some(scene_admission),
                host: AdmissionHost::$host,
            });
            emit_for(p, false, with_images, tier2, target, true, $development).map(|(src, _)| src)
        }
    };
}

apple_emitter!(emit_uikit, UIKit, false);
apple_emitter!(emit_uikit_development, UIKit, true);
apple_emitter!(emit_appkit, AppKit, false);
apple_emitter!(emit_appkit_development, AppKit, true);

/// Check AppKit product admission without formatting Rust link source.
pub fn admit_appkit(p: &Plan, images: bool, native: bool, scene: bool) -> Result<(), String> {
    admit_appkit_with_sites(p, images, native, scene, &mut ProductGaps::default())
}

pub fn admit_appkit_with_sites(
    p: &Plan,
    images: bool,
    native: bool,
    scene: bool,
    sites: &mut ProductGaps,
) -> Result<(), String> {
    let target = Some(NativeTarget {
        scene_admission: native.then_some(scene),
        host: AdmissionHost::AppKit,
    });
    link_product::<false>(p, false, images, false, target, true, true, sites).map(drop)
}

/// Return the generated links and their property mask for archive selection.
pub fn emit_apple_with_sites(
    p: &Plan,
    images: bool,
    tier2: bool,
    host: AdmissionHost,
    scene_admission: Option<bool>,
    dev: bool,
    gaps: &mut ProductGaps,
) -> Result<(String, u32), String> {
    let target = Some(NativeTarget {
        host,
        scene_admission,
    });
    link_product::<true>(p, false, images, tier2, target, true, dev, gaps)
        .map(|(src, _, mask)| (src, mask))
}

pub const ANDROID_STYLES: super::Links = {
    use super::{dynamic, style, Links, StyleUnit};
    const BASE: Links = dynamic(StyleColumn::Web);
    Links {
        styles: Some(&StyleUnit {
            parse: style::android,
            ..*BASE.styles.unwrap()
        }),
        ..BASE
    }
};

pub(super) fn product_styles(
    terminal_surface: bool,
    literal_colours: bool,
    host: AdmissionHost,
) -> super::Links {
    use super::{column_links, terminal, APPKIT_LITERAL_COLOURS, BOUND_ROWS};
    match (terminal_surface, literal_colours, host) {
        (true, _, _) => terminal(),
        // Computed choices use the parser directly. Give it the same column as the Android session.
        (_, false, AdmissionHost::AndroidCanvas) => ANDROID_STYLES,
        (_, false, _) => {
            column_links::<BOUND_ROWS, true>(exact_kernel_style::style::metrics::column())
        }
        (_, true, AdmissionHost::AppKit) => APPKIT_LITERAL_COLOURS,
        (_, true, AdmissionHost::UIKit) => DYNAMIC_LITERAL_COLOURS.in_column(StyleColumn::Web),
        _ => DYNAMIC_LITERAL_COLOURS,
    }
}

pub(super) fn math_source(d: &super::Declaration) -> Option<super::style::math::Source> {
    if let super::Declaration::Set(super::StyleValue::Math(id)) = d {
        Some(super::style::math::Source::Dimension(*id))
    } else {
        None
    }
}

pub(super) fn named_reader(named: bool, lengths: bool, body: bool, scalar: bool) -> &'static str {
    match (named, lengths, body) {
        (true, true, _) => "named: Some(exact_core::style_ir::named::WITH_LENGTHS), ",
        (false, true, _) => "named: Some(exact_core::style_ir::named::LENGTHS_ONLY), ",
        (true, false, _) => "named: Some(exact_core_plan::NAMED_STYLES), ",
        (false, false, true) => "named: Some(exact_core::style_ir::named::BODY_READERS), ",
        _ if scalar => "",
        _ => "named: None, ",
    }
}

pub(super) fn style_choices(p: &Plan) -> u32 {
    exact_core_plan::guard_calls(p)
        | exact_core_plan::display_toggles(p)
        | exact_core_plan::optional_displays(p)
        | exact_core_plan::position_choices(p)
}

/// The styles reached by the plan's computed bindings, lowered before product link.
pub fn linked_styles(p: &Plan) -> Option<String> {
    super::style_entries::<true>(
        p,
        &exact_core_plan::bound_overflows(p).0,
        &mut BTreeSet::new(),
        exact_core_plan::unread_rows(p),
        style_choices(p),
        exact_core_plan::needs_offset_bases(&super::DYNAMIC.admit(p).ok()?.used),
        false,
        super::DYNAMIC,
        AdmissionHost::CURRENT,
        &mut Vec::new(),
        |_, _, _| Some(()),
    )
    .map(|(styles, _)| styles)
}

/// Visit generated cases and selected reader keys before coalescing identical arms.
/// A calculation is identified by its own operations. Table indices depend
/// on which other declarations the product links.
pub fn each_uikit_style(p: &Plan, visit: &mut dyn FnMut(BindingsId, &str)) -> Result<(), String> {
    use super::{style::math, style_entries};
    let mut gaps = Vec::new();
    let links = product_styles(false, true, AdmissionHost::UIKit);
    if let Some(issue) = length_refusals(p, links).next() {
        return Err(format!("{} {}", issue.message, issue.repair));
    }
    let result = style_entries::<false>(
        p,
        &exact_core_plan::bound_overflows(p).0,
        &mut BTreeSet::new(),
        exact_core_plan::unread_rows(p),
        style_choices(p),
        false,
        false,
        links,
        AdmissionHost::UIKit,
        &mut gaps,
        |index, case, math| {
            let id = BindingsId(index as u32);
            if let Some(source) = math {
                let b = p.binding(id);
                let mut key = format!("{} {} {case}", b.id, b.written);
                let mut ops = Vec::new();
                source.lower(&mut ops)?;
                for op in ops {
                    key.push_str(&math::format_op(op));
                }
                visit(id, &key);
            } else {
                visit(id, case);
            }
            Some(())
        },
    );
    if !gaps.is_empty() {
        return Err(paint_refusal(p, &gaps).0);
    }
    result
        .map(drop)
        .ok_or_else(|| "Cannot link UIKit style values. Rebuild the plan.".into())
}

/// Android supplies its native selection via the tool's own build configuration.
pub fn emit_module_development(p: &Plan, images: bool, tier2: bool) -> Result<String, String> {
    emit_current(p, images, tier2, true)
}

/// Select the reader for replacement plans before compiling the product.
pub fn enable_plan_updates(links: &mut String) {
    use exact_plan::code_links::{header, FAMILY_HEADINGS};
    if links.starts_with(header(false)) {
        links.replace_range(..header(false).len(), header(true));
    } else {
        assert!(links.starts_with(header(true)), "regenerate the core links");
    }
    if !links.contains(FAMILY_HEADINGS) {
        links.insert_str(header(true).len(), FAMILY_HEADINGS);
    }
}

pub(super) fn body_links(p: &Plan, session: bool, development: bool) -> Result<String, String> {
    let mut out = String::from(exact_plan::code_links::header(
        development || p.needs_code_paging(),
    ));
    let mut bodies = BTreeSet::new();
    if session {
        p.each_step_body(&mut |row| {
            if row.len > 0 {
                bodies.insert(p.code_at(row));
            }
        });
    }
    // Local packages can relocate every string operand without changing a host feature.
    // Validate the same code as a release, then resolve it from the current plan on boot.
    if session && development {
        for bytes in bodies {
            exact_core_eval::lower(&bytes)?;
        }
        out.push_str("exact_core_plan::Links {\n    body: exact_core_plan::Bodies { admits: None, lower: exact_core_eval::lower },\n    opcodes: exact_core_eval::supports,\n");
        return Ok(out);
    }
    if bodies.len() > 4_096 || bodies.iter().map(|b| b.len()).sum::<usize>() > 262_144 {
        capped_bodies(&mut out, bodies)?;
    } else {
        static_bodies(&mut out, bodies)?;
        out.push_str("    fn admits_body(wire: &[u8]) -> bool { linked(wire).is_some() }\n");
        out.push_str(BODY_LINK);
        out.push_str("        if let Some(steps) = linked(wire) { return Ok(steps.to_vec()); }\n");
    }
    out.push_str("        Err(\"unlinked Contract body; regenerate the evaluator links\".into())\n    } },\n    opcodes: |_| true,\n");
    Ok(out)
}

const BODY_LINK: &str = "exact_core_plan::Links {\n    body: exact_core_plan::Bodies { admits: Some(admits_body), lower: |wire| {\n";

fn static_bodies(
    out: &mut String,
    bodies: BTreeSet<exact_plan::CodeSlice<'_>>,
) -> Result<(), String> {
    // Thousands of overlapping patterns exhaust rustc's pattern checker.
    let indexed = bodies.len() > 256;
    out.push_str("    fn linked(wire: &[u8]) -> Option<&'static [exact_core_eval::Step]> {\n");
    out.push_str(if indexed {
        "        static BODIES: &[(&[u8], &[exact_core_eval::Step])] = &[\n"
    } else {
        "        match wire {\n"
    });
    for bytes in bodies {
        if indexed {
            write!(out, "            (b\"{}\", ", bytes.escape_ascii()).unwrap();
        } else if bytes.len() > 256 {
            // Slice patterns recurse once per byte. Compare long bodies in a guard.
            write!(
                out,
                "        _ if wire == b\"{}\" => Some(",
                bytes.escape_ascii()
            )
            .unwrap();
        } else {
            write!(out, "        {bytes:?} => Some(").unwrap();
        }
        exact_core_eval::write_linked_body(&bytes, out)?;
        out.push_str("),\n");
    }
    out.push_str(if indexed {
        r#"        ];
        BODIES.binary_search_by(|(bytes, _)| (*bytes).cmp(wire)).ok().map(|i| BODIES[i].1)
    }
"#
    } else {
        "        _ => None,\n        }\n    }\n"
    });
    Ok(())
}

/// Large products keep one reference per handler instead of one per instruction.
/// Check membership before decoding so even a valid foreign operand is refused.
fn capped_bodies(
    out: &mut String,
    bodies: BTreeSet<exact_plan::CodeSlice<'_>>,
) -> Result<(), String> {
    let mut handlers = BTreeSet::new();
    for bytes in &bodies {
        exact_core_eval::resolve_symbols(bytes, |op, call, name| {
            handlers.insert((op as u8, call.map(|f| f as u8), name));
        })?;
    }
    let exact_core::vm::bodies::Index {
        directory,
        data,
        hashed,
    } = exact_core::vm::bodies::encode(&bodies)?;
    writeln!(out, "    fn admits_body(wire: &[u8]) -> bool {{\n        exact_core::vm::bodies::contains::<{hashed}>(&{directory:?}, b\"{}\", wire)\n    }}", data.escape_ascii()).unwrap();
    out.push_str(BODY_LINK);
    out.push_str(
        r#"        if admits_body(wire) {
            return exact_core_eval::lower_linked(wire, |op, call| match (op as u8, call.map(|f| f as u8)) {
"#,
    );
    for (op, call, name) in handlers {
        writeln!(
            out,
            "                ({op}, {call:?}) => Some(exact_core_eval::{name}),"
        )
        .unwrap();
    }
    out.push_str("                _ => None,\n            });\n        }\n");
    Ok(())
}

pub(super) fn decoder_link(p: &Plan, property_mask: u32) -> String {
    let failures = !p.mutation_failures.is_empty();
    let mut decoder = if !p.has_timer_delays() {
        let name = if failures { "with_failures" } else { "new" };
        format!("{name}({property_mask}, PAGED_CODE)")
    } else {
        format!("with_timer_delays({property_mask}, PAGED_CODE, {failures})")
    };
    if !p.declared_defaults().is_empty() {
        decoder.push_str(exact_plan::code_links::FIELD_DEFAULTS);
    }
    if p.populated_tables_mask() & exact_plan::table_id::FUNCTION_MASK != 0 {
        decoder.push_str(exact_plan::code_links::FUNCTIONS);
    }
    if !p.refusals.is_empty() {
        decoder.push_str(".with_refusals()");
    }
    if p.has_live_sources() {
        decoder.push_str(exact_plan::code_links::LIVE_READS);
    }
    decoder
}

pub(super) fn clipboard_admission_link(plan: &Plan) -> &'static str {
    if plan
        .modules
        .iter()
        .any(|row| exact_core_plan::clipboard_module(plan, row))
    {
        "Some(exact_core_plan::admit_clipboard::<true>)"
    } else if plan.strings.iter().any(|name| name == "copyText")
        && plan.module_named("copyText").is_none()
        && exact_core_plan::any_command(plan, |name, argc| name == "copyText" && argc == 1)
    {
        "Some(exact_core_plan::admit_clipboard::<false>)"
    } else {
        "None"
    }
}

/// Whether the compiled app needs the built-in clipboard writer and grants its use.
pub fn clipboard_writer(
    plan: &exact_plan::Plan,
    manifest: &serde_json::Value,
) -> Result<bool, String> {
    if !exact_core_plan::clipboard_writer_required(plan) {
        return Ok(false);
    }
    if exact_core_plan::any_command(plan, |name, argc| {
        argc != 1 && exact_core_plan::clipboard_command(plan, name)
    }) {
        return Err("copyText takes one text argument".into());
    }
    let granted = manifest
        .get("grants")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .any(|v| v.as_str() == Some("clipboard.write"));
    if !granted {
        return Err("copyText(text) requires the clipboard.write grant in app.json".into());
    }
    Ok(true)
}

/// Read the app's grant only when its plan uses the clipboard writer.
pub fn app_clipboard_writer(plan: &Plan, manifest: &std::path::Path) -> Result<bool, String> {
    if !exact_core_plan::clipboard_writer_required(plan) {
        return Ok(false);
    }
    clipboard_writer(plan, &app_manifest(manifest)?)
}

pub(super) fn app_manifest(path: &std::path::Path) -> Result<serde_json::Value, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IosArchive {
    Origin,
    Account,
    Standalone,
}

/// Use the archive's iOS column and literal colours even on macOS (P13).
pub fn admit_ios(plan: &Plan, with_images: bool) -> Result<Admission, String> {
    admit_ios_with_sites(
        plan,
        with_images,
        IosArchive::Origin,
        &mut ProductGaps::default(),
    )
}

/// The account archive opens its engine with the account door's sources (LLP 1172.026.006 §8).
pub fn admit_ios_account(plan: &Plan) -> Result<Admission, String> {
    let images = super::plan_uses_images(plan);
    admit_ios_with_sites(
        plan,
        images,
        IosArchive::Account,
        &mut ProductGaps::default(),
    )
}

pub fn admit_ios_with_sites(
    plan: &Plan,
    with_images: bool,
    archive: IosArchive,
    sites: &mut ProductGaps,
) -> Result<Admission, String> {
    let links = DYNAMIC_LITERAL_COLOURS.in_column(StyleColumn::Ios);
    let links = super::split_readers(links, archive == IosArchive::Account);
    admit_product(
        plan,
        AdmissionHost::UIKit,
        links,
        with_images,
        archive != IosArchive::Origin,
        sites,
    )
    .map(|(admission, _)| admission)
}

pub(super) fn admit_product(
    plan: &Plan,
    target: AdmissionHost,
    mut links: super::Links,
    with_images: bool,
    product: bool,
    sites: &mut ProductGaps,
) -> Result<(Admission, u32), String> {
    *sites = ProductGaps::default();
    if product {
        sites.calculations.extend(length_refusals(plan, links));
    }
    let host = target.presenter();
    let providers = provider_mask(host, plan);
    links.property_mask |= providers;
    if with_images {
        links.property_mask |= exact_core_plan::IMAGES;
    }
    let mut reported = Reports::new();
    let admission = links.admit_on(target, plan, |site, key| {
        if matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit) {
            let (count, sites) = reported.entry(key.into()).or_default();
            *count += 1;
            sites.insert(site);
        }
    })?;
    if host == AdmissionHost::UIKit && admission.missing.contains_key("table.profiles") {
        super::check_uikit_decorations(plan)?;
    }
    reported.retain(|key, _| admission.missing.contains_key(key));
    if host == AdmissionHost::AppKit && !admission.missing.is_empty() {
        sites.appkit = Some(Box::new(AppkitGaps {
            missing: admission.missing.clone(),
            sites: reported
                .into_iter()
                .map(|(key, (_, ids))| (key, ids))
                .collect(),
        }));
    } else if host == AdmissionHost::UIKit && !sites.calculations.is_empty()
        || refused_filter(plan, |key| reported.get(key).map(|(_, sites)| sites))
    {
        sites.collect(plan, &admission.missing, reported);
        if !sites.paint.is_empty() && sites.other.is_empty() {
            return Err(paint_refusal(plan, &sites.paint).0);
        }
    }
    exact_core_plan::require_supported::<{ u32::MAX }>(&admission)?;
    if let Some(issue) = sites.calculations.first() {
        return Err(format!("{} {}", issue.message, issue.repair));
    }
    Ok((admission, providers))
}

pub(super) fn emit_for(
    p: &Plan,
    term: bool,
    images: bool,
    tier2: bool,
    target: Option<NativeTarget>,
    colours: bool,
    dev: bool,
) -> Result<(String, bool), String> {
    let mut sites = ProductGaps::default();
    link_product::<true>(p, term, images, tier2, target, colours, dev, &mut sites)
        .map(|(src, data, _)| (src, data))
}

pub(super) fn uses_open_srgb(
    host: AdmissionHost,
    id: StyleId,
    field: Option<exact_core_plan::paint::PaintField>,
) -> bool {
    use exact_core_plan::paint::PaintField as F;
    id == StyleId::TextColor
        || matches!(
            field,
            Some(F::Background | F::PressBackgroundColor | F::CaretColor | F::Border(_))
        )
        || host == AdmissionHost::AndroidCanvas && matches!(field, Some(F::Fill | F::Stroke))
}

pub(super) fn supports_open_paint(
    host: AdmissionHost,
    id: StyleId,
    field: Option<exact_core_plan::paint::PaintField>,
) -> bool {
    use exact_core_plan::paint::PaintField as F;
    field.is_some_and(F::supports_open_scalar)
        || host == AdmissionHost::AppKit && id == StyleId::PlaceholderColor
        || matches!(host, AdmissionHost::AppKit | AdmissionHost::AndroidCanvas)
            && matches!(
                field,
                Some(F::Fill | F::Stroke | F::CaretColor | F::ColorScheme)
            )
}

pub const COMPUTED: &str = "style-binding.computed";
pub const FILTER_VALUE: &str = "value.style.filter";
pub type PaintGap = (&'static str, AdmissionSite);

/// Keep the archive's exact admission result for the build diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppkitGaps {
    pub missing: exact_core_plan::Counts,
    pub sites: BTreeMap<String, BTreeSet<AdmissionSite>>,
}

#[derive(Default)]
pub struct ProductGaps {
    pub calculations: Vec<PresenterRefusal>,
    pub appkit: Option<Box<AppkitGaps>>,
    pub paint: Vec<PaintGap>,
    pub other: Vec<(String, Option<AdmissionSite>)>,
}

// The census counts each call. One Send site can locate several calls of the same module.
type Reports = BTreeMap<String, (usize, BTreeSet<AdmissionSite>)>;

pub fn refused_filter<'a>(
    plan: &Plan,
    sites: impl Fn(&str) -> Option<&'a BTreeSet<AdmissionSite>>,
) -> bool {
    sites(FILTER_VALUE).is_some()
        || sites(COMPUTED).is_some_and(|group| {
            group
                .iter()
                .any(|s| s.binding(plan).is_some_and(|b| b.is_style(StyleId::Filter)))
        })
}

impl ProductGaps {
    fn collect(&mut self, plan: &Plan, missing: &exact_core_plan::Counts, mut reported: Reports) {
        for (key, &count) in missing {
            let (covered, sites) = reported.remove(key).unwrap_or_default();
            if covered < count {
                self.other.push((key.clone(), None));
            }
            let style = [COMPUTED, FILTER_VALUE].into_iter().find(|&k| k == key);
            for site in sites {
                match style.filter(|_| site.binding(plan).and_then(|b| b.style_id()).is_some()) {
                    Some(cause) => self.paint.push((cause, site)),
                    None => self.other.push((key.clone(), Some(site))),
                }
            }
        }
        self.paint.extend(unlinked_uikit_paint(plan, missing));
        self.paint.sort_unstable();
        self.paint.dedup();
    }
}

pub const UIKIT_PAINT_REPAIR: &str = r#"Choose supported literal values in every branch. For example, use color-scheme=(scheme == "dark" ? "dark" : "light")."#;
pub const UIKIT_FILTER_REPAIR: &str = r#"Choose none or a literal blur between 0px and 64px. Use a string in scope, as in filter=(query.trim().isEmpty() ? "none" : "blur(4px)")."#;

/// A grouped diagnostic can suggest a blur only if it covers filters alone.
pub fn uikit_filter_repair<'a>(
    p: &Plan,
    count: usize,
    sites: impl IntoIterator<Item = &'a AdmissionSite, IntoIter: ExactSizeIterator>,
) -> Option<String> {
    let mut sites = sites.into_iter();
    (count > 0
        && sites.len() == count
        && sites.all(|&site| site.binding(p).is_some_and(|b| b.is_style(StyleId::Filter))))
    .then(|| UIKIT_FILTER_REPAIR.into())
}

/// A filter refusal can stop emission before it reports other open paints.
/// Use the archive's literal parser. A metric or a linked declaration
/// already has a literal value, and a rejected style needs its own repair.
pub fn unlinked_uikit_paint<'a>(
    p: &'a Plan,
    missing: &'a exact_core_plan::Counts,
) -> impl Iterator<Item = PaintGap> + 'a {
    let forms = exact_core_plan::guarded_forms::<{ super::STYLE_CHOICES }>;
    p.bindings.iter().enumerate().filter_map(move |(index, b)| {
        let id = b.style_id()?;
        let field = exact_core_plan::paint::field(id.name());
        if id == StyleId::Filter
            || (field.is_none() && id != StyleId::PlaceholderColor)
            || supports_open_paint(AdmissionHost::UIKit, id, field)
            || super::literal_value(p, &b).is_some()
            || missing.contains_key(&format!("style.{}", id.name()))
            || forms(p, &b, super::style::ios_literal).is_some()
        {
            return None;
        }
        Some((COMPUTED, AdmissionSite::Binding(BindingsId(index as u32))))
    })
}

const LENGTH_REPAIR: &str = "Use a pixel length such as `24px`, or choose between literal lengths.";

/// Check the same whole values and live templates that the product emits.
/// A reader serves every node with the same property and written bit.
pub fn length_refusals(p: &Plan, links: super::Links) -> impl Iterator<Item = PresenterRefusal> {
    use super::style::{is_length, lowers, open_lengths, Missing};
    use exact_kernel_style::style::calc::math_function;
    let _batch = super::style::theme_batch::enter(p);
    let by_platform = p.resources.iter().any(|row| {
        p.str(row.source) == exact_plan::page::SOURCE && p.field_index(row.ty, "platform").is_some()
    });
    let mut readers = BTreeMap::<_, Vec<_>>::new();
    let mut pending = Vec::new();
    let mut unread = BTreeMap::new();
    for (index, b) in p.bindings.iter().enumerate() {
        let Some(id) = b.style_id().filter(|&id| is_length(id)) else {
            continue;
        };
        let Some(styles) = links.styles else { continue };
        let parse = styles.parse;
        let key = BindingsId(index as u32);
        let words = readers.entry((b.id, b.written)).or_default();
        // A closed choice must link every alternative, even on an inactive arm.
        if let Some(value) = super::literal_value(p, &b) {
            if parse(p, &b, &value).is_some_and(|decl| !lowers(&decl)) {
                unread.insert(key, value.as_str().and_then(math_function));
            } else if let (StyleId::LineHeight, Some(word)) = (id, value.as_str()) {
                words.push((key, word.to_owned(), ""));
            }
        } else if let Some(forms) = product_forms(p, &b, links) {
            for (value, decl) in forms {
                if !lowers(&decl) {
                    unread.insert(key, value.as_str().and_then(math_function));
                }
            }
        } else {
            // A helper can choose a line height that no single template spells.
            let known = (id == StyleId::LineHeight)
                .then(|| exact_core_plan::LineHeights::known(p, &b))
                .flatten();
            for (v, _) in known.map(|(values, _)| values).unwrap_or_default() {
                let decl =
                    super::style::metric(p, &b, &v, StyleColumn::Web).or_else(|| parse(p, &b, &v));
                if let (Some(text), true) = (v.as_str(), decl.as_ref().is_some_and(lowers)) {
                    words.push((key, text.into(), ""));
                }
            }
            let lengths = open_lengths(p, &b, index, parse);
            for (v, _) in lengths.fixed {
                if let Some(text) = v.as_str() {
                    words.push((key, text.into(), ""));
                }
            }
            for (head, tail, _) in lengths.terms {
                words.push((key, head.into(), tail));
            }
            if !by_platform && !lengths.unread.is_empty() {
                pending.push((key, b, lengths.unread));
            }
        }
    }
    for (key, b, texts) in pending {
        // The values that shared writers assemble for this line height cover its parts.
        let joined = std::cell::LazyCell::new(|| {
            b.is_style(StyleId::LineHeight) && exact_core_plan::LineHeights::covers_fragments(p, &b)
        });
        for (text, tail) in texts {
            let linked = readers[&(b.id, b.written)]
                .iter()
                .any(|(owner, prefix, suffix)| {
                    let head = text.trim_end_matches('-') == prefix;
                    let whole = |tail| {
                        suffix.is_empty() && prefix.starts_with(text) && prefix.contains(tail)
                    };
                    match tail {
                        Missing::Invalid => false,
                        Missing::Template(tail) => {
                            head && *suffix == tail || *joined && whole(tail)
                        }
                        Missing::Partial(tail) => {
                            head && suffix.starts_with(tail)
                                || (*owner != key || *joined) && whole(tail)
                        }
                        Missing::Whole | Missing::Part => {
                            let covered = *owner != key || matches!(tail, Missing::Part) && *joined;
                            head || suffix.contains(text) || covered && prefix.contains(text.trim())
                        }
                    }
                });
            if !linked {
                unread.insert(key, math_function(text));
                break;
            }
        }
    }
    let mut refused = Vec::new();
    for (index, node) in (0..).zip(p.nodes.iter()) {
        for id in node.bindings.iter() {
            let Some(&name) = unread.get(&id) else {
                continue;
            };
            let b = p.binding(id);
            let Some(property) = b.style_id() else {
                continue;
            };
            let mut names = property.name().replace('_', "-");
            // A shorthand expands to one binding per side at the same site.
            if let Some((group, count)) = shorthand(property) {
                let mut sides = node.bindings.iter().filter(|&other| {
                    let row = p.binding(other);
                    row.expr == b.expr && row.style_id().and_then(shorthand) == Some((group, count))
                });
                let first = sides.next();
                if sides.count() + 1 == count {
                    if first != Some(id) {
                        continue;
                    }
                    names = group.into();
                }
            }
            let live = super::style_operand(property).is_some_and(|p| p.accepts_math_input());
            let (key, message, repair) = match name {
                Some(name) if live => (
                    format!("style.{names}"),
                    format!("The product cannot link this computed `{name}()` for {names}."),
                    "Use one numeric pixel term, as in `calc(50% - ${gap}px)`. Write a zero length as 0px.",
                ),
                _ => (COMPUTED.into(), format!("The product cannot read a length computed for {names}."), LENGTH_REPAIR),
            };
            refused.push(PresenterRefusal {
                key,
                message,
                repair: repair.into(),
                sites: [AdmissionSite::NodeBinding(exact_plan::NodesId(index), id)].into(),
            });
        }
    }
    refused.into_iter()
}

fn shorthand(id: StyleId) -> Option<(&'static str, usize)> {
    if matches!(id, StyleId::RowGap | StyleId::ColumnGap) {
        return Some(("column-gap, row-gap", 2));
    }
    let field = super::style_operand(id)?;
    if field.padding_side().is_some() {
        Some(("padding", 4))
    } else if field.margin_side().is_some() {
        Some(("margin", 4))
    } else {
        None
    }
}

pub fn uikit_paint_repair(binding: &BindingsRow) -> &'static str {
    match binding.style_id() {
        Some(id) if super::style::is_length(id) => LENGTH_REPAIR,
        Some(StyleId::Filter) => UIKIT_FILTER_REPAIR,
        Some(StyleId::Display) => {
            r#"Choose a supported display value in each branch, as in display=(visible ? "flex" : "none")."#
        }
        Some(id) if !is_paint(id) => "Use a supported literal for this style in each branch.",
        _ => UIKIT_PAINT_REPAIR,
    }
}

fn is_paint(id: StyleId) -> bool {
    id == StyleId::PlaceholderColor || exact_core_plan::paint::field(id.name()).is_some()
}

pub fn paint_refusal(p: &Plan, gaps: &[PaintGap]) -> (String, &'static str) {
    use AdmissionSite::NodeBinding;
    if gaps
        .iter()
        .any(|g| matches!(g, &(FILTER_VALUE, NodeBinding(..))))
    {
        let hint = if gaps.iter().any(|gap| {
            matches!(gap, &(FILTER_VALUE, NodeBinding(id, _))
                if p.node(id).node_type == exact_core_plan::vocab::NodeType::View as u8)
        }) {
            "Use a literal blur on a childless box without borders. Limit other styles to width, height, background-color, align-self, opacity and one literal radius such as `border-radius=15`. Put margins and positioning on the parent."
        } else {
            "Apply filter to a standalone text label or image. Move the background and border to a wrapper."
        };
        let message = format!("UIKit cannot draw this foreground blur ({FILTER_VALUE}). {hint}");
        return (message, hint);
    }
    if !gaps.is_empty() && gaps.iter().all(|(key, _)| *key == FILTER_VALUE) {
        let message = format!("UIKit received an unsupported filter value. {UIKIT_FILTER_REPAIR}");
        return (message, UIKIT_FILTER_REPAIR);
    }
    let fields = gaps
        .iter()
        .filter_map(|(_, site)| site.binding(p)?.style_id());
    let paint = fields.clone().all(is_paint);
    let fields: BTreeSet<_> = fields.map(|id| id.name().replace('_', "-")).collect();
    let repair = match gaps.first().and_then(|(_, site)| site.binding(p)) {
        Some(b) if fields.len() == 1 => uikit_paint_repair(&b),
        _ => "Choose supported literal values in every branch.",
    };
    let fields = fields.into_iter().collect::<Vec<_>>().join(", ");
    let problem = if paint {
        "has no paint reader for"
    } else {
        "cannot evaluate"
    };
    let message = format!("The specialized iOS product {problem} {fields}. {repair}");
    (message, repair)
}

#[path = "android_interactive.rs"]
mod interactive;

/// Admission for the Android source host (LLP 1209.002 D1).
pub fn check_android_source_plan(plan: &Plan) -> Result<(), String> {
    use exact_core_plan::vocab::{NodeType, PropId, StyleId::*};

    if super::plan_uses_composition_end(plan) {
        return Err("For compositionend on Windows, supply --host-pack STAGE built with the Android hybrid host for this plan.".into());
    }
    let paragraphs = super::plan_uses_paragraphs(plan);
    if plan.nodes.iter().any(|node| {
        node.node_type != NodeType::View as u8
            && exact_core_plan::node_bindings(plan, &node).any(|b| b.is_style(BackgroundImage))
    }) {
        return Err("Set background-image on a view containing the text or image.".into());
    }
    let run_binding = |b: BindingsRow| {
        b.is_prop(PropId::Text)
            || b.is_prop(PropId::FontShorthand)
            || matches!(
                b.style_id(),
                Some(
                    FontSize
                        | FontWeight
                        | FontStyle
                        | FontFamily
                        | FontVariantNumeric
                        | LetterSpacing
                        | TextColor
                )
            )
    };
    // Android measures and paints each run as a span with no layout box of its own.
    let text = |id| plan.node(id).node_type == NodeType::Text as u8;
    if exact_core_plan::mount_parents(plan).any(text)
        || plan.nodes.iter().any(|node| {
            node.parent.is_some_and(text)
                && (node.node_type != NodeType::Text as u8
                    || !exact_core_plan::node_bindings(plan, &node).all(run_binding))
        })
    {
        return Err("An inline text run supports text, color, font styles and letter spacing. Set padding and background-color on the paragraph. Place images outside it.".into());
    }
    let supported = |b: BindingsRow, button: bool, field: bool| {
        if field {
            if b.is_prop(PropId::Value) {
                return interactive::slot_read(plan, b.expr, exact_plan::TypeKind::String);
            }
            if b.is_prop(PropId::Placeholder) || b.is_prop(PropId::AccessibilityLabel) {
                return b.direct_text(plan).is_some();
            }
            if b.is_prop(PropId::Type) {
                return b.direct_text(plan) == Some("text");
            }
        }
        if button
            && !b.written
            && (b.is_prop(PropId::Type)
                || b.is_prop(PropId::AccessibilityRole)
                || b.is_style(Appearance)
                || b.is_style(BoxSizing))
        {
            return b.direct_text(plan).is_some();
        }
        if b.is_prop(PropId::TestId) {
            return b.direct_text(plan).is_some();
        }
        if b.is_prop(PropId::ImageSource) {
            return b
                .direct_text(plan)
                .is_some_and(|src| src.starts_with("assets/"));
        }
        if b.is_prop(PropId::Text) {
            return b.direct_text(plan).is_some() || interactive::local_read(plan, b.expr);
        }
        let style = match b.style_id() {
            Some(Width | Height | PaddingTop | PaddingRight | PaddingBottom | PaddingLeft) => true,
            Some(Display | FlexDirection | AlignItems | JustifyContent) => true,
            Some(RowGap | ColumnGap) => true,
            Some(AccentColor | ColorScheme | BackgroundColor) => true,
            Some(BackgroundImage) => true,
            Some(
                LineHeight | LineClamp | WhiteSpace | TextAlign | TextWrapStyle | OverflowWrap,
            ) => !paragraphs,
            _ => run_binding(b),
        };
        style
            && exact_core_plan::literal_value(plan, &b).is_some_and(|value| {
                !b.is_style(BackgroundImage) || super::parse_style(plan, &b, &value).is_some()
            })
    };
    if !plan.nodes.iter().all(|n| {
        let button = exact_core_plan::button_box(plan, &n) || exact_core_plan::button(plan, &n);
        let input = exact_core_plan::handles(plan, &n, exact_plan::EventKind::Input);
        let field = n.node_type == NodeType::TextInput as u8
            && n.handlers.len == 1
            && input
            && exact_core_plan::node_bindings(plan, &n).any(|b| b.is_prop(PropId::Value));
        ((button && !input)
            || field
            || (n.handlers.is_empty()
                && matches!(
                    NodeType::from_wire(n.node_type),
                    Some(NodeType::View | NodeType::Text | NodeType::Image)
                )))
            && exact_core_plan::node_bindings(plan, &n).all(|b| supported(b, button, field))
    }) || !plan.looks.iter().all(|look| {
        look.bindings
            .iter()
            .all(|id| supported(plan.binding(id), false, false))
    }) || !interactive::supported(plan)
        || !plan.resources.is_empty()
        || !plan.routes.is_empty()
        || !plan.timers.is_empty()
        || !plan.sources.is_empty()
        || !plan.keyframes.is_empty()
        || plan.root_settings_required()
        || exact_core_plan::wakelock_required(plan)
        || (paragraphs && super::plan_needs_tier2_text(plan))
    {
        return Err("Windows source builds support views, text, bundled images, buttons, keyed rows and text inputs with local state. Supply --host-pack STAGE for another app.".into());
    }
    Ok(())
}

pub struct PresenterRefusal {
    pub key: String,
    pub message: String,
    pub repair: String,
    pub sites: BTreeSet<AdmissionSite>,
}

/// Check the commands at compile time and again with the linked Android presenters.
pub fn check_android_commands(
    plan: &Plan,
    fields: bool,
    reveals: bool,
) -> Result<(), &'static str> {
    let mut check = Ok(());
    exact_core_plan::any_command(plan, |name, arity| {
        check = match (name, arity) {
            ("focus", 1) | ("blur", 0 | 1) if fields => Ok(()),
            ("focus" | "blur", _) => {
                Err("Use focus(id), blur() or blur(id) with --cfg exact_field_commands")
            }
            ("scrollIntoView", 4 | 7) if reveals => Ok(()),
            ("scrollIntoView", _) => {
                Err("Use element or keyed scrollIntoView with --cfg exact_list_reveals")
            }
            _ => Ok(()),
        };
        check.is_err()
    });
    check
}

const REFRESH_REPAIR: &str =
    "Remove `refresh` and `refreshing`. Use a button to run the refresh action.";

/// Android check and the APK linker must reject the same missing presenters.
pub fn android_presenter_refusals(p: &Plan) -> impl Iterator<Item = PresenterRefusal> {
    use exact_core_plan::binding_closed_values;
    use exact_core_plan::presentation::{
        carries, drag, may_have_gesture, scale_origin, transition_text,
    };
    use exact_motion::{Property, Transitions};
    use std::collections::BTreeMap;

    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Gap {
        Transition(Property),
        OpenTransition,
        OpenAnimation,
        BorderPattern,
        InitialColour,
        Range,
        PullToRefresh,
        FrameNavigation,
    }

    let mut gaps = BTreeMap::<Gap, BTreeSet<_>>::new();
    let mut record = |gap, site| gaps.entry(gap).or_default().insert(site);
    for node in exact_core_plan::range_inputs(p) {
        record(Gap::Range, AdmissionSite::Node(node));
    }
    for site in super::refresh_sites(p) {
        record(Gap::PullToRefresh, site);
    }
    for (id, node) in exact_core_plan::native_tables::listeners(p, exact_plan::EventKind::Navigate)
    {
        if node.node_type == exact_core_plan::vocab::NodeType::WebView as u8 {
            record(Gap::FrameNavigation, AdmissionSite::Node(id));
        }
    }
    let mut border_pattern = super::predicates::border_pattern(p);
    // A gesture's spring owns the translation, scale and opacity of its box, or of the photo it drags.
    let gestured: BTreeSet<_> = p
        .nodes
        .iter()
        .filter(|node| may_have_gesture(p, node))
        .chain(
            (0..p.nodes.len() as u32)
                .filter_map(|id| drag(p, NodesId(id), true))
                .map(|(target, _)| p.node(target)),
        )
        .flat_map(|node| node.bindings.iter())
        .collect();
    // The engine reserves translation for the offset from the centre to the scale pivot.
    let pivots: BTreeSet<_> = p
        .nodes
        .iter()
        .filter(|node| exact_core_plan::node_bindings(p, node).any(|b| scale_origin(p, node, &b)))
        .flat_map(|node| node.bindings.iter())
        .collect();
    // The canvas receives final rotations, and the width and colour of each edge.
    for (index, b) in p.bindings.iter().enumerate() {
        if b.kind != exact_plan::BindingKind::Style {
            continue;
        }
        let id = BindingsId(index as u32);
        let site = AdmissionSite::Binding(id);
        if b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation) {
            if super::literal_value(p, &b).is_none()
                && product_forms(p, &b, ANDROID_STYLES).is_none()
            {
                record(Gap::OpenAnimation, site);
            }
        } else if b.id == StyleId::Transition as u16 {
            // One entry the row cannot carry drops the whole list.
            let plays = carries(p, &b) && !gestured.contains(&id);
            let known = binding_closed_values(p, &b, |value| {
                let rows = Transitions::parse(transition_text(&value)?).ok()?;
                for property in [Property::Translate, Property::Opacity, Property::Rotate] {
                    if (property == Property::Rotate
                        || !plays
                        || (property == Property::Translate && pivots.contains(&id)))
                        && rows.matching(property).is_some_and(|row| row.starts())
                    {
                        record(Gap::Transition(property), site);
                    }
                }
                Some(())
            });
            if known.is_none() {
                record(Gap::OpenTransition, site);
            }
        } else if border_pattern(b) {
            record(Gap::BorderPattern, site);
        } else if super::style::invalid_initial_colour(p, &b) {
            record(Gap::InitialColour, site);
        }
    }
    gaps.into_iter().map(|(gap, sites)| {
        let (key, message, repair) = match gap {
            Gap::Transition(property) => {
                let name = property.name();
                (
                    format!("host.android.transition.{name}"),
                    format!("Android cannot animate `{name}` with this `transition`."),
                    format!("Omit `transition` for an immediate `{name}` change. On a box without a `gesture` or `transform-origin`, Android animates `opacity`, `scale` and `translate` with a keyword, `cubic-bezier()` or `-exact-spring()` easing."),
                )
            }
            Gap::OpenAnimation => (
                "host.android.animation".into(),
                "Android cannot read every value of this animation.".into(),
                "Write a complete animation string as a literal or choose between complete literal strings.".into(),
            ),
            Gap::OpenTransition => (
                "host.android.transition".into(),
                "Android cannot check every property in this transition.".into(),
                "Use a literal transition or omit `transition`.".into(),
            ),
            Gap::BorderPattern => (
                "host.android.border-pattern".into(),
                "Android draws dashed and dotted borders as solid lines.".into(),
                "Use `solid` for the border style or `none` to hide the border.".into(),
            ),
            Gap::InitialColour => (
                "host.android.initial-colour".into(),
                "Android cannot read this record field as a colour.".into(),
                "Initialize the field with a colour such as `#123456` or `AccentColor`.".into(),
            ),
            Gap::Range => (
                "input.range".into(),
                "Android cannot display or adjust `input type=\"range\"`.".into(),
                "Use buttons to set the value or change it by one step.".into(),
            ),
            Gap::PullToRefresh => (
                "host.android.pull-to-refresh".into(),
                "Android has no pull-to-refresh control for a `scroll` or `list`.".into(),
                REFRESH_REPAIR.into(),
            ),
            Gap::FrameNavigation => (
                "host.android.iframe-navigate".into(),
                "Android cannot deliver `navigate=` on an `iframe`.".into(),
                "Use a Contract link to open the destination.".into(),
            ),
        };
        PresenterRefusal { key, message, repair, sites }
    })
    .chain(length_refusals(p, super::ANDROID_STYLES))
}

/// Check that the selected native target can present every admitted style and control.
pub(super) fn require_presenters(p: &Plan, target: Option<NativeTarget>) -> Result<(), String> {
    use exact_core_plan::presentation::rotates;

    let scene = target.and_then(|t| t.scene_admission).is_some();
    let host = target.map(|t| t.host.presenter());
    // The Apple metric column alone does not select a scene presenter.
    let apple_scene = scene && matches!(host, Some(AdmissionHost::UIKit | AdmissionHost::AppKit));
    let reason = if !matches!(
        host,
        Some(AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::AndroidCanvas)
    ) && super::plan_uses_composition_end(p)
    {
        "This host cannot report compositionend. Use submit on a single-line input."
    } else if !scene && p.handlers.iter().any(|h| h.event == Scrolldragstart) {
        "scrolldragstart requires the native UIKit scroll delegate"
    } else if !scene && exact_core_plan::uses_text_selection(p) {
        "selectable paragraphs require a native Apple text presenter"
    } else if host == Some(AdmissionHost::AndroidCanvas) {
        if let Some(issue) = android_presenter_refusals(p).next() {
            return Err(format!("{} {}", issue.message, issue.repair));
        }
        return check_android_commands(p, true, true).map_err(String::from);
    } else if !apple_scene && super::plan_uses_gradient(p) {
        "linear backgrounds require a native LinearGradient presenter"
    } else if !apple_scene && p.bindings.iter().any(|b| rotates(&b)) {
        "Select the native UIKit transform presenter, use a z rotation on AppKit or an Android canvas leaf, or remove `rotate`."
    } else if scene || host == Some(AdmissionHost::UIKit) {
        return Ok(());
    } else if super::plan_uses_refresh(p) {
        return Err(format!(
            "pull-to-refresh requires a native Table::Refresh presenter. {REFRESH_REPAIR}"
        ));
    } else if super::plan_uses_press_feedback(p) {
        "press feedback (`-exact-press-opacity` / `:active` press styles) requires a native target with `Table::PressFeedback`; fix: target iOS or remove press-feedback styles"
    } else if super::plan_uses_animations(p) {
        "CSS keyframe animations (`animation` / `-exact-exit-animation`) require a native target with `Table::KeyframeAnim`; fix: target iOS or remove animation declarations"
    } else {
        return Ok(());
    };
    Err(reason.into())
}

/// Admission and the generated product must agree on which host readers are present.
fn provider_mask(host: AdmissionHost, plan: &Plan) -> u32 {
    use exact_core_plan as core;
    use AdmissionHost::{AndroidCanvas, AppKit, UIKit};
    let mut mask = 0;
    if !matches!(host, UIKit | AppKit | AndroidCanvas) {
        return 0;
    }
    if core::clipboard_writer_required(plan) {
        mask |= core::CLIPBOARD_WRITER;
    }
    if core::wakelock_required(plan) {
        mask |= core::WAKELOCK;
    }
    if host == UIKit && core::orientationlock_required(plan) {
        mask |= core::ORIENTATIONLOCK;
    }
    mask
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
