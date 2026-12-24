use crate::cx::{LowerCapture, LowerCx, LowerOptions};
use crate::{
    bundled, check_collection_port, lower_with_sites, origin::Origin, termination, theme, warnings,
    CaptureSites, LowerError, Profile, Sites, MAX_REFUSALS,
};
use contract_analyze::Analysis;
use contract_types::Checked;
use exact_plan::{collection::CollectionPlan, Plan};
use std::path::Path;

/// Component compilation tier selected by the caller (`LLP 1243.002` §1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComponentTier {
    /// Full syntactic inlining (behavioral oracle).
    Inline,
    /// Format-6 `COMPONENTS_FORMAT_DIGEST` pure-display compiled-once components
    /// (Slice A1/A2; supported natively by `CoreEngine`, `web/`, and `runner/`).
    #[default]
    Defs,
    /// Format-6 `FRAMES_FORMAT_DIGEST` closed-interface framed components
    /// (Slice B; supported by `CoreEngine` and `web/`, refused by `runner/`).
    Frames,
}

impl ComponentTier {
    /// Whether this tier compiles eligible pure-display components into `component_defs`.
    pub const fn compiles_defs(self) -> bool {
        !matches!(self, Self::Inline)
    }

    /// Whether this tier admits Slice-B `FRAMES_FORMAT_DIGEST` framed component tables.
    pub const fn compiles_frames(self) -> bool {
        matches!(self, Self::Frames)
    }
}

/// Lower a checked file to a plan at an explicit [`ComponentTier`] (`LLP 1243.002` §1).
pub fn lower_at_tier(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    tier: ComponentTier,
) -> Result<Plan, LowerError> {
    check_no_typed_holes(checked.file).map_err(|mut all| all.swap_remove(0))?;
    check_collection_port(checked.file)?;
    lower_for_port_tier(
        checked,
        (asset_root, None),
        CaptureSites::None,
        Profile::Web,
        None,
        None,
        tier,
        LowerOptions::default(),
        None,
    )
    .map(|(plan, _)| plan)
    .map_err(|mut all| all.swap_remove(0))
}

