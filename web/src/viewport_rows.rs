//! Document viewport declarations and their shape projections.

use super::topology::Field;
use super::{
    keyed, platform, platforms, topology, value, viewport_placeholder, viewport_size, Checked,
    Plan, VIEWPORT_PLACEHOLDER_REFUSAL,
};
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::projection::props::idref;
use crate::routes::select_template;
use exact_plan::TypeKind;
use exact_plan_analysis::{viewport::NOT_IN_A_BROWSER, viewport_reads::Reads};

pub(crate) fn viewport_field(name: &str) -> bool {
    viewport_size(name).is_some()
        || name == "pointer"
        || constant_field(name)
        || Field::named(name).is_some()
}

pub(crate) fn viewport_admit(
    plan: &Plan,
    fragment: bool,
) -> Result<(), (exact_plan::StrId, String)> {
    for row in plan.resources.iter().filter(|r| platform(plan, r)) {
        if plan.str(plan.type_(row.ty).name) == exact_plan::Plan::SPLIT_READ {
            if fragment {
                return Err((
                    row.name,
                    "A fragment has no split outlet. Publish a document or use --embed to read splitCollapsed.".into(),
                ));
            }
            continue;
        }
        if plan.str(row.source) == exact_plan::FRAMES {
            continue;
        }
        if matches!(plan.str(row.source), "exactGeometry" | "exactNativeChain") {
            geometry_platform(plan, row).map_err(|why| (row.name, why))?;
            continue;
        }
        if plan.str(row.source) == exact_plan_analysis::page::SOURCE {
            page_platform(plan, row).map_err(|why| (row.name, why))?;
            continue;
        }
        if fragment && plan.str(row.source) == crate::wall_time::SOURCE {
            return Err((
                row.name,
                "Publish a standalone document to read exactTime() in the browser.".into(),
            ));
        }
        if fragment {
            return Err((row.name, "an embedded mount does not measure itself yet; publish a standalone document to read viewport width and height".into()));
        }
        if plan.str(row.source) == crate::wall_time::SOURCE {
            crate::wall_time::admit(plan, row).map_err(|why| (row.name, why))?;
            continue;
        }
        if viewport_placeholder(row) {
            return Err((row.name, VIEWPORT_PLACEHOLDER_REFUSAL.into()));
        }
        for field in plan.type_(row.ty).fields.iter() {
            let field = plan.field(field);
            let name = plan.str(field.name);
            let ty = plan.type_(field.ty);
            let (kind, expected) = match Field::named(name) {
                Some(Field::ReducedMotion | Field::ReducedTransparency | Field::Fullscreen) => {
                    (TypeKind::Bool, "bool")
                }
                Some(
                    Field::ColorScheme
                    | Field::Contrast
                    | Field::DisplayMode
                    | Field::OrientationType,
                ) => (TypeKind::String, "string"),
                Some(Field::KeyboardHeight | Field::SafeArea(..) | Field::OrientationAngle) => {
                    (TypeKind::Number, "number")
                }
                Some(Field::PixelRatio) => {
                    if ty.kind == TypeKind::Option
                        && ty
                            .elem
                            .is_some_and(|id| plan.type_(id).kind == TypeKind::Number)
                    {
                        continue;
                    }
                    (TypeKind::Number, "number or number?")
                }
                Some(Field::Hover | Field::AnyHover) => (TypeKind::String, "string"),
                Some(Field::AnyPointer) => {
                    let elem = ty.elem.filter(|_| ty.kind == TypeKind::List);
                    if elem.is_some_and(|id| plan.type_(id).kind == TypeKind::String) {
                        continue;
                    }
                    return Err((row.name, "declare viewport.anyPointer as string[]".into()));
                }
                Some(Field::Segments | Field::Visual) => {
                    number_order(plan, field.ty, name).map_err(|why| (row.name, why))?;
                    continue;
                }
                None if name == "screenReader" => (TypeKind::String, "string"),
                None if NOT_IN_A_BROWSER.contains(&name) => (TypeKind::Bool, "bool"),
                None if !viewport_field(name) => {
                    return Err((
                        row.name,
                        format!(
                            "viewport.{name} is not provided on the web yet; use width, height or pointer, or remove this field until its web slice is provided"
                        ),
                    ));
                }
                _ => continue,
            };
            if ty.kind != kind {
                return Err((row.name, format!("declare viewport.{name} as {expected}")));
            }
        }
    }
    Ok(())
}

// The data bake may stamp host answers as initial values and store readers.
// Publish the platform declarations the compiler supplied, then settle them
// on the document's own runner before painting and on its carrier at activation.
pub(crate) fn preserve_viewport_rows<T, E>(
    plan: &mut exact_plan::Plan,
    specialize: impl FnOnce(&mut exact_plan::Plan) -> Result<T, E>,
) -> Result<T, E> {
    let declarations: std::collections::BTreeMap<_, _> = plan
        .resources
        .iter()
        .filter(|row| platform(plan, row))
        .map(|row| (row.name, (row.initial, row.initial_args, row.reader)))
        .collect();
    let result = specialize(plan)?;
    if declarations.is_empty() {
        return Ok(result);
    }
    for row in &mut plan.resources {
        if let Some(&(initial, args, reader)) = declarations.get(&row.name) {
            (row.initial, row.initial_args, row.reader) = (initial, args, reader);
        }
    }
    Ok(result)
}

