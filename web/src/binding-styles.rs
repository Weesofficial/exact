//! Finite style alternatives for the live template and their build-time declarations.
use crate::{
    census::Census,
    expr::Scope,
    mode::{self, Ink, Tuples},
    plan::Plan,
    projection::styles::{disposition, Disposition},
    resource::quote,
};
use exact_kernel_style::{StyleId, StyleMask};
use exact_plan::{BindingsId, BindingsRow};
use std::collections::BTreeMap;

fn shadow_binding(b: &BindingsRow) -> bool {
    b.kind == exact_plan::BindingKind::Style && b.id == StyleId::BoxShadow as u16
}

pub(crate) fn has_live_shadow(plan: &Plan, site: exact_plan::NodesId) -> bool {
    let mut bindings = plan.node(site).bindings.iter();
    bindings.any(|id| shadow_binding(&plan.binding(id)))
}

pub(crate) fn live_choice(plan: &Plan, b: &BindingsRow) -> bool {
    b.kind == exact_plan::BindingKind::Style
        && match StyleId::from_bit(b.id.into()) {
            Some(StyleId::PressColor | StyleId::PressBackgroundColor | StyleId::PressCursor) => {
                crate::expr::constant(plan, b.expr, &Scope::default()).is_none()
            }
            Some(
                StyleId::BoxShadow | StyleId::Animation | StyleId::ClipPath | StyleId::PressHaptic,
            ) => crate::active::reads_state(plan, b.expr),
            Some(id) if matches!(disposition(id), Disposition::Print(_)) => {
                crate::active::depends(plan, b.expr)
            }
            _ => false,
        }
}

pub(crate) fn margin(id: StyleId) -> bool {
    use StyleId::*;
    matches!(id, MarginTop | MarginRight | MarginBottom | MarginLeft)
}

pub(crate) fn numeric(b: &BindingsRow) -> Option<StyleId> {
    use StyleId::*;
    let id = StyleId::from_bit(b.id.into())?;
    matches!(
        id,
        Left | Right
            | Top
            | Bottom
            | Width
            | Height
            | MinWidth
            | MinHeight
            | MaxWidth
            | MaxHeight
            | FlexBasis
            | FlexGrow
            | FlexShrink
            | Order
            | Rotate
            | LineHeight
            | FontSize
            | ColumnGap
            | RowGap
            | BorderRadiusTopLeft
            | BorderRadiusTopRight
            | BorderRadiusBottomLeft
            | BorderRadiusBottomRight
            | Scale
            | Translate
            | TransformOrigin
            | AspectRatio
            | X
            | Y
            | Rx
            | Ry
            | Cx
            | Cy
            | R
            | GridTemplateColumns
            | GridTemplateRows
    )
    .then_some(id)
}

// Fixed routes use the runner's markup. Check the same result alternatives
// as the live writer without selecting any script for the page.
pub(crate) fn static_route_lengths(plan: &Plan, node: &exact_plan::NodesRow, census: &mut Census) {
    use exact_plan::Opcode;
    let Some(router) = plan.router else { return };
    let reads_router =
        |code| crate::active::access(plan, code, Opcode::LoadSlot).contains(&router.0);
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        if !super::length(&b) || exact_plan::bytecode::is_literal(plan, plan.code(b.expr)) {
            continue;
        }
        if !reads_router(b.expr)
            && !plan.arm_path(node.arm).any(|(_, region)| {
                let region = plan.region(region);
                matches!(
                    region.kind,
                    exact_plan::RegionKind::Each | exact_plan::RegionKind::Match
                ) && reads_router(region.subject)
            })
        {
            continue;
        }
        let mut scope = Scope::at_arm(plan, node.arm);
        scope.string_choices = true;
        scope.optional_style = true;
        scope.numeric_style = StyleId::from_bit(b.id.into());
        if let Err(why) = crate::expr::finite(plan, b.expr, &scope, &mut |_| Ok(String::new())) {
            census.refuse(format!("binding:{}", id.0), why);
        }
    }
}

#[derive(Default)]
pub(crate) struct Parts {
    pub static_css: Vec<String>,
    pub live_css: Vec<(u16, String)>,
    pub declared: StyleMask,
    pub tokens: BTreeMap<&'static str, String>,
    pub link_ink: Option<String>,
    pub paint_parts: Vec<(usize, usize)>,
}

pub(crate) struct Site<'a> {
    pub scope: &'a Scope,
    pub tuples: &'a Tuples,
    pub tag: &'a str,
    pub ink: &'a str,
    pub demand: &'a Ink,
    pub node_site: usize,
    pub shaped: bool,
    pub declares_defaults: bool,
    pub omitted_color: bool,
    pub root_background: bool,
    pub document_root: bool,
}