/// Lower a checked file to a plan.
pub fn lower(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<Plan, LowerError> {
    lower_all(checked, analysis, asset_root, false, Profile::Web, None)
        .map(|(plan, _)| plan)
        .map_err(|mut all| all.swap_remove(0))
}

/// Lower with full inline component expansion (the behavioral oracle, LLP 1191 S4a).
pub fn lower_inline(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<Plan, LowerError> {
    lower_all_inline(checked, analysis, asset_root, false, Profile::Web, None)
        .map(|(plan, _)| plan)
        .map_err(|mut all| all.swap_remove(0))
}

fn check_no_typed_holes(file: &contract_syntax::File) -> Result<(), Vec<LowerError>> {
    let holes = file.typed_holes();
    if holes.is_empty() {
        return Ok(());
    }
    Err(holes
        .iter()
        .map(|&span| LowerError {
            id: "lower-typed-hole",
            message: "typed hole `?` cannot be lowered into a plan: replace `?` with a concrete expression before release build (`P13`)".into(),
            span,
        })
        .collect())
}

/// Lower, reporting every independent refusal: each element and each of its
/// attributes is lowered whatever its siblings' fate (at most
/// [`MAX_REFUSALS`]). `capture` selects the source sites to return;
/// `profile` is the surface the plan is for. `warned` collects diagnostics using
/// the same control appearance decisions as the plan.
pub fn lower_all(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port(
        checked,
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        true,
    )
}

/// [`lower_all`] with full inline component expansion for targets not yet reading `component_defs`.
pub fn lower_all_inline(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port(
        checked,
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        false,
    )
}

/// [`lower_all`] with explicit per-compilation options and optional design-server capture
/// (`LLP 1243.003` D1).
#[allow(clippy::too_many_arguments)]
pub fn lower_all_with_options(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    tier: ComponentTier,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port_tier(
        checked,
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        tier,
        options,
        capture_out,
    )
}

/// Lower with the app manifest already read by the publication compiler.
#[allow(clippy::too_many_arguments)]
pub fn lower_admitted(
    checked: &Checked<'_>,
    (root, manifest): (&Path, &serde_json::Value),
    capture: CaptureSites,
    profile: Profile,
    port: bool,
    compile_components: bool,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let tier = if compile_components {
        ComponentTier::Frames
    } else {
        ComponentTier::Inline
    };
    lower_admitted_with_options(
        checked,
        (Some(root), Some(manifest)),
        capture,
        profile,
        port,
        tier,
        warned,
        finalize_account,
        LowerOptions::default(),
        None,
    )
}

/// [`lower_admitted`] with explicit [`ComponentTier`], [`LowerOptions`], and optional
/// design-server [`LowerCapture`] (`LLP 1243.003` D1).
#[allow(clippy::too_many_arguments)]
pub fn lower_admitted_with_options(
    checked: &Checked<'_>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    port: bool,
    tier: ComponentTier,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    if port && !checked.file.collections().is_empty() {
        return lower_admitted_port(
            checked,
            assets,
            capture,
            profile,
            tier,
            warned,
            finalize_account,
            options,
            capture_out,
        );
    }
    check_collection_port(checked.file)?;
    lower_for_port_tier(
        checked,
        assets,
        capture,
        profile,
        warned,
        None,
        tier,
        options,
        capture_out,
    )
    .map(|(plan, sites)| (LoweredPlan::Ordinary(plan), sites))
}

#[allow(clippy::too_many_arguments)]
fn lower_admitted_port(
    checked: &Checked<'_>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    tier: ComponentTier,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let mut origin = Origin::new(checked.file)?;
    if let Some(origin) = origin.as_mut() {
        origin.finalize_account = finalize_account;
    }
    let (plan, sites) = lower_for_port_tier(
        checked,
        assets,
        capture,
        profile,
        warned,
        origin.as_mut(),
        tier,
        options,
        capture_out,
    )?;
    let plan = if let Some(mut origin) = origin {
        let (plan, bytes) = origin.encode(plan)?;
        LoweredPlan::Collection(plan, bytes)
    } else {
        LoweredPlan::Ordinary(plan)
    };
    Ok((plan, sites))
}

fn lower_for_port(
    checked: &Checked<'_>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    compile_components: bool,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let tier = if compile_components {
        ComponentTier::Frames
    } else {
        ComponentTier::Inline
    };
    lower_for_port_tier(
        checked,
        assets,
        capture,
        profile,
        warned,
        origin,
        tier,
        LowerOptions::default(),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_for_port_tier(
    checked: &Checked<'_>,
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    tier: ComponentTier,
    options: LowerOptions,
    mut capture_out: Option<&mut LowerCapture>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let compile_components = tier.compiles_defs();
    check_no_typed_holes(checked.file)?;
    if capture.is_mapped() && checked.expanded.instances.is_empty() {
        return Err(vec![LowerError {
            id: "lower-source-sites",
            message: "mapped lowering needs source provenance from `check_all(file, true)`".into(),
            span: checked.expanded.root.span,
        }]);
    }
    let inline;
    let checked = if !compile_components && !checked.expanded.unexpanded.is_empty() {
        inline = check_inline(checked, capture)?;
        &inline
    } else {
        checked
    };
    let assets = (asset_root, manifest);
    let args = (capture, profile, tier);
    let captured = capture_out.as_deref_mut();
    let full = lower_expanded(checked, assets, args, warned, origin, options, captured)?;
    let Some(next) = full.pruned else {
        return Ok(full.output);
    };
    // Only the full expansion can supply all diagnostics and their sites.
    let args = (capture, profile, next.tier);
    let mut own = LowerCapture::default();
    let captured = Some(&mut own);
    let Ok(lowered) = lower_expanded(
        &next.checked,
        assets,
        args,
        None,
        None,
        next.options,
        captured,
    ) else {
        return Ok(full.output);
    };
    if let Some(captured) = capture_out {
        captured.delays = own.delays;
    }
    let (plan, mut sites) = lowered.output;
    if let Some(sites) = &mut sites {
        let (full_plan, full_sites) = full.output;
        sites.unpruned = full_sites.map(|full| Box::new((full_plan, full)));
    }
    Ok((plan, sites))
}

struct Lowered<'a> {
    output: (Plan, Option<Sites>),
    pruned: Option<Box<Pruned<'a>>>,
}

struct Pruned<'a> {
    checked: Checked<'a>,
    tier: ComponentTier,
    options: LowerOptions,
}

fn lower_expanded<'a>(
    checked_ref: &Checked<'a>,
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    (capture, profile, tier): (CaptureSites, Profile, ComponentTier),
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<Lowered<'a>, Vec<LowerError>> {
    let compile_components = tier.compiles_defs();
    let mut var_tokens = crate::var_tokens::FileTokens::new(checked_ref.file);
    let (carried, carried_fallbacks) = crate::var_tokens::carry(checked_ref, &mut var_tokens);
    let checked = carried.as_ref().unwrap_or(checked_ref);
    let needs_chrome = crate::chrome::needs_pass(checked.file);
    let needs_a11y = crate::a11y_merge::needs_pass(&checked.expanded.root.view);
    let transformed_ex: Option<contract_syntax::Expanded> = if needs_chrome || needs_a11y {
        let mut ex = checked.expanded.clone();
        if needs_chrome {
            crate::chrome::lower_chrome(&mut ex.root.view, checked.file)?;
        }
        if needs_a11y {
            crate::a11y_merge::lower_a11y_merge(&mut ex.root.view)?;
        }
        Some(ex)
    } else {
        None
    };
    let full_ex = transformed_ex.as_ref().unwrap_or(&checked.expanded);
    let env_census = crate::components_census::env_enabled();
    let mut census = (env_census || options.capture_framing_census)
        .then(|| crate::FramingCensus::new(checked.file));
    let mut selective = if compile_components && origin.is_none() {
        crate::components::prepare_with_expanded_tier(
            checked.file,
            &checked.types,
            full_ex,
            capture != CaptureSites::Verification,
            tier.compiles_frames(),
            census.as_mut(),
            #[cfg(test)]
            &mut crate::components::AdmissionWork::default(),
        )
    } else {
        if let Some(c) = &mut census {
            c.reject_all_unset(if !compile_components {
                "tier-inline"
            } else {
                "collection-origin"
            });
        }
        None
    };
    // When no definition survives admission, both the declarations and
    // their types must come from the same fully expanded check.
    let used_fallback = selective.is_none() && !full_ex.unexpanded.is_empty();
    let mut fallback;
    let (checked, full_ex) = if used_fallback {
        fallback = check_inline(checked, capture)?;
        let view = &mut fallback.expanded.root.view;
        if !var_tokens.carried_rows().is_empty() {
            crate::var_tokens::carry_view(view, &var_tokens);
        }
        if needs_chrome {
            crate::chrome::lower_chrome(view, checked.file)?;
        }
        if needs_a11y {
            crate::a11y_merge::lower_a11y_merge(view)?;
        }
        if let Some(c) = &mut census {
            c.mark_entry_fallback();
        }
        (&fallback, &fallback.expanded)
    } else {
        (checked, full_ex)
    };
    if let Some(prep) = &mut selective {
        if !var_tokens.carried_rows().is_empty() {
            crate::var_tokens::carry_view(&mut prep.expanded.root.view, &var_tokens);
        }
        if needs_chrome {
            crate::chrome::lower_chrome(&mut prep.expanded.root.view, checked.file)?;
        }
        if needs_a11y {
            crate::a11y_merge::lower_a11y_merge_with_templates(
                &mut prep.expanded.root.view,
                Some(&prep.a11y_templates),
            )?;
        }
    }
    // The full check can expose a literal guard even when the initial
    // expansion kept its component shared. Collection origins keep both arms.
    let ordinary = origin.is_none();
    let retry = (ordinary && full_ex.decided_arms && full_ex.unexpanded.is_empty())
        .then(|| options.clone());
    let mut cx = LowerCx::from_options(options);
    let targets = crate::icons::targets(asset_root, manifest);
    if let Some(reads) = &mut cx.reads {
        reads.targets = targets.clone();
    }
    let (asset_errors, asset_warnings) = asset_root
        .filter(|_| !cx.stops_at_retention())
        .map(|root| {
            bundled::check(
                &full_ex.root.view,
                root,
                targets.iter().any(|target| target.name != "web"),
                cx.reads.as_mut(),
            )
        })
        .unwrap_or_default();
    let mut text_styles = warnings::TextStyles::new();
    let result = lower_with_sites(
        checked.file,
        &checked.types,
        full_ex,
        var_tokens.carried_rows(),
        (asset_root, targets),
        capture,
        profile,
        warned.as_ref().map(|_| &mut text_styles),
        origin,
        selective.as_ref(),
        &mut cx,
        #[cfg(test)]
        None,
        #[cfg(test)]
        None,
    );
    if let Some(c) = &mut census {
        if let Ok((ref plan, _)) = result {
            c.finalize(plan, full_ex, selective.as_ref(), used_fallback);
            if env_census {
                crate::components_census::emit_env_report(c);
            }
        }
        if cx.capture_framing_census {
            cx.framing_census = census;
        }
    }
    if let Some(cap) = capture_out {
        *cap = cx.take_capture();
    }
    let unnamed = if let Some(out) = warned {
        let mut extra_warnings = asset_warnings;
        if let Some(w) = crate::var_tokens::fallback_warning(&carried_fallbacks) {
            extra_warnings.push(w);
        }
        let warn_checked = transformed_ex
            .filter(|_| !used_fallback)
            .map(|expanded| Checked {
                file: checked.file,
                types: checked.types.clone(),
                expanded,
            });
        let warn_ref = warn_checked.as_ref().unwrap_or(checked);
        out.extend(warnings::with_text_styles(
            &cx,
            warn_ref,
            &text_styles,
            extra_warnings,
        ));
        termination::append_warnings(&result, warn_ref, out);
        warnings::refusals_view(&warn_ref.expanded.root.view)
    } else {
        warnings::refusals_view(&full_ex.root.view)
    };
    let (mut plan, mut sites) = finish_lower_result(&cx, result, asset_errors, unnamed)?;
    if let Some(sites) = &mut sites {
        sites.connect_saved_focus(&plan);
    }
    // Check every declaration before dropping private entries. Collection
    // envelopes also refer to actions by id outside the ordinary plan.
    if ordinary {
        let ex = selective
            .as_ref()
            .map_or(&checked.expanded, |p| &p.expanded);
        crate::action_bodies::prune(&mut plan, sites.as_mut(), &ex.action_instances);
    }
    if let Some(sites) = &mut sites {
        crate::action_bodies::event_readers(&mut plan, sites);
    }
    let pruned = retry.and_then(|options| {
        let checked = pruned(checked, capture)?;
        let tier = if used_fallback {
            ComponentTier::Inline
        } else {
            tier
        };
        Some(Box::new(Pruned {
            checked,
            tier,
            options,
        }))
    });
    Ok(Lowered {
        output: (plan, sites),
        pruned,
    })
}