fn shared_viewport(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .filter(|row| platform(plan, row))
        .nth(1)
        .is_some()
}

fn projected_viewport(plan: &Plan, reads: &Reads, gated: bool) -> bool {
    shared_viewport(plan)
        || !crate::wall_time::reads(plan).is_empty()
        || !topology::Watches::new(reads).is_empty()
        || gated
}

/// A sample's numbers in the order of the declared record's fields, for `segments`, a list of
/// such records, and `visualViewport`, one record.
fn number_order(plan: &Plan, ty: exact_plan::TypesId, name: &str) -> Checked<Vec<usize>> {
    let (sampled, what) = if name == "segments" {
        (&topology::FRAME[..], "a list of records")
    } else {
        (&topology::VISUAL[..], "a record")
    };
    let (last, rest) = sampled.split_last().unwrap();
    let remedy = format!(
        "Declare viewport.{name} as {what} with at least one number field named {} or {last}.",
        rest.join(", ")
    );
    let mut record = plan.type_(ty);
    if name == "segments" {
        let elem = record.elem.filter(|_| record.kind == TypeKind::List);
        record = plan.type_(elem.ok_or_else(|| remedy.clone())?);
    }
    if record.kind != TypeKind::Record || record.fields.is_empty() {
        return Err(remedy);
    }
    record
        .fields
        .iter()
        .map(|id| {
            let field = plan.field(id);
            let key = plan.str(field.name);
            sampled
                .iter()
                .position(|&name| name == key)
                .filter(|_| plan.type_(field.ty).kind == TypeKind::Number)
                .ok_or_else(|| format!("Invalid viewport.{name} field `{key}`. {remedy}"))
        })
        .collect()
}

fn constant_field(name: &str) -> bool {
    name == "screenReader" || NOT_IN_A_BROWSER.contains(&name)
}

fn sampled_fields(reads: &Reads) -> impl Iterator<Item = &'static str> + '_ {
    exact_plan_analysis::viewport::FIELDS
        .iter()
        .copied()
        .filter(|name| !constant_field(name) && reads.reads(name))
}

fn viewport_sample(name: &str) -> Option<String> {
    if let Some(field) = Field::named(name) {
        Some(field.read())
    } else if name == "pointer" {
        Some("platformPointerValue()".into())
    } else {
        viewport_size(name).map(str::to_owned)
    }
}

fn declaration_reads<'a>(plan: &'a Plan, row: &exact_plan::ResourcesRow) -> Option<&'a Reads> {
    if plan.type_(row.ty).fields.is_empty() {
        return None;
    }
    let index = plan.resources.iter().position(|r| r.name == row.name)?;
    plan.viewport_reads_by_resource()
        .get(&exact_plan::ResourcesId(index as u32))
}

fn page_platform(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    let shape = plan.type_(row.ty);
    if shape.kind != TypeKind::Record
        || !row.args.is_empty()
        || !row.each.is_empty()
        || row.keep
        || row.reader
        || row.initial.len != 0
        || viewport_placeholder(row)
        || !row.gate.is_empty()
    {
        return Err("Use an unconditional exactPage() resource with a record shape on web.".into());
    }
    let mut read = vec![];
    let mut defaults = vec![];
    let mut valid = format!("Array.isArray(v)&&v.length==={}", shape.fields.len);
    for (i, id) in shape.fields.iter().enumerate() {
        let field = plan.field(id);
        let name = plan.str(field.name);
        let (sample, default) = match (name, plan.type_(field.ty).kind) {
            (exact_plan::page::KEYBOARD, TypeKind::String) => (crate::shortcuts::KEYBOARD, "''"),
            ("platform", TypeKind::String) => ("'web'", "'web'"),
            ("visibilityState", TypeKind::String) => ("document.visibilityState", "'visible'"),
            ("navigationType", TypeKind::String) => (
                "performance.getEntriesByType?.('navigation')[0]?.type??'navigate'",
                "''",
            ),
            ("screenCaptured", TypeKind::Bool) => ("false", "false"),
            ("pictureInPictureEnabled", TypeKind::Bool) => {
                ("document.pictureInPictureEnabled===true", "false")
            }
            ("canShare", TypeKind::Bool) => ("typeof navigator.share==='function'", "false"),
            // `canShare` answers for the given data, so ask about a file of a common type.
            ("canShareFiles", TypeKind::Bool) => (
                "navigator.canShare?.({files:[new File([],'a.txt',{type:'text/plain'})]})===true",
                "false",
            ),
            ("canSharePictures", TypeKind::Bool) => ("false", "false"),
            ("hasFocus", TypeKind::Bool) => ("document.hasFocus()", "true"),
            ("onLine", TypeKind::Bool) => ("navigator.onLine", "true"),
            ("name", TypeKind::String) => ("window.name", "''"),
            _ => return Err(format!("The web does not answer exactPage().{name}. It answers platform, visibilityState, navigationType, screenCaptured, pictureInPictureEnabled, canShare, canShareFiles, canSharePictures, hasFocus, onLine and name.")),
        };
        read.push(sample);
        defaults.push(default);
        if name == "platform" {
            valid.push_str(&format!("&&v[{i}]==='web'"));
        } else {
            valid.push_str(&format!("&&typeof v[{i}]===typeof {default}"));
        }
    }
    let mut initial = format!("[{}]", defaults.join(","));
    if let Some((baked, _)) = plan.facts.viewport_bake.get(&row.name.0) {
        if plan
            .facts
            .adoption
            .get()
            .is_some_and(|a| a.structural || a.initialize)
        {
            initial = value(baked)?;
        }
    }
    Ok(format!("{{platform:{{read:()=>[{}],key:JSON.stringify,valid:v=>{valid}}},value:{initial},enabled:true,pending:false,failed:false,failure:null,active:null,gate:()=>true}}",read.join(",")))
}

