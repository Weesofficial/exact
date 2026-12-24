use crate::plan::Plan;
use exact_kernel_style::PropId;

pub(crate) fn surface_paint(
    plan: &Plan,
    census: &mut crate::census::Census,
    site: usize,
    binding: exact_plan::BindingsRow,
    property: &str,
    text: &str,
) -> Result<(), String> {
    use exact_kernel_style::StyleId;
    let parts = contract_lower::part_colors::components(property, text)?;
    let tuples = crate::mode::control_tuples(plan, exact_plan::NodesId(site as u32));
    let color = exact_plan::BindingsRow {
        kind: exact_plan::BindingKind::Style,
        id: StyleId::TextColor as u16,
        ..binding
    };
    let mut colors = Vec::with_capacity(parts.len());
    for part in parts {
        let (leaf, _) =
            crate::mode::leaf(plan, &color, &exact_plan::Value::str(part), &tuples, census)?;
        census.paired_paint |= leaf.paired;
        let css = leaf
            .text
            .strip_prefix("color:")
            .and_then(|s| s.strip_suffix(';'))
            .ok_or("expected a color declaration")?;
        colors.push(css.to_owned());
    }
    let value = if colors.is_empty() {
        "auto".into()
    } else {
        colors.join(" ")
    };
    let rule = census.control_paint.entry(site).or_default();
    use std::fmt::Write;
    let owner = format!(r#"[data-exact-control="{site}"]"#);
    if let Some(property) = property.strip_prefix("::backdrop ") {
        write!(rule, "dialog{owner}::backdrop{{{property}:{value}}}").unwrap();
    } else if let Some(property) = property.strip_prefix("::selection ") {
        // Each originating element inherits its nearest selection theme, including a field's editor.
        let var = format!("--exact-selection-{property}");
        write!(rule, "@media (forced-colors:none){{{owner}{{{var}:{value}}}:where({owner},{owner} *)::selection{{{property}:var({var})}}}}").unwrap();
    } else {
        write!(
            rule,
            "@media (forced-colors:none){{{owner}{{scrollbar-color:{value}}}}}"
        )
        .unwrap();
    }
    Ok(())
}

pub(crate) fn part_rule(plan: &Plan, name: &str, value: &str) -> Result<(), String> {
    let Some(&(part, _, property)) = contract_lower::dataset::PAINT_PARTS
        .iter()
        .find(|&&(_, key, _)| name.strip_prefix("data-") == Some(key))
    else {
        return Ok(());
    };
    if !contract_lower::dataset::part_value(property, value) {
        return Err(format!("invalid {part}"));
    }
    if property == contract_lower::dataset::FRAME_SIZING {
        // The preview head includes the rules for frames first mounted on another route.
        return Ok(());
    }
    let mut rules = plan.facts.part_rules.borrow_mut();
    if matches!(property, "transition" | "box-shadow") {
        // Active wins over hover regardless of the order of the collected rules.
        let (pointer, state) = match part.split_once("::").map(|(state, _)| state) {
            Some(":active") => ("", ":enabled:active"),
            Some(":hover") => (" and (any-hover:hover)", ":enabled:where(:hover)"),
            _ => ("", ""),
        };
        let motion = "(prefers-reduced-motion:no-preference) and ";
        let motion = crate::control_emission::pick(property == "transition", motion);
        for pseudo in ["::-webkit-slider-thumb", "::-moz-range-thumb"] {
            rules.insert(format!("@media {motion}(forced-colors:none){pointer}{{input[{name}=\"{value}\"]{state}{pseudo}{{{property}:{value}}}}}"));
        }
    } else if part.starts_with("::slider-") {
        let scalar = if matches!(property, "height" | "width") {
            format!("{}px", value.strip_suffix("px").unwrap_or(value))
        } else {
            value.to_owned()
        };
        rules.insert(format!(
            "input[{name}=\"{value}\"]{{--{}:{scalar}}}",
            &name[5..]
        ));
        rules.insert(include_str!("slider.css").trim().to_owned());
    } else if part.starts_with("::color-swatch ") {
        let input = format!("input[type=color][{name}=\"{value}\"]");
        let size = value.strip_suffix("px").unwrap_or(value);
        rules.insert(format!(
            "{input}::-webkit-color-swatch-wrapper{{padding:0}}"
        ));
        for pseudo in ["::-webkit-color-swatch", "::-moz-color-swatch"] {
            rules.insert(format!("{input}{pseudo}{{{property}:{size}px}}"));
        }
    } else {
        rules.insert(format!(
            "dialog[{name}=\"{value}\"]::backdrop{{{property}:{value}}}"
        ));
    }
    Ok(())
}

/// The properties that say what a material is.
pub(super) const MATERIAL: [PropId; 2] =
    [PropId::BackgroundMaterial, PropId::ProgressiveBlurRadius];

pub(super) fn is_material(binding: &exact_plan::BindingsRow) -> bool {
    MATERIAL
        .into_iter()
        .any(|id| crate::grouped::is_prop(binding, id))
}

pub(super) fn material_attribute(
    plan: Option<&Plan>,
    id: PropId,
    value: &exact_kernel_style::PropValue,
    tag: &str,
) -> Result<String, String> {
    if id == PropId::ProgressiveBlurRadius {
        let radius = value.as_float().or(value.as_int().map(|n| n as f64));
        let radius = blur_radius(plan, radius)?;
        return Ok(super::html_attribute("data-exact-blur", &radius));
    }
    let name = value.as_str();
    Ok(if material(plan, name, tag)? {
        super::html_attribute("data-exact-material", name.unwrap_or_default())
    } else {
        String::new()
    })
}

/// The tag a material is checked against. A layer inside a box that scrolls moves with its content.
pub(super) fn layer_tag<'a>(plan: &Plan, site: usize, id: PropId, tag: &'a str) -> &'a str {
    let node = || plan.node(exact_plan::NodesId(site as u32));
    let scrolls = || crate::route_scroll::is_scroller(plan, site, &node());
    if id == PropId::BackgroundMaterial && scrolls() {
        return "scroll";
    }
    tag
}