/// Preserve the checked type of each remaining slot or keep the full plan.
fn pruned<'a>(checked: &Checked<'a>, capture: CaptureSites) -> Option<Checked<'a>> {
    let full = &checked.expanded;
    let (expanded, errors) =
        contract_syntax::inline::expand_pruned(checked.file, capture != CaptureSites::Verification);
    if !errors.is_empty() {
        return None;
    }
    let types = crate::components_frames::project_types(full, &checked.types, &expanded).ok()?;
    Some(Checked {
        file: checked.file,
        types: types.unwrap_or_else(|| checked.types.clone()),
        expanded,
    })
}

/// A fallback expansion takes its declarations and types from the same check.
fn check_inline<'a>(
    checked: &Checked<'a>,
    capture: CaptureSites,
) -> Result<Checked<'a>, Vec<LowerError>> {
    let shapes = &checked.types.shapes;
    contract_types::check_all_expanded(
        checked.file,
        capture.is_mapped(),
        shapes.style_attr.unwrap_or(crate::tags::style),
        shapes.strings.clone(),
    )
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|error| LowerError {
                id: error.id,
                message: error.message,
                span: error.span,
            })
            .collect()
    })
}

fn finish_lower_result(
    cx: &LowerCx,
    result: Result<(Plan, Option<Sites>), Vec<LowerError>>,
    asset_errors: Vec<LowerError>,
    unnamed: Vec<LowerError>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let result = match result {
        Ok(built) if asset_errors.is_empty() && unnamed.is_empty() => Ok(built),
        Ok(_) => Err(Vec::new()),
        Err(errors) => Err(errors),
    }
    .map_err(|errors| {
        crate::error::merge_refusals(
            asset_errors,
            errors.into_iter().chain(unnamed).collect(),
            MAX_REFUSALS,
        )
    });
    result.map_err(|errors| theme::shown_errors(cx, errors))
}
/// The output of compiling for a target with the origin collection port.
#[derive(Debug)]
pub enum LoweredPlan {
    /// Ordinary v6 plan, for a source with no collection declaration.
    Ordinary(Plan),
    /// Validated collection plan and its encoded selected envelope.
    Collection(CollectionPlan, Vec<u8>),
}