fn gate(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    match row.gate.iter().next() {
        Some(gate) => crate::resource::expr(plan, plan.arg(gate).expr),
        None => Ok("true".into()),
    }
}

// A document has no native view hierarchy. Preserve absent readings and
// the declared field order without issuing requests or measuring the DOM.
fn geometry_platform(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    if plan.str(row.source) == "exactGeometry"
        && plan.type_(row.ty).fields.iter().any(|id| {
            let field = plan.field(id);
            plan.str(field.name) == "scroll"
                && plan
                    .type_(field.ty)
                    .elem
                    .is_some_and(|ty| plan.field_index(ty, "phase").is_some())
        })
    {
        return Err(
            "Only iOS reports `scroll.phase`. Remove `phase` from this geometry shape on the web."
                .into(),
        );
    }
    if exact_core_plan::geometry_tab_presentation(plan, row) {
        return Err("Only UIKit and AppKit report `tabBarPlacement` and `isTabBarShowingSections`. Omit these fields and always show the page shortcuts.".into());
    }
    if exact_core_plan::geometry_tab_accessory(plan, row) {
        return Err("Only UIKit reports tabAccessoryEnvironment. Omit this field and use an accessory layout that fits both placements.".into());
    }
    if exact_core_plan::geometry_size_classes(plan, row) {
        return Err("Only iOS reports horizontalSizeClass and verticalSizeClass. Omit these fields on the web or use a CSS container query for a size breakpoint.".into());
    }
    let absent = exact_core_plan::unmounted_geometry(plan, row).ok_or_else(|| {
        format!("`resources.geometry-fields`: use a literal target and only fields that `{}` answers. A reading that can be absent is optional.", plan.str(row.source))
    })?;
    let sample = value(&absent)?;
    if let Some((list, threshold, kind)) = exact_core_plan::visible_rows(plan, row) {
        let at = plan.type_(row.ty).fields.iter();
        let at = at.map(|id| plan.str(plan.field(id).name));
        let at = at.into_iter().position(|name| name == "scroll").unwrap();
        let mut watch = format!("{},{threshold},'{kind}'", super::quote(list));
        if plan.facts.development {
            let mismatch = exact_core_plan::visible_keys_mismatch(list, kind);
            watch.push_str(&format!(",{}", super::quote(&mismatch)));
        }
        let gate = gate(plan, row)?;
        return Ok(format!("((missing,rows)=>({{platform:{{read:()=>missing.map((x,i)=>i==={at}?rows.keys&&[rows.keys]:x),key:JSON.stringify,valid:v=>Array.isArray(v)&&v.length===missing.length&&(v[{at}]===null||Array.isArray(v[{at}][0]))}},value:missing,enabled:true,pending:false,failed:false,failure:null,active:null,gate:()=>{gate}}}))({sample},visibleRows({watch}))"));
    }
    Ok(constant_platform(&sample, true, &gate(plan, row)?))
}

fn constant_platform(sample: &str, enabled: bool, gate: &str) -> String {
    format!("(missing=>({{platform:{{read:()=>missing,key:()=>0,valid:v=>Array.isArray(v)&&v.length===missing.length&&missing.every((x,i)=>v[i]===x)}},value:missing,enabled:{enabled},pending:false,failed:false,failure:null,active:null,gate:()=>{gate}}}))({sample})")
}