/// Checks a `backgroundMaterial` name, records its rule on `plan` and tells whether it paints.
fn material(plan: Option<&Plan>, name: Option<&str>, tag: &str) -> Result<bool, String> {
    if name == Some("none") {
        return Ok(false);
    }
    let (name, row) = name
        .and_then(|name| Some((name, exact_kernel_style::generated::material(name)?)))
        .ok_or("backgroundMaterial needs a material's name or none")?;
    let marked = format!("[data-exact-material={name}]");
    // An authored background replaces the tint, so the tint has no specificity. A pressable's
    // inline reset would beat that, so it reads the property. The filter beats an authored one.
    let paint = |tint: &str, filter: &str| {
        format!(":where({marked}){{background-color:{tint}}}{marked}{{--exact-tint:{tint}!important;backdrop-filter:{filter}!important}}")
    };
    let [light, dark] = [row.light, row.dark].map(|c| format!("#{:08x}", u32::from_be_bytes(c)));
    let tint = format!("light-dark({light},{dark})");
    let filter = format!("blur({}px) saturate({}%)", row.blur, row.saturate);
    let (mut material, mut opaque) = (paint(&tint, &filter), paint("Canvas", "none"));
    if name == "progressive-blur" {
        if matches!(
            tag,
            "input"
                | "textarea"
                | "select"
                | "progress"
                | "img"
                | "svg"
                | "audio"
                | "video"
                | "iframe"
                | "canvas"
                | "scroll"
        ) {
            return Err(format!(
                "a {tag} cannot show progressive-blur; put it on a box around it"
            ));
        }
        // One element cannot fade its blur without fading its content, so the blur has a layer under
        // every child. It ends at the centre of the last row of pixels.
        material = format!(":where({marked}){{position:relative;isolation:isolate;--exact-blur:{}px}}{marked}{{backdrop-filter:none!important}}{marked}::after{{content:\"\";position:absolute;inset:0;z-index:-2147483648;border-radius:inherit;pointer-events:none;backdrop-filter:blur(var(--exact-blur));mask-image:linear-gradient(#000,#0000 calc(100% - .5px))}}", row.blur);
        opaque.push_str(&format!("{marked}::after{{display:none}}"));
        if tag == "dialog" {
            // The browser places a dialog, and a class can still place it another way.
            material.push_str(&format!("dialog:where({marked}){{position:revert}}"));
        }
    }
    let query = "@media (prefers-reduced-transparency:reduce),(forced-colors:active)";
    let rule = format!("{material}{query}{{{opaque}}}");
    if let Some(plan) = plan {
        plan.facts.materials.borrow_mut().insert(rule);
    }
    Ok(true)
}