/// Lower a checked GUI source for a target with the origin collection port.
pub fn lower_with_collection_port(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<LoweredPlan, Vec<LowerError>> {
    lower_selected(checked, analysis, asset_root, CaptureSites::None).map(|(plan, _)| plan)
}

/// Lower for the collection port and retain development provenance beside the plan.
/// Call with source sites enabled in the type pass.
pub fn lower_with_collection_port_mapped(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<(LoweredPlan, Sites), Vec<LowerError>> {
    let capture = CaptureSites::WithOmissions;
    let (plan, sites) =
        lower_with_collection_port_captured(checked, analysis, asset_root, capture)?;
    Ok((plan, sites.expect("mapped lowering produces source sites")))
}

/// Lower for the collection port with `capture` selected as the ordinary entries select it:
/// a mapped compile records the style rows it omits.
pub fn lower_with_collection_port_captured(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    lower_selected(checked, analysis, asset_root, capture)
}

fn lower_selected(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    let Some(mut origin) = Origin::new(checked.file)? else {
        return lower_all(checked, analysis, asset_root, capture, Profile::Web, None)
            .map(|(plan, sites)| (LoweredPlan::Ordinary(plan), sites));
    };
    lower_origin(checked, asset_root, capture, &mut origin)
}

/// Lower a collection target, finalizing an account plan before it is encoded.
pub fn lower_with_collection_port_finalizing_account(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
    finalize_account: &mut dyn FnMut(&mut Plan) -> Result<(), LowerError>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    let Some(mut origin) = Origin::new(checked.file)? else {
        return lower_with_collection_port_captured(checked, analysis, asset_root, capture);
    };
    origin.finalize_account = Some(finalize_account);
    lower_origin(checked, asset_root, capture, &mut origin)
}

pub(super) fn lower_origin(
    checked: &Checked<'_>,
    asset_root: Option<&Path>,
    capture: CaptureSites,
    origin: &mut Origin,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let (plan, sites) = lower_for_port(
        checked,
        (asset_root, None),
        capture,
        Profile::Web,
        None,
        Some(origin),
        false,
    )?;
    let (plan, bytes) = origin.encode(plan)?;
    Ok((LoweredPlan::Collection(plan, bytes), sites))
}