pub(crate) fn platform_row(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    if plan.str(row.source) == exact_plan::FRAMES {
        let fields = vec![0; plan.type_(row.ty).fields.len as usize];
        let baked = plan.facts.viewport_bake.get(&row.name.0);
        let enabled = baked.is_none_or(|(_, enabled)| *enabled);
        let gate = gate(plan, row)?;
        return Ok(constant_platform(&format!("{fields:?}"), enabled, &gate));
    }
    if let Some(route) = crate::routes::split::read_route(plan, row) {
        let name = super::quote(plan.str(plan.routes[route.0 as usize].name));
        let (baked, _) = plan
            .facts
            .viewport_bake
            .get(&row.name.0)
            .ok_or("splitCollapsed needs an initial layout")?;
        let initial = value(baked)?;
        return Ok(format!("{{platform:{{split:true,read:()=>[!routeSplitOpen(routeSplits[{name}])],key:v=>v[0],valid:v=>Array.isArray(v)&&v.length===1&&typeof v[0]==='boolean'}},value:{initial},enabled:true,pending:false,failed:false,failure:null,active:null,gate:()=>true}}"));
    }
    if matches!(plan.str(row.source), "exactGeometry" | "exactNativeChain") {
        return geometry_platform(plan, row);
    }
    if plan.str(row.source) == exact_plan_analysis::page::SOURCE {
        return page_platform(plan, row);
    }
    if plan.str(row.source) == crate::wall_time::SOURCE {
        return crate::wall_time::row(plan, row, sampled_fields(plan.viewport_reads()).count());
    }
    for (invalid, message) in [
        (!row.args.is_empty(), "exactViewport takes no arguments. Call exactViewport() without arguments"),
        (row.keep, "exactViewport cannot use keep. Remove keep to read the current document"),
        (row.reader, "exactViewport cannot use a store reader. Declare a resource answered by exactViewport()"),
        (row.initial.len != 0, "exactViewport cannot use an initial value. Remove it to let the document answer"),
        (viewport_placeholder(row), VIEWPORT_PLACEHOLDER_REFUSAL),
        (!row.each.is_empty(), "exactViewport cannot be a request family. Declare it inside the component mounted by the keyed view"),
    ] {
        if invalid {
            return Err(message.into());
        }
    }
    if plan.type_(row.ty).kind != TypeKind::Record {
        return Err("exactViewport answers a record; declare a shape with the fields read".into());
    }
    let mut values = Vec::new();
    let mut names = Vec::new();
    let shared = shared_viewport(plan);
    let all = plan.viewport_reads();
    let projected = projected_viewport(plan, all, !shared && gated_viewport(plan));
    let empty = Reads::default();
    let reads = if shared {
        declaration_reads(plan, row).unwrap_or(&empty)
    } else {
        all
    };
    let baked = exact_plan_analysis::viewport::Viewport::default();
    let declared = |name: &str| {
        let mut fields = plan.type_(row.ty).fields.iter().map(|id| plan.field(id));
        fields.find(|field| plan.str(field.name) == name)
    };
    let order = |name: &str| {
        declared(name).map_or(Ok(Vec::new()), |field| number_order(plan, field.ty, name))
    };
    let (segments, visual) = (order("segments")?, order("visualViewport")?);
    let optional_density = plan
        .type_(row.ty)
        .fields
        .iter()
        .map(|id| plan.field(id))
        .any(|field| {
            plan.str(field.name) == "devicePixelRatio"
                && plan.type_(field.ty).kind == TypeKind::Option
        });
    let default = |name: &str| match name {
        _ if NOT_IN_A_BROWSER.contains(&name) => Ok("false".to_owned()),
        "segments" => Ok("[]".to_owned()),
        _ if matches!(Field::named(name), Some(Field::SafeArea(..))) => Ok("0".to_owned()),
        "devicePixelRatio" if !optional_density => Ok("1".to_owned()),
        _ => {
            let field = declared(name).expect("declared viewport field");
            let fact = baked.declared(plan, &field);
            value(&fact.expect("admitted viewport fact"))
        }
    };
    for f in plan.type_(row.ty).fields.iter() {
        let field = plan.field(f);
        let name = plan.str(field.name);
        names.push(name);
        if constant_field(name) {
            values.push(default(name)?);
            continue;
        }
        let sample = viewport_sample(name).ok_or_else(|| {
            format!("viewport.{name} is not provided on the web yet; use width, height or pointer")
        })?;
        let mut read = if projected && reads.reads(name) {
            let index = sampled_fields(all)
                .position(|field| field == name)
                .expect("selected viewport fact");
            let mut fact = format!("facts[{index}]");
            if name == "visualViewport" {
                let fields = crate::resource::comma(visual.iter().map(|at| format!("s[{at}]")));
                fact = format!("(s=>[{fields}])({fact})");
            }
            format!("facts?{fact}:{}", default(name)?)
        } else if !reads.reads(name) {
            default(name)?
        } else {
            sample
        };
        if name == "segments" && reads.reads(name) {
            let fields = crate::resource::comma(segments.iter().map(|at| format!("s[{at}]")));
            read = format!("({read}).map(s=>[{fields}])");
        }
        values.push(read);
    }
    let mut keys = Vec::new();
    for (index, name) in names.iter().enumerate().filter(|(_, n)| reads.reads(n)) {
        let input = format!("v[{index}]");
        if Field::named(name).is_some() {
            if let Some(comparisons) = reads.comparisons_for(name) {
                for comparison in comparisons {
                    keys.push(topology::viewport_comparison(
                        comparison.op,
                        &comparison.constant,
                        &input,
                    )?);
                }
            } else {
                keys.push(input);
            }
        } else if let Some(media) = reads.media_for(name) {
            for m in media {
                keys.push(topology::viewport_comparison(m.op, &m.constant, &input)?);
            }
        } else {
            keys.push(input);
        }
    }
    let gate = gate(plan, row)?;
    let body = values.join(",");
    let key = keys.join(",");
    let key = if plan.facts.development {
        format!("($work.viewportKeys=($work.viewportKeys||0)+1,JSON.stringify([{key}]))")
    } else {
        format!("JSON.stringify([{key}])")
    };
    let (initial, enabled) =
        if let Some((baked, enabled)) = plan.facts.viewport_bake.get(&row.name.0) {
            (value(baked)?, *enabled)
        } else {
            let values = names
                .iter()
                .map(|name| default(name))
                .collect::<Checked<Vec<_>>>()?;
            (format!("[{}]", values.join(",")), true)
        };
    let mut valid = "Number.isInteger(n)&&n>=0".to_owned();
    let mut args = "n";
    for (i, name) in names.iter().enumerate() {
        let check = match *name {
            "pointer" => "n==='fine'||n==='coarse'||n==='none'".to_owned(),
            "screenReader" => "n==='unknown'".to_owned(),
            _ if NOT_IN_A_BROWSER.contains(name) => "n===false".to_owned(),
            "devicePixelRatio" if optional_density => {
                "n===null||(Number.isFinite(n)&&n>0)".to_owned()
            }
            _ => match Field::named(name) {
                Some(field) => {
                    let order = if *name == "visualViewport" {
                        &visual
                    } else {
                        &segments
                    };
                    field.valid("n", order.iter().copied())
                }
                None => continue,
            },
        };
        valid = format!("i==={i}?{check}:{valid}");
        args = "(n,i)";
    }
    let value_valid = format!("v.every({args}=>{valid})");
    let validation = format!(
        "Array.isArray(v)&&v.length==={}&&{value_valid}",
        names.len()
    );
    let inputs = choose(projected, "(facts=platformFacts)", "()");
    Ok(format!(
        "{{platform:{{read:{inputs}=>[{body}],key:v=>{key},valid:v=>{validation}}},value:{initial},enabled:{enabled},pending:false,failed:false,failure:null,active:null,gate:()=>{gate}}}"
    ))
}