impl Site<'_> {
    pub(crate) fn binding(
        &self,
        plan: &Plan,
        id: BindingsId,
        b: &BindingsRow,
        census: &mut Census,
        parts: &mut Parts,
        attrs: &mut Vec<String>,
    ) -> Result<(), String> {
        let Self {
            scope,
            tuples,
            tag,
            ink,
            demand,
            node_site,
            shaped,
            declares_defaults,
            omitted_color,
            root_background,
            document_root,
        } = *self;
        let Parts {
            static_css: styles,
            live_css: live_styles,
            declared,
            tokens,
            link_ink,
            paint_parts,
        } = parts;
        let site = format!("binding:{}", id.0);
        let style = StyleId::from_bit(b.id.into()).expect("validated style");
        if crate::mode::pin(b) || style == StyleId::RotateAxis {
            return Ok(());
        }
        let mut style_scope = scope.clone();
        style_scope.string_choices = true;
        style_scope.optional_style = true;
        if let Some((selector, property)) = crate::projection::styles::part(style) {
            if live_choice(plan, b) {
                let paint = BindingsRow {
                    id: property as u16,
                    ..*b
                };
                let attr = format!("data-exact-press-{}", b.id);
                let (value, _) = crate::expr::finite(plan, b.expr, &style_scope, &mut |value| {
                    if matches!(value, exact_plan::Value::Option(None)) {
                        return Ok("null".into());
                    }
                    let (css, _) = mode::leaf(plan, &paint, value, tuples, census)?;
                    census.paired_paint |= css.paired;
                    let key = crate::chunk_api::digest(css.text.as_bytes());
                    let choice = format!(r#"[{attr}="{key}"]"#);
                    let rule = crate::projection::styles::state_paint(
                        plan, node_site, paint.id, &choice, selector, &css.text,
                    );
                    census.press_rule(node_site, &rule);
                    Ok(quote(&key))
                })?;
                let value = crate::bindings::value(plan, b.expr, scope, id, value, census)?;
                attrs.push(format!("'{attr}':{value}"));
            }
            return Ok(());
        }
        if !crate::projection::nodes::keep_style(tag, b.id, b.written) {
            return Ok(());
        }
        if crate::projection::styles::region_length(style)
            && exact_kernel_style::NodeType::from_wire(
                plan.node(exact_plan::NodesId(node_site as u32)).node_type,
            )
            .is_some_and(crate::projection::styles::svg_region)
        {
            let row = style;
            style_scope.svg_length = Some(row);
            let name = crate::projection::styles::css_name(row);
            let (length, _) = crate::expr::finite(plan, b.expr, &style_scope, &mut |value| {
                let length = |tuple| {
                    let (style, _) = mode::read(plan, b, value, tuple)?;
                    if !style.mask.has(row) {
                        return Ok(String::from("0"));
                    }
                    crate::projection::styles::region_value(tag, &style, row, plan)
                };
                let mut values = tuples.iter().copied().map(length);
                let first = values.next().expect("a style has a tuple")?;
                for other in values {
                    if other? != first {
                        return Err(format!(
                            "SVG {tag} {name} needs the same length in each theme mode or an explicit state binding"
                        ));
                    }
                }
                Ok(quote(&first))
            })?;
            let length = if shaped {
                length
            } else {
                crate::bindings::value(plan, b.expr, scope, id, length, census)?
            };
            attrs.push(format!("{name}:{length}"));
            census.record(format!("binding {}", id.0), "script");
            return Ok(());
        }
        let translation = matches!(
            style,
            StyleId::Translate | StyleId::TranslatePercent | StyleId::TranslateZ
        );
        if translation && !plan.facts.motion.enabled() && style != StyleId::Translate {
            return Ok(());
        }
        if (!translation || plan.facts.motion.enabled())
            && !crate::projection::STYLES
                .iter()
                .any(|(s, ..)| *s as u16 == b.id)
        {
            if plan.facts.motion.enabled() {
                if let Some(css_expr) =
                    crate::motion::dynamic_style(plan, id, b, scope, shaped, census, &site)?
                {
                    live_styles.push((b.id, css_expr));
                    return Ok(());
                }
            }
            if matches!(disposition(style), Disposition::RemovalOrLayout) {
                return Ok(());
            }
            return Err(crate::projection::styles::unsupported(style));
        }
        if census.pointer.binding(id.0) {
            declared.set(style);
            return Ok(());
        }
        let is_link_color = crate::resource::link_color(plan, b, tag);
        if is_link_color && !b.written {
            let native = exact_plan::Value::str("LinkText");
            let (color, _) = mode::leaf(plan, b, &native, &[0].into(), census)?;
            let color = demand.color(plan, ink, color.text, None)?;
            let inherit = demand.color(plan, ink, "color:inherit;".into(), None)?;
            let value = census.expression(plan, b.expr, scope, &site);
            let value = if shaped {
                value
            } else {
                crate::bindings::value(plan, b.expr, scope, id, value, census)?
            };
            let ink = format!(
                "((v)=>{{if(v==='inherit')return '{inherit}';if(v==='LinkText')return {};throw Error('A live routed link tint needs LinkText or inherit')}})({value})",
                quote(&color)
            );
            *link_ink = Some(ink.clone());
            styles.push(ink);
            census.record(format!("binding {}", id.0), "script");
            return Ok(());
        }
        style_scope.numeric_style = numeric(b);
        let length = crate::bindings::length(b);
        style_scope.root_background = root_background && style == StyleId::BackgroundColor;
        let icon_tint =
            matches!(tag, "svg" | "img") && style == StyleId::TextColor && !demand.resets;
        style_scope.swatch = if is_link_color {
            // A raw hex value must clear inherited theme ink just as a literal does.
            Some((style, demand.color(plan, ink, String::new(), None)?))
        } else {
            (!document_root && (style == StyleId::BackgroundColor || icon_tint))
                .then(|| (style, String::new()))
        };
        let stops = if length {
            plan.facts
                .length_stops
                .get()
                .unwrap_or(&census.length_stops)
                .for_binding(plan, b.expr, style_scope.numeric_style.is_some())?
        } else {
            None
        };
        // Direct slot writers still need finite stops. Computed insets use
        // the same number and unit checks as computed dimensions.
        use StyleId::{PaddingBottom, PaddingLeft, PaddingRight, PaddingTop};
        if margin(style)
            || matches!(
                style,
                PaddingTop | PaddingRight | PaddingBottom | PaddingLeft
            )
        {
            style_scope.numeric_style = Some(style);
        }
        if plan.facts.motion.enabled()
            && matches!(
                style,
                StyleId::Rotate | StyleId::Scale | StyleId::Opacity | StyleId::Height
            )
            && crate::active::reads_state(plan, b.expr)
        {
            if let Some(css_expr) =
                crate::motion::dynamic_style(plan, id, b, scope, shaped, census, &site)?
            {
                live_styles.push((b.id, css_expr));
                return Ok(());
            }
        }
        let declares =
            |id| mode::style(plan, &plan.node(exact_plan::NodesId(node_site as u32)), id).is_some();
        let mut leaf = |value: &exact_plan::Value| {
            // A choice can carry its option on each arm. Only a present arm sets a style.
            let value = match value {
                exact_plan::Value::Option(None) => {
                    let reread = style == StyleId::AccentColor
                        && crate::tint::enabled(plan)
                        && declares(StyleId::ColorScheme);
                    return Ok(quote(if reread { crate::tint::AGAIN } else { "" }));
                }
                exact_plan::Value::Option(Some(payload)) => payload.as_ref(),
                value => value,
            };
            if style == StyleId::LetterSpacing && value.as_str() == Some("normal") {
                return Ok(quote("letter-spacing:normal;"));
            }
            if style == StyleId::Translate && !plan.facts.motion.enabled() {
                let planar = value
                    .as_str()
                    .is_some_and(|s| s.split_ascii_whitespace().count() <= 2);
                if !planar {
                    return Err("translate needs one or two lengths or percentages".into());
                }
            }
            let (mut css, themed) = crate::mode::leaf(plan, b, value, tuples, census)?;
            if style == StyleId::ColorScheme
                && crate::tint::enabled(plan)
                && !declares(StyleId::AccentColor)
            {
                css.text.push_str(crate::tint::AGAIN);
            }
            census.root_height |= document_root && css.root_height;
            census.paired_paint |=
                css.paired && (!shadow_binding(b) || census.mounted_shadows.contains(&node_site));
            if themed {
                tokens.insert(style.name(), value.text().to_string());
            }
            let css = if style == StyleId::Display {
                census.frame_sizing.display(node_site, css.text)
            } else if style == StyleId::TextColor {
                demand.color(plan, ink, css.text, themed.then_some((b, value)))?
            } else {
                css.text
            };
            Ok(quote(&css))
        };
        let css = if let Some(dyn_css) =
            crate::component_factories::dynamic_style(plan, b, scope, &mut leaf)?
        {
            dyn_css
        } else if let Some(stops) = stops {
            super::stops::print(plan, b.expr, &style_scope, &stops, &mut leaf)?
        } else {
            crate::expr::finite(plan, b.expr, &style_scope, &mut leaf)?.0
        };
        if declares_defaults {
            declared.set(style);
        }
        let literal = serde_json::from_str::<String>(&css).is_ok();
        if let Some(edit) = &mut census.shadow_edit {
            if shadow_binding(b) {
                edit.used = true;
                if !literal {
                    edit.alternatives.insert(id.0, css.clone());
                }
            }
        }
        if literal && !crate::css_sheet::follows_animation(plan, node_site, style) {
            if census.paint.is_some() && (omitted_color || crate::paint_edit::eligible(b)) {
                paint_parts.push((id.0 as usize, styles.len()));
            }
            styles.push(css);
        } else {
            live_styles.push((
                b.id,
                crate::bindings::value(plan, b.expr, scope, id, css, census)?,
            ));
        }
        Ok(())
    }
}