/// The attribute of a `progressiveBlurRadius`, held to the range every host draws.
fn blur_radius(plan: Option<&Plan>, radius: Option<f64>) -> Result<String, String> {
    let radius = radius
        .filter(|radius| radius.is_finite())
        .ok_or("progressiveBlurRadius needs a finite number")?
        .clamp(0.0, 100.0);
    if let Some(plan) = plan {
        let rule = format!("[data-exact-blur=\"{radius}\"]{{--exact-blur:{radius}px}}");
        plan.facts.materials.borrow_mut().insert(rule);
    }
    Ok(radius.to_string())
}

/// The attribute of a material, or of a blur radius, that state selects.
pub(super) fn live_material(
    plan: &Plan,
    site: usize,
    id: PropId,
    code: exact_plan::Code,
    scope: &crate::expr::Scope,
    tag: &str,
) -> Result<String, String> {
    let tag = layer_tag(plan, site, id, tag);
    let blur = id == PropId::ProgressiveBlurRadius;
    let mut paints = blur;
    let mut print = |value: &exact_plan::Value| {
        if blur {
            let radius = blur_radius(Some(plan), value.as_number())?;
            return Ok(crate::resource::quote(&radius));
        }
        paints |= material(Some(plan), value.as_str(), tag)?;
        Ok(crate::resource::quote(value.as_str().unwrap_or_default()))
    };
    let name = match crate::bindings::fixed_value(plan, code) {
        Some(value) => print(&value)?,
        None => crate::expr::finite(plan, code, scope, &mut print)?.0,
    };
    // Live attributes must clear the previous material when its branch stops matching.
    Ok(if paints {
        let attribute =
            crate::control_emission::choose(blur, "data-exact-blur", "data-exact-material");
        super::script_attribute(attribute, &name)
    } else {
        "...{}".into()
    })
}

/// A route template brings the material rules that the opening document may lack.
pub(crate) fn install_materials(plan: &Plan) -> String {
    let rules: String = plan.facts.materials.take().into_iter().collect();
    crate::control_emission::optional(!rules.is_empty(), || {
        format!(
            "document.head.append(Object.assign(document.createElement('style'),{{textContent:{}}}));",
            crate::resource::quote(&rules)
        )
    })
}

/// A pressable drops its browser look. Its own property keeps an outer material's tint out.
pub(crate) fn pressable_reset(plan: &Plan, site: usize) -> String {
    use crate::projection::{props, RESET};
    let id = exact_kernel_style::PropId::BackgroundMaterial;
    let unpainted = props::binding(plan, site, id).is_none_or(|row| {
        let fixed = crate::bindings::fixed_value(plan, row.expr);
        fixed.is_some_and(|name| name.as_str() == Some("none"))
            || props::literal(plan, site, id).as_deref() == Some("none")
    });
    if unpainted {
        return RESET.into();
    }
    let tint = "--exact-tint:initial;background:var(--exact-tint,none)";
    RESET.replacen("background:none", tint, 1)
}