/// Resize can queue a frame before the outgoing panes report their scrolls.
/// Requeue the same callback so a pending pageshow still refreshes the viewport.
pub(crate) fn order_scroll(plan: &Plan, runtime: &mut String) -> Checked<bool> {
    if sampled_fields(plan.viewport_reads()).next().is_none() {
        return Ok(false);
    }
    runtime.after("platformFrame=requestAnimationFrame(", "viewportUpdate=")?;
    runtime.push_str("let viewportUpdate;function viewportAfterScroll(){if(platformFrame!==null){cancelAnimationFrame(platformFrame);platformFrame=requestAnimationFrame(viewportUpdate)}}");
    Ok(true)
}

pub(super) fn platform_wire(plan: &Plan, mut runtime: String) -> Checked<String> {
    if !platforms(plan) {
        return Ok(runtime);
    }
    let read_fields = plan.viewport_reads();
    let topology = topology::Watches::new(read_fields);
    let gated = gated_viewport(plan);
    let split = plan.reads_split();
    let projected = projected_viewport(plan, read_fields, gated);
    let transactional_sample = projected && gated;
    runtime.patch(
        "resources:resources.map(r=>({...r}))",
        "resources:resources.map(r=>({...r,...(r.platform?{platform:{...r.platform}}:{})}))",
    )?;
    runtime.before(
        "if(hidden)return 'OwnerGone';if(entry.status!==",
        "if(entry.platform)return platformDeliver(entry,reply);",
    )?;
    runtime.after("function gates(){", "platformReplay();")?;
    if keyed(plan) {
        runtime.after("do{changed=false;", "for(const i of platformRows){const row=resources[i],before=row.enabled;platformGate(row,forced.has(i));if(row.enabled!==before)changed=true;}",
        )?;
    }
    let adoption = plan
        .facts
        .adoption
        .get()
        .filter(|a| a.initialize || a.window || a.projects(plan));
    let route_blur = plan.facts.route_blur.get();
    let awaits = adoption.is_some() && !route_blur;
    if awaits {
        runtime.push_str("let awaitingSample=true;");
        runtime.after("commitView();", "awaitingSample=false;")?;
    }
    // A refused document shows nothing until the view that the guard names has arrived.
    let guarded = !plan.route_guards.is_empty();
    if guarded {
        runtime.after("commitView();", "r._refused=false;")?;
    }
    let drawable = pick(guarded, "if(!r._refused||!error.regionPending)");
    if transactional_sample {
        runtime.after(
            "const saved=snapshot();",
            "const savedProjection=platformNeedsProjection;",
        )?;
        runtime.after("commitView();", "platformTurnFacts=undefined;")?;
        runtime.before(
            "putBack(saved);forced.clear();",
            "platformTurnFacts=undefined;platformNeedsProjection=savedProjection;",
        )?;
        runtime.push_str(
            "let platformNeedsProjection=false,platformSampling=false,platformTurnFacts;\n",
        );
    }
    let pointer = crate::viewport_pointer::subscriber(plan, read_fields);
    let resize =
        read_fields.reads("width") || read_fields.reads("height") || read_fields.reads("segments");
    let scalar_resize = resize && !projected && !gated;
    runtime.push_str(&platform_helpers(
        PLATFORM_RUNTIME,
        plan.facts.development,
        projected,
        gated,
        scalar_resize,
    )?);
    if split && crate::routes::tab_contexts(plan) {
        // Both route and resource turns replay the platform before evaluating the view.
        runtime.after(
            "function platformReplay(){",
            "if(published&&published.tab!==nav.tab){routeSplitStart();for(const i of platformRows)if(resources[i].platform.split)platformGate(resources[i],true);}",
        )?;
    }
    if plan.facts.test_hooks {
        runtime.after(
            "platformAttempted.set(i,resources[i].platform.key(value));}",
            "if(globalThis.__exactTest?.staging)return 'Accepted';",
        )?;
    }
    runtime.push_str("function platformFirst(){platformSample(true);}\n");
    let wall = crate::wall_time::reads(plan);
    let page = plan.resources.iter().any(|row| {
        plan.str(row.source) == exact_plan_analysis::page::SOURCE
            && plan.type_(row.ty).fields.iter().any(|id| {
                matches!(
                    plan.str(plan.field(id).name),
                    "hasFocus" | "visibilityState" | "onLine"
                )
            })
    });
    let lists = plan.resources.iter();
    let lists = lists.filter_map(|row| Some(exact_core_plan::visible_rows(plan, row)?.0));
    let lists = Vec::from_iter(lists);
    let rows = !lists.is_empty();
    if rows {
        let item = include_str!("list-window-item.js");
        let watch = include_str!("list-window-intersection.js").replace("/*item*/", item);
        let development = plan.facts.development;
        let watch = select_template(&watch, "development", development);
        let mut ids = (0..plan.nodes.len()).filter_map(|site| idref::repeated_id(plan, site));
        let repeated = ids.any(|id| lists.contains(&id.as_str()));
        runtime.push_str(&select_template(&watch, "repeated", repeated));
    }
    if projected {
        runtime.push_str("let platformFacts;\n");
        let mut values = sampled_fields(read_fields)
            .filter_map(viewport_sample)
            .collect::<Vec<_>>();
        if !wall.is_empty() {
            runtime.push_str(&crate::wall_time::sample(plan));
            values.push("...wallFacts()".into());
        }
        if rows {
            values.push("visibleRows.turn||0".into());
        }
        if page {
            values.push("document.hasFocus(),document.visibilityState,navigator.onLine".into());
        }
        if split {
            values.push("routeSplitWidth(),routeSplitFold()".into());
        }
        let values = values.join(",");
        use std::fmt::Write;
        writeln!(runtime, "function platformMeasure(){{return [{values}];}}").unwrap();
    }
    if projected || scalar_resize {
        crate::expr::Helper::Equal.require(plan);
    }
    runtime.push_str(PLATFORM_SAMPLE_START);
    runtime.push_if(split, "if(first)routeSplitStart();");
    if projected {
        runtime.push_if(plan.facts.development, PLATFORM_SAMPLE_COUNT);
        runtime.push_str("const facts=platformMeasure();if(!first&&equal(facts,platformFacts)");
        runtime.push_if(gated, "&&!platformNeedsProjection");
        runtime.push_str(")return;platformFacts=facts;");
        runtime.push_if(gated, "platformNeedsProjection=false;");
    }
    runtime.push_str(choose(
        scalar_resize,
        PLATFORM_SAMPLE_SINGLE,
        PLATFORM_SAMPLE_ROWS,
    ));
    // A shared carrier publishes a new value only when that row's key changes.
    // Replaying equal comparisons would dirty the row on a sibling's turn.
    runtime.push_if(!projected && !gated, "platformLatest.set(index,value);");
    runtime.push_str("if(first||row.platform.key(value)!==");
    if gated {
        runtime.push_str("(row.platform.gateFrom===platformLatest.get(index)?row.platform.gateKey:platformAttempted.get(index))");
    } else {
        runtime.push_str("platformAttempted.get(index)");
    }
    runtime.push_str(")values.push([index,value]);}if(first||values.length)");
    runtime.push_if(transactional_sample, "{platformSampling=true;try{");
    // A platform turn already positions the split when it commits the view.
    runtime.push_if(split, "return ");
    runtime.push_str(
        "complete(platformCapability,{first,kind:'Platform',sequence:++platformSequence,values});",
    );
    runtime.push_if(transactional_sample, "}finally{platformSampling=false;}}");
    runtime.push_str("}\n");
    if topology.is_empty() {
        runtime.push_str(PLATFORM_CHANGED);
    } else {
        // On restore the browser can update its facts after the pageshow task.
        runtime.push_str("function platformChanged(restore){if(!r.isConnected)platformRetire();if(hidden)return;if(restore===true&&platformFrame!==null){cancelAnimationFrame(platformFrame);platformFrame=null;}if(platformFrame===null)platformFrame=requestAnimationFrame(()=>{if(restore===true&&r.isConnected){");
        topology.refresh(&mut runtime);
        runtime.push_str("}platformSample();});}\n");
    }
    runtime.push_str("r._viewportReveal?.();");
    runtime.push_if(resize, "addEventListener('resize',platformChanged);");
    if let Some(pointer) = &pointer {
        runtime.push_str(pointer);
    }
    topology.install(&mut runtime, "platformTopologyChanged");
    runtime.push_if(
        !topology.is_empty(),
        "function platformTopologyChanged(){platformChanged();}",
    );
    let wall_events = crate::wall_time::events(plan);
    if let Some(events) = &wall_events {
        runtime.push_str(events);
    }
    if page {
        // A hidden document may stop delivering animation frames.
        runtime.push_str("const pageEvents=['focus','blur','visibilitychange','online','offline'],pageChanged=()=>platformSample();for(const e of pageEvents)(e==='visibilitychange'?document:window).addEventListener(e,pageChanged);");
    }
    runtime.push_str(PLATFORM_RETIRE);
    runtime.push_if(split, "routeSplitCleanup();");
    runtime.push_if(page, "for(const e of pageEvents)(e==='visibilitychange'?document:window).removeEventListener(e,pageChanged);");
    runtime.push_if(rows, "for(const rows of visibleRows.all)rows.stop();");
    runtime.push_if(wall_events.is_some(), "wallStop();");
    runtime.push_if(plan.facts.development, "hostRetireStyles?.();");
    runtime.push_if(resize, "removeEventListener('resize',platformChanged);");
    runtime.push_if(
        pointer.is_some(),
        "for(const [,list]of platformPointer)list.removeEventListener('change',platformChanged);",
    );
    topology.close(&mut runtime, "platformTopologyChanged");
    runtime.push_str(PLATFORM_REMOVE);
    runtime.push_if(
        !super::read_only(plan),
        "if(wake!==null)clearTimeout(wake);wake=null;",
    );
    runtime.push_str(if plan.facts.development {
        "for(const entry of book.values())if(entry.status==='Pending'){entry.status='OwnerGone';entry.controller.abort();}}"
    } else {
        "for(const entry of book.values())if(entry.status==='Pending'){book.delete(entry.capability);entry.controller.abort();}}"
    });
    runtime.push_str(PLATFORM_LIFETIME);
    runtime.push_if(!topology.is_empty(), "true");
    runtime.push_str(PLATFORM_LIFETIME_END);
    // Install handlers on a refused first paint without committing its
    // component scopes or initializing locals in the restored snapshot.
    let first = match adoption {
        Some(inputs) if inputs.restore_window => {
            runtime.push_str("let restoringWindow=false;");
            "restoringWindow=true;try{prepared=publishedView(patch);}finally{restoringWindow=false;}"
        }
        Some(_) => "patch(r,prepared=publishedView());",
        // `before_scenes` inserts statements before the assignment. Without a semicolon at its
        // end, the patch is not the one that later steps look for to add the page's commit work.
        None => "prepared=view();patch(r,prepared)",
    };
    // Rebuilding a committed view here would retire the mounted owners before the blur rollback
    // restores its rows. A refused first paint has no rows yet.
    if route_blur {
        runtime.patch(
            "putBack(saved);forced.clear();",
            &format!("putBack(saved);if(!saved.rows){drawable}{{{first}}}forced.clear();"),
        )?;
        return Ok(runtime);
    }
    let routed = crate::routes::activated(plan, plan.facts.development)
        && !crate::control::admission::outside(plan);
    // Repaint the rolled-back view without publishing its route a second time.
    let repaint = if routed {
        "publishing++;try{commitView()}finally{publishing--;}"
    } else {
        "commitView();"
    };
    let mut rollback = format!("prepared=view();{repaint}");
    if awaits {
        rollback = format!("if(awaitingSample){{{first}}}else{{{rollback}}}");
    }
    if guarded {
        rollback = format!("{drawable}{{{rollback}}}");
    }
    runtime.patch(
        "putBack(saved);forced.clear();",
        &format!("putBack(saved);{rollback}forced.clear();"),
    )?;
    Ok(runtime)
}
const PLATFORM_SAMPLE_COUNT: &str = "$work.viewportSamples=($work.viewportSamples||0)+1;";

fn gated_viewport(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|row| platform(plan, row) && !row.gate.is_empty())
        || plan
            .mutation_refreshes
            .iter()
            .any(|refresh| platform(plan, &plan.resources[refresh.resource.0 as usize]))
        || viewport_refresh_action(plan)
        || plan.reads_split() && crate::routes::tab_contexts(plan)
}

fn viewport_refresh_action(plan: &Plan) -> bool {
    let actions = plan
        .handlers
        .iter()
        .map(|h| h.action)
        .chain(plan.timers.iter().map(|timer| timer.action))
        .chain(plan.eventless_actions());
    actions.into_iter().any(|id| {
        exact_plan::bytecode::instructions(plan.code(plan.action(id).body))
            .flatten()
            .any(|i| {
                i.op == exact_plan::Opcode::Refresh
                    && platform(plan, &plan.resources[i.args[0] as usize])
            })
    })
}

fn platform_helpers(
    source: &str,
    development: bool,
    projected: bool,
    gated: bool,
    scalar_resize: bool,
) -> Checked<String> {
    let (facts, read, dirty) = if projected && gated {
        (
            "platformTurnFacts=platformSampling?platformFacts:undefined;",
            "const facts=platformTurnFacts??=platformMeasure(),value=row.platform.read(facts);",
            "platformNeedsProjection||=!equal(facts,platformFacts);",
        )
    } else {
        ("", "const value=platformRead(row);", "")
    };
    let (replay, gate) = if gated {
        (
            "const latest=platformLatest.get(i);if(row.platform.gateFrom!==latest){row.platform.observed=latest;delete row.platform.gateFrom;delete row.platform.gateKey;}",
            "row.platform.gateFrom=platformLatest.get(resources.indexOf(row));row.platform.gateKey=row.platform.key(value);",
        )
    } else {
        (
            "row.platform.observed=platformLatest.get(i);",
            "platformLatest.set(resources.indexOf(row),value);",
        )
    };
    let (indices, invalid) = if scalar_resize {
        ("", "v[0]!==platformRows[0]")
    } else {
        (
            ",platformIndices=new Set(platformRows)",
            "!platformIndices.has(v[0])",
        )
    };
    crate::bindings::hooks(
        source,
        &[
            (
                "/*platform.sample*/",
                pick(development && !projected, PLATFORM_SAMPLE_COUNT),
            ),
            ("/*platform.turn-facts*/", facts),
            ("/*platform.gate-read*/", read),
            ("/*platform.gate-dirty*/", dirty),
            (
                "/*platform.capability*/",
                pick(development, "capabilities.push(platformCapability);"),
            ),
            ("/*platform.indices*/", indices),
            ("/*platform.index-invalid*/", invalid),
            ("/*platform.replay*/", replay),
            ("/*platform.gate*/", gate),
        ],
    )
}
// The latest validated platform observation survives a refused publication.
// Ordinary turns settle it; repeated resize pixels retry only a changed class.
// W10: E event frames sample the document at most E times. Only K changed
// classes deliver, at most K turns. A changed fact read by C mounted bindings
// causes at most C evaluations and C writes.
// Binding and region inputs exclude every unrelated binding from evaluation.
// A gate stages its value and key in the row's transaction snapshot. A later
// delivery supersedes that sample by replacing the row's carrier observation.
const PLATFORM_RUNTIME: &str = r#"

let platformFrame=null,platformSequence=0;

function platformRead(row){/*platform.sample*/return row.platform.read();}
function platformReplay(){/*platform.turn-facts*/for(const i of platformRows){const row=resources[i];/*platform.replay*/row.platform.sequence=platformSequence;if(row.enabled)row.value=row.platform.observed;}}
function platformGate(row,force){const enabled=row.gate();if(enabled&&(!row.enabled||force)){/*platform.gate-read*/if(row.platform.valid(value)){/*platform.gate*//*platform.gate-dirty*/row.platform.observed=value;}}if(enabled)row.value=row.platform.observed;row.enabled=enabled;row.pending=false;row.active=null;}

const platformRows=resources.flatMap((row,index)=>row.platform?index:[])/*platform.indices*/,platformLatest=new Map(),platformAttempted=new Map();
for(const i of platformRows){const row=resources[i];row.platform.observed=row.value;row.platform.sequence=0;platformLatest.set(i,row.value);platformAttempted.set(i,row.platform.key(row.value));}
const platformCapability=Object.freeze({session,generation,owner,ticket:++ticket,kind:'Subscription'}),platformEntry={platform:true,capability:platformCapability,status:'Subscribed',get sequence(){return resources[platformRows[0]].platform.sequence;}};book.set(platformCapability,platformEntry);/*platform.capability*/
function platformDeliver(entry,reply){if(!r.isConnected)platformRetire();if(hidden||entry.status!=='Subscribed')return 'OwnerGone';if(!Number.isSafeInteger(reply.sequence)||reply.sequence<=entry.sequence)return 'StaleSequence';if(!Array.isArray(reply.values)||reply.values.some(v=>!Array.isArray(v)||v.length!==2||/*platform.index-invalid*/))return 'WrongResource';if(reply.values.some(([i,v])=>!resources[i].platform.valid(v)))return 'Shape';if(!reply.values.length&&!reply.first)return 'Accepted';platformSequence=Math.max(platformSequence,reply.sequence);for(const [i,value]of reply.values){platformLatest.set(i,value.slice());platformAttempted.set(i,resources[i].platform.key(value));}return turn(()=>{});}
"#;
const PLATFORM_SAMPLE_START: &str = "function platformSample(first=false){platformFrame=null;if(!r.isConnected)platformRetire();if(hidden)return;";
const PLATFORM_SAMPLE_ROWS: &str = "const values=[];for(const index of platformRows){const row=resources[index];if(!row.enabled&&!first)continue;const value=platformRead(row);if(!row.platform.valid(value))continue;";
const PLATFORM_SAMPLE_SINGLE: &str = "const [index]=platformRows,row=resources[index],value=platformRead(row),values=[];if(!first&&equal(value,platformLatest.get(index)))return;if(row.platform.valid(value)){";
const PLATFORM_CHANGED: &str = "function platformChanged(){if(!r.isConnected)platformRetire();if(!hidden&&platformFrame===null)platformFrame=requestAnimationFrame(()=>platformSample());}\n";
const PLATFORM_RETIRE: &str = "
function platformRetire(){if(platformEntry.status==='OwnerGone')return;hidden=true;platformEntry.status='OwnerGone';if(platformFrame!==null)cancelAnimationFrame(platformFrame);platformFrame=null;";
const PLATFORM_REMOVE: &str = "removeEventListener('pagehide',platformPageHide);removeEventListener('pageshow',platformPageShow);r.removeEventListener('exact-retire',platformRetire);";
const PLATFORM_LIFETIME: &str = r#"
const platformPageHide=event=>{if(!event.persisted)platformRetire();},platformPageShow=event=>{if(event.persisted)platformChanged("#;
const PLATFORM_LIFETIME_END: &str = r#");};
addEventListener('pagehide',platformPageHide);addEventListener('pageshow',platformPageShow);r.addEventListener('exact-retire',platformRetire);
"#;

#[cfg(test)]
#[path = "viewport_rows_tests.rs"]
mod tests;
