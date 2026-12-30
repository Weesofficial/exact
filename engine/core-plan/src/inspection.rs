//! Admission of the tables, bindings and nodes selected by a product.
use super::*;
use crate::sites::{node_bindings, BindingKey};

mod census;
mod events;
mod handlers;
mod literals;
#[cfg(not(exact_core_no_std))]
mod pages;
mod plan_checks;
mod resources;
mod selected;
mod unlinked;

pub(super) const PAGE: usize = u16::MAX as usize + 1;

pub(super) fn inspect_rows<const DATA: bool, const SELECT: u32, const DOCUMENT: bool>(
    p: &Plan,
    lookup: impl Fn(&str) -> Option<Lower>,
    target: impl FnOnce(Links) -> AdmissionHost,
    scan: &mut code::Scan,
    links: Links,
    mut site: impl FnMut(AdmissionSite, &str),
) -> Result<Admission, String> {
    use alloc::collections::BTreeMap;
    use exact_core::style_ir::StylePropId as P;
    use exact_core::vm::KeyTable;
    use exact_plan::{BindingsId, Code, EventKind as E, NodesId};
    use vocab::{NodeType, PropId, StyleId};
    use AdmissionHost::{AndroidCanvas, AppKit, UIKit};
    use AdmissionSite::NodeBinding;
    #[cfg(exact_native)]
    let native_tables = links.native.map_or(0, |unit| unit.mask());
    // Resolve the presenter here so the theme callback need not carry it as data.
    let target = target(links);
    let host = target.presenter();
    #[cfg(any(not(exact_core_product), feature = "app-modules"))]
    events::check_emissions(p, host)?;
    let preview = links.preview(host);
    let file_targets = matches!(host, AppKit | UIKit)
        && cfg!(any(
            not(exact_core_product),
            exact_core_dynamic,
            exact_mac_file_drops
        ));
    let controls = || SELECT & links.property_mask & CONTROLS != 0;
    let styled = SELECT & STYLE_MASK != 0;
    let (styles, clips) = (links.styles.filter(|_| styled), links.clips);
    let filters = links.styles.and_then(|s| s.paint?.filter);
    let uikit = native_tables::uikit_scene(host, links.style_column);
    let apple = uikit || host == AppKit;
    let words = SELECT & PROPERTY_WORDS != 0;
    #[cfg(not(exact_core_no_std))]
    let native = !links.native.is_some_and(|t| t.style_snapshot);
    let support = |a: &mut Admission, duplicate_layout: bool| {
        plan_checks::support::<DATA, SELECT, DOCUMENT>(
            p,
            links,
            host,
            &lookup,
            a,
            duplicate_layout,
        );
    };
    let mut a = Admission::default();
    let text_only = cfg!(any(exact_text_root, exact_text_root_admission));
    let text_driver = links.property_mask & TEXT_ROOT != 0
        && (!const { links::positions(SELECT) } || styles.is_none());
    if (text_only || text_driver) && !plain_text_root(p) {
        a.count_str("layout.text-root", 1, false);
        if text_only {
            return Ok(a);
        }
    }
    // A large pool can contain few live bodies. Cap temporary decompression at
    // the maximum size of the dispatch cache (16 pages). Flat pools are borrowed.
    let pool = (const { SELECT & (STYLE_MASK | STATEFUL) != 0 }
        && (!p.is_code_paged() || p.code_len() <= 256 * 1024))
        .then(|| p.code_bytes());
    let code_at = |c: Code| match &pool {
        Some(bytes) => {
            let start = c.offset as usize;
            exact_plan::CodeSlice::borrowed(&bytes[start..start + c.len as usize])
        }
        None => p.code_at(c),
    };
    // Support depends on the key and links, so check it once after the census.
    let mut record = |key: &str, n| a.count_str(key, n, true);
    let (code_counts, order) = plan_checks::code_counts::<DATA, SELECT>(
        p,
        links,
        host,
        scan,
        (pool.is_some(), &code_at),
        &mut site,
        &mut record,
    );
    // The decoder and census above still check the plan and its opcodes.
    // One literal binding accounts for the entire scene in a text product.
    if text_only {
        plan_checks::text_root(p, links, &mut record);
        support(&mut a, false);
        if needs_session(p, &a.used, links.opcodes) {
            a.count_str("evaluator.unlinked", 1, false);
        }
        return Ok(a);
    }
    if DOCUMENT {
        support(&mut a, false);
        return Ok(a);
    }
    let parent = plan_checks::nodes_and_regions::<SELECT>(p, links, host, record);
    let rule_key = |kind: BindingKind, id: u16| (u128::from(kind as u8) << 16) | u128::from(id);
    let mut rules = KeyTable::<(String, Option<Lower>, usize, [u16; 4])>::new();
    use selected::{BindingPage, CheckedBinding};
    // Candidate indices can outlive a page. Only a full match in the current
    // page permits reuse, including the property and any deferred refusal.
    let (facts, shared) = p.bindings.fact_slots();
    // The host draws hover and focus over the resting layout. A resting row can hold
    // the same facts and still need its own readers, so check each row alone.
    let ignores_looks = !DOCUMENT && !p.looks.is_empty();
    let mut looks = p.looks.iter().flat_map(|l| l.bindings.iter()).peekable();
    let plays = ignores_looks && host.plays_press();
    let pressed = exact_core::small_map(crate::pressed_rows(p).filter(|_| plays));
    let count = if ignores_looks {
        p.bindings.len()
    } else {
        facts
    };
    let slot = |id: BindingsId| {
        if ignores_looks {
            id.0 as usize
        } else {
            shared(id)
        }
    };
    let shared_slots = count < p.bindings.len();
    let mut pages = Vec::<BindingPage>::with_capacity(count.div_ceil(PAGE));
    let mut repeated =
        (SELECT & BOUND_STYLE != 0 && !ignores_looks && p.bindings.cacheable_len() != 0)
            .then(|| exact_plan::BindingCache::new(count));
    let mut next = 0;
    let mut implied_count = 0;
    let mut refused_layout = 0;
    let mut duplicate_layout = false;
    // First occurrences append their refusals in increasing slot order.
    let mut slot_events = Vec::<(usize, String)>::new();
    let mut refused_axes = BTreeMap::new();
    let placed_grid = core::cell::LazyCell::new(|| {
        p.bindings.iter().any(|b| {
            b.kind == BindingKind::Style
                && (b.id == StyleId::GridColumn as u16 || b.id == StyleId::GridRow as u16)
        })
    });
    let bound_styles = styles.filter(|_| SELECT & BOUND_STYLE != 0);
    let block_guard = bound_styles.and_then(|u| u.block);
    let (mut has_block, mut has_computed) = (false, false);
    let (mut missing_typography, mut missing_stacking) = (false, false);
    #[cfg(not(exact_core_no_std))]
    let mut fixed = false;
    let display_scope = styles.and_then(|unit| unit.display_scope);
    let mut scope = DisplayScope::new(p, &order);
    let grid_guard = styles.and_then(|unit| unit.grid?.guard_in_scope);
    #[cfg(not(exact_core_no_std))]
    let rotations = styles.and_then(|unit| unit.paint?.rotation);
    let binding_gap = |paint: bool, closed: bool| {
        if SELECT & BOUND_STYLE == 0 || links.product.is_none() {
            "style-binding.computed"
        } else if paint && styles.and_then(|s| s.paint?.bind).is_none() {
            "paint.binding-unlinked"
        } else if !paint && styles.and_then(|s| s.bind).is_none() {
            "style.binding-unlinked"
        } else if closed {
            "style.value-unlinked"
        } else {
            "style-binding.computed"
        }
    };
    #[cfg(exact_native)]
    let mut native_required = 0;
    for (index, b) in p.bindings.iter().enumerate() {
        let id = BindingsId(index as u32);
        let switch_size = SELECT & LISTS != 0 && implicit_control_size(&b);
        let look = ignores_looks && looks.next_if_eq(&id).is_some();
        let (b, look) = pressed.get(&id).map_or((b, look), |row| (*row, false));
        if b.kind == BindingKind::Style && !b.written {
            site(AdmissionSite::Binding(id), "style-binding.implied");
            implied_count += usize::from(!switch_size);
        }
        let mut s = slot(id);
        if let Some(cache) = &mut repeated {
            // A flat table needs a wire index for each occurrence. Its cached
            // positions and refusal sites live only as long as the current page.
            if index != 0 && index % PAGE == 0 {
                cache.clear();
                slot_events.clear();
            }
            s = cache.get_or_insert_with(b, || index);
        }
        if s < next {
            let page = &mut pages[s / PAGE];
            if repeated.is_some() {
                page.indices.push(page.indices[s % PAGE]);
                next += 1;
            }
            let c = &page.rows[page.indices[s % PAGE] as usize];
            rules.by_index_mut(c.rule_idx).2 += 1;
            let start = slot_events.partition_point(|(slot, _)| *slot < s);
            let events = &slot_events[start..];
            for (_, key) in events.iter().take_while(|(slot, _)| *slot == s) {
                site(AdmissionSite::Binding(id), key);
                a.count_str(key, 1, true);
            }
            if c.refused_layout {
                site(AdmissionSite::Binding(id), "style-binding.computed");
                refused_layout += 1;
            }
            if let Some(gap) = c.refused_axis {
                refused_axes.insert(id, gap);
            }
            continue;
        }
        let mut emit = |key: &str| {
            site(AdmissionSite::Binding(id), key);
            a.count_str(key, 1, true);
            if shared_slots || repeated.is_some() {
                slot_events.push((s, key.into()));
            }
        };
        #[cfg(not(exact_core_no_std))]
        if !apple && host != AdmissionHost::Portable && presentation::authored_swipe_group(p, &b) {
            emit("value.SwipeActions");
        }
        missing_typography |= !missing_typography
            && styles.and_then(|u| u.typography).is_none()
            && style_selection::typography_style(&b);
        missing_stacking |= !missing_stacking
            && !look
            && SELECT & links.property_mask & PAINT_ORDER == 0
            && style_selection::stacking_style(&b);
        #[cfg(exact_native)]
        {
            native_required |= native_tables::binding(&b);
        }
        // Grouped switches share the button size ordinal. Count their rule
        // only as implied metadata, separate from any button on the same page.
        let key =
            rule_key(b.kind, b.id) | (u128::from(switch_size) << 24) | (u128::from(look) << 25);
        let (rule_idx, _) = rules.get_or_insert_with(key, || {
            // WebKit reads this declaration directly. The binding still needs a slot
            // for node checks, but contributes no native admission key.
            if support::browser_only(&b) {
                return (String::new(), None, 0, [0; 4]);
            }
            let key = if look {
                "table.looks".into()
            } else if switch_size {
                "style-binding.implied".into()
            } else {
                binding_name(&b)
            };
            let rule =
                lookup(&key).or_else(|| columns::column(&b, links.selected_columns::<SELECT>()));
            (key, rule, 0, [0u16; 4])
        });
        rules.by_index_mut(rule_idx).2 += 1;
        let &(ref key, rule, _, _) = rules.by_index(rule_idx);
        if !cfg!(exact_live_time) && needs_live_time(|k| key == k) {
            emit("live-time.unlinked");
        }
        if !cfg!(exact_transitions) && needs_transitions(|k| key == k) {
            emit("transitions.unlinked");
        }
        if !cfg!(exact_out_of_flow) && out_of_flow_binding(&b) {
            emit("layout.position.unlinked");
        }
        // A product for one app draws what its build has admitted.
        #[cfg(not(exact_core_no_std))]
        if styled && native && crate::fixed_position(p, &b) {
            if host.pins_fixed() {
                fixed = true;
            } else {
                emit("layout.position.fixed");
            }
        }
        if styled
            && b.is_style(StyleId::SafeArea)
            && code::binding_values::<SELECT>(p, &b, None, true, false, |value| {
                exact_schema::safe_area::Policy::from_plan(value.as_str()?, 0.).map(|_| ())
            })
            .is_none()
        {
            emit("value.style.safe_area");
        }
        #[cfg(not(exact_core_no_std))]
        // Android paints radial gradients and several layers, and the Apple hosts every form.
        if paint::LAYERS
            && !apple
            && b.is_style(StyleId::BackgroundImage)
            && styles.is_some_and(|s| {
                let refused = match host {
                    AdmissionHost::AndroidCanvas => paint::LinearFill::apple_only,
                    _ => paint::LinearFill::layered,
                };
                paint::paints(p, &b, s.parse, refused)
            })
        {
            emit("value.style.background_image");
        }
        #[cfg(not(exact_core_no_std))]
        // The angle and axis are checked together in each mount's scope.
        if rule.is_some() && presentation::rotates(&b) && rotations.is_none() {
            emit(&format!("value.{key}"));
        }
        #[cfg(not(exact_core_no_std))]
        let refused_transition = apple
            && matches!(key.as_str(), "style.transition" | "style.layout_transition")
            && styles.is_none_or(|s| !presentation::transition_supported(p, &b, host, s.parse));
        let style = rule.and_then(Lower::style);
        // A style row nothing lowers asks no style link of its product.
        let lowered = b.kind == BindingKind::Style && !matches!(rule, Some(Lower::Metadata));
        let filter = matches!(rule, Some(Lower::Paint(id)) if id == StyleId::Filter as u16);
        let controls_need_style =
            controls() && (filter || selected::single_writer(style).is_some());
        let unlinked = if filter && (styled || controls()) && filters.is_none() {
            Some("paint.unlinked")
        } else if !styled && (lowered || style.is_some()) {
            Some("style.unlinked")
        } else if SELECT & BORDERS == 0 && style.is_some_and(|p| p.border_style_side().is_some()) {
            Some("style.border-unlinked")
        } else if !words && word_binding(&b, cfg!(exact_native)) {
            Some("property-words.unlinked")
        } else {
            None
        };
        let mut c = CheckedBinding {
            rule_idx,
            #[cfg(not(exact_core_no_std))]
            refused_transition,
            #[cfg(not(exact_core_no_std))]
            svg_transition: apple && key == "style.transition" && presentation::names_svg(p, &b),
            ..Default::default()
        };
        if let Some(reason) = unlinked {
            if bound_overflow(p, &b) {
                c.refused_axis = Some("style.unlinked");
                refused_axes.insert(id, "style.unlinked");
            } else {
                emit(reason);
            }
            if controls_need_style && scan.literal(&code_at(b.expr)).is_err() {
                site(AdmissionSite::Binding(id), "style-binding.computed");
                refused_layout += 1;
                c.refused_layout = true;
            }
        } else if words && !apple && key == "style.press_haptic" {
            c.check_press_target = code::selected_press_cue::<SELECT>(p, &b, links.property_mask);
        } else if let Some(rule) = rule {
            match scan.literal(&code_at(b.expr)) {
                Ok(value) => {
                    literals::inspect::<SELECT>(p, links, b, key, rule, value, &mut c, &mut emit)
                }
                Err(code::ExpressionError::Shape) => emit("expression.literal-shape"),
                Err(code::ExpressionError::Opcode(op)) => {
                    use exact_core::scene_delta::{Field, StringProperty::NavigationBar};
                    if words
                        && matches!(
                            rule,
                            Lower::Property(Field::Role | Field::String(NavigationBar))
                        )
                    {
                        let initial = state::direct(&code_at(b.expr), Opcode::LoadSlot)
                            .and_then(|id| scan.literal(&code_at(p.slot(SlotsId(id)).init)).ok());
                        if let Some(code::Value::Str(word)) = initial {
                            if !translate::first_word(rule, p.str(word)) {
                                emit(&format!("value.{key}"));
                            }
                        }
                    }
                    let paint = matches!(rule, Lower::Paint(_) | Lower::PlaceholderColour);
                    let edge_missing = SELECT & BOUND_STYLE != 0
                        && links.product.is_some_and(|product| {
                            style.is_some_and(P::paints_edge)
                                && !product.bound_edges.contains(&b.id)
                        });
                    // The entry's own selection reads the guard, whatever binder its links name.
                    let unchecked_environment = style.zip(styles).filter(|(prop, unit)| {
                        unit.insets.is_none()
                            || (prop.font_math() && unit.font_math.is_none())
                            || (*prop == P::LINE_HEIGHT && unit.named.is_none())
                    });
                    let mut environment_gap = None;
                    // Explicit lines and spans can leave holes in an automatic row.
                    let grid_missing = SELECT & BOUND_STYLE != 0
                        && style.is_some_and(P::grid_template)
                        && (grid_guard.is_none()
                            || *placed_grid
                            || styles.and_then(|unit| (unit.grid?.tracks)(p, &b)).is_none());
                    let (mut block, mut none, mut other_display) = (false, false, false);
                    // Only filters need the choices of a paint binding before it binds.
                    // A fixed product also uses them to explain a missing value reader.
                    let closed = SELECT & BOUND_STYLE != 0
                        && (style.is_some() || filter || paint && links.product.is_some())
                        && code::guarded_values::<SELECT>(p, &b, |v| {
                            if style == Some(P::DISPLAY) {
                                let word = v.as_str()?;
                                match word {
                                    "block" => block = true,
                                    "none" => none = true,
                                    _ => other_display = true,
                                }
                                for token in p.theme.iter().filter(|t| p.str(t.name) == word) {
                                    // The style parser expands lengths before decoding the keyword.
                                    if token.kind == 1 {
                                        return None;
                                    }
                                    c.themed_display = true;
                                }
                            }
                            if let Some((prop, unit)) = unchecked_environment {
                                if let Some(Declaration::Set(value)) = (unit.parse)(p, &b, &v) {
                                    environment_gap =
                                        environment_gap.or(unit.missing_environment(prop, value));
                                }
                            }
                            Some(())
                        })
                        .is_some();
                    if let Some(gap) = environment_gap.filter(|_| closed) {
                        emit(gap);
                    }
                    let calls = SELECT & links.property_mask & GUARD_CALLS != 0;
                    let dynamic = links.product.is_none() && SELECT & GUARD_CALLS != 0;
                    let masked = if filter && closed {
                        let guard = filters.and_then(|check| (check.inputs?)(p, &b));
                        c.node_check = dynamic || guard == Some(true);
                        guard.is_none() || guard == Some(true) && !calls
                    } else {
                        SELECT & GUARD_CALLS != 0
                            && !calls
                            && style == Some(P::DISPLAY)
                            && computed::inline_guard_calls(p, &b)
                    };
                    let paint_ready =
                        paint && (!filter || SELECT & MOUNTED_STYLE != 0 && (closed || dynamic));
                    c.computed = !masked
                        && !edge_missing
                        && (!block || (!other_display && block_guard.is_some()))
                        && !grid_missing
                        && SELECT & BOUND_STYLE != 0
                        && (style.is_some_and(|prop| {
                            closed || crate::computed::open_style_supported(prop)
                        }) || paint_ready)
                        && styles.is_some_and(|unit| {
                            unit.prepare(p, &b, paint, None, links.style_column)
                                .is_some()
                        });
                    has_computed |= c.computed;
                    if c.computed && block {
                        has_block = true;
                        c.block_choice = Some(none);
                    }
                    #[cfg(not(exact_core_no_std))]
                    let chosen_transition = b.is_style(StyleId::Transition)
                        && match host {
                            AndroidCanvas => presentation::carries(p, &b),
                            // This host reads the text that the mounted node has.
                            AdmissionHost::Gtk => {
                                code::binding_closed_values(p, &b, |_| Some(())).is_some()
                            }
                            _ => false,
                        };
                    #[cfg(exact_core_no_std)]
                    let chosen_transition = false;
                    let dynamic_field_type = matches!(rule, Lower::ControlType)
                        && words
                        && links.selected_columns::<SELECT>().is_some()
                        && theme::dynamic_text_input_type(p, &b);
                    if const { links::positions(SELECT) } && style == Some(P::POSITION) && !closed {
                        // Defer this finding until the box pass can name its node.
                    } else if !c.computed && matches!(style, Some(P::OVERFLOW_X | P::OVERFLOW_Y)) {
                        let gap = binding_gap(false, closed);
                        c.refused_axis = Some(gap);
                        refused_axes.insert(id, gap);
                    } else if !c.computed && (masked || controls_need_style) {
                        site(AdmissionSite::Binding(id), "style-binding.computed");
                        refused_layout += 1;
                        c.refused_layout = true;
                    } else if !c.computed
                        && !dynamic_field_type
                        && !b.is_prop(PropId::KeepMounted)
                        && !b.is_prop(PropId::FontShorthand)
                        && !matches!(rule, Lower::Property(_) | Lower::Column(..))
                        && !(matches!(rule, Lower::Metadata)
                            && b.kind == BindingKind::Style
                            && (b.id == exact_schema::StyleId::RotateAxis as u16
                                || chosen_transition
                                || b.is_style(StyleId::Cursor)
                                || b.is_style(StyleId::FontSmoothing)
                                || (links.carries_visibility() && visibility::declaration(&b))
                                || theme::contextual(links)))
                        && !(matches!(rule, Lower::ControlType) && theme::contextual(links))
                        && exact_core_eval::supported_opcode(op)
                    {
                        match rule {
                            Lower::ControlType => emit(&format!("value.{key}")),
                            #[cfg(any(test, exact_android_diagnostics))]
                            _ if b.is_style(StyleId::Animation) => emit("animation.unreadable"),
                            #[cfg(any(test, exact_android_diagnostics))]
                            _ if b.is_style(StyleId::BackgroundImage) => {
                                emit("background-image.unreadable")
                            }
                            _ => emit(if edge_missing {
                                "style.border-binding-unlinked"
                            } else if paint || style.is_some() {
                                binding_gap(paint, closed)
                            } else {
                                "style-binding.computed"
                            }),
                        }
                    }
                }
            }
        }
        c.percent_block_offset = SELECT & BOUND_STYLE != 0
            && c.computed
            && style_selection::percent_block_offset::<SELECT>(p, &b, styles);
        c.reverse_scroll =
            styled && b.is_style(StyleId::FlexDirection) && sites::reverses_scroll(p, &b);
        c.node_check |= c.reverse_scroll
            || c.check_press_target
            || c.refused_transition
            || c.svg_transition
            || c.refused_axis.is_some()
            || selected::needs_node_check::<SELECT>(&b, rule, c.computed);
        next += 1;
        if s % PAGE == 0 {
            pages.push(BindingPage {
                indices: Vec::with_capacity(PAGE.min(count - s)),
                rows: Vec::new(),
            });
        }
        let BindingPage { indices, rows } = pages.last_mut().unwrap();
        let recent = &mut rules.by_index_mut(rule_idx).3;
        if let Some(&slot_idx) = recent.iter().find(|&&i| rows.get(i as usize) == Some(&c)) {
            indices.push(slot_idx);
        } else {
            recent.rotate_right(1);
            recent[0] = rows.len() as u16;
            indices.push(recent[0]);
            rows.push(c);
        }
    }
    drop(slot_events);
    let binding = |id| {
        let s = slot(id);
        let page = &pages[s / PAGE];
        &page.rows[page.indices[s % PAGE] as usize]
    };
    a.count_str("style-binding.implied", implied_count, true);
    for (key, _, n, _) in rules.values() {
        if !key.is_empty() {
            a.count_str(key, *n, true);
        }
    }
    a.count_str(
        "layout.typography-unlinked",
        usize::from(missing_typography),
        true,
    );
    #[cfg(exact_native)]
    {
        let sel = StyleId::UserSelect as u16;
        let linked = support::unread_style::<SELECT>(sel)
            && rules
                .get(rule_key(BindingKind::Style, sel))
                .is_some_and(|r| r.1.is_some());
        native_required |= native_tables::handlers(p, linked);
        let gap = (native_required & !native_tables).count_ones() as usize;
        a.count_str("prop.native-tables-unlinked", gap, true);
    }
    use exact_core::layout_seam::eligibility::{tree_gaps, BindingUse, BoxKind, BoxStyle};
    use exact_core::layout_seam::LayoutRefusalKey::*;
    if links.layout.is_none() && needs_layout(p) {
        a.count_str("layout.container-unlinked", 1, true);
    }
    unlinked::solvers::<SELECT>(p, links, host, &mut a);
    let mut boxes = Vec::with_capacity(p.nodes.len());
    let children = selected::child_counts(p);
    let mut paragraphs = None;
    let has_prop = |id: PropId| rules.contains_key(rule_key(BindingKind::Prop, id as u16));
    let has_style = |id: StyleId| rules.contains_key(rule_key(BindingKind::Style, id as u16));
    let has_list_props = has_prop(PropId::Virtualized)
        || has_prop(PropId::InitialItemCount)
        || has_prop(PropId::ReachMargin)
        || has_prop(PropId::KeepMounted);
    let fixed_children = |i: usize, count| children[i] == count;
    let is_leaf = |i| fixed_children(i, 0);
    let computed_appearance =
        SELECT & BOUND_STYLE != 0 && has_computed && has_style(StyleId::Appearance);
    let mut region_span = None;
    let mut in_region = |n| {
        let span = region_span.get_or_insert_with(|| links.regions.and_then(|r| (r.interval)(p)));
        regions::in_forest(p, *span, n)
    };
    let mut horizontal_ports = None;
    let (mut glyph_sites, mut split) = (None, None);
    let mut offsets = bound_styles.and_then(|s| Some((s.offsets?, s.parse, Default::default())));
    // When the style checks own the index, text-only products retain its destructor.
    let index = (SELECT & COMPONENTS != 0).then(Default::default);
    let mounts = Mounts::<SELECT> {
        plan: p,
        components: index.as_ref(),
    };
    let mut opt_outs = StyleOptOuts::new(mounts, if uikit { UIKit } else { host });
    opt_outs.preview = preview;
    let leaf = |id: NodesId| is_leaf(id.0 as usize);
    let hidden_content = opt_outs.mounts.hidden_content(&leaf);
    let filters =
        filters.filter(|_| (styled || controls()) && matches!(host, UIKit | AndroidCanvas));
    let has_semantic_tag = words && has_prop(PropId::SemanticTag);
    let has_refreshing = has_prop(PropId::Refreshing);
    let has_submit = lookup("handlers.event.submit").is_some();
    let has_error = lookup("handlers.event.error").is_some();
    let surfaces = SURFACES
        && (apple
            || matches!(host, AndroidCanvas | AdmissionHost::Gtk)
            || (host == AdmissionHost::Portable
                && links.property_mask & links::SURFACE_ERRORS != 0));
    let reports = AUDIO_REPORTS && (apple || host == AndroidCanvas);
    let no_images = host == AndroidCanvas
        && (reports || surfaces)
        && !IMAGE_NODES
        && SELECT & links.property_mask & IMAGES == 0;
    #[cfg(feature = "desktop-audio")]
    let media = links
        .native
        .filter(|t| host == AdmissionHost::Portable && t.desktop_audio);
    #[cfg(not(exact_core_product))]
    let keeps_no_drags = matches!(host, AndroidCanvas | AdmissionHost::AndroidHybrid);
    let has_drag_start = lookup("handlers.event.scrolldragstart").is_some();
    let has_drag_end = lookup("handlers.event.scrolldragend").is_some();
    let has_refresh = lookup("handlers.event.refresh").is_some();
    #[cfg(not(exact_core_no_std))]
    let android_motion = styled
        && host == AndroidCanvas
        && (has_style(StyleId::Rotate)
            || has_style(StyleId::RotateAxis)
            || has_style(StyleId::LayoutTransition));
    let handlers = handlers::Handlers {
        plan: p,
        host,
        uikit,
        apple,
        preview,
        file_targets,
        file_errors: host != AdmissionHost::Portable || preview || links.windows_forms(),
        reports,
        surfaces,
        no_images,
        has_submit,
        has_error,
        has_drag_start,
        has_drag_end,
        has_refresh,
        #[cfg(not(exact_core_product))]
        keeps_no_drags,
        #[cfg(feature = "desktop-audio")]
        links,
        #[cfg(feature = "desktop-audio")]
        media,
    };
    let mut node_counts = [0usize; 256];
    let mut node_info: [Option<(Option<&'static str>, bool)>; 256] = [None; 256];
    #[cfg(not(exact_core_no_std))]
    let mut nested = None;
    let (mut arm_nodes, mut surface_nodes) = (0usize, 0usize);
    let cache_boxes = styled && p.nodes.len() >= 128;
    let mut box_cache = selected::BoxCache::new();
    let mut sig = Vec::new();
    let mut choices = const { links::positions(SELECT) }.then(Vec::new);
    let mut guard_checked = KeyTable::<bool>::new();
    for (i, n) in p.nodes.iter().enumerate() {
        let node_id = NodesId(i as u32);
        if SELECT & links.property_mask & LISTS != 0
            && (n.node_type == vocab::NodeType::List as u8
                || !n.handlers.is_empty()
                || has_list_props)
        {
            let mut record = |key: String, row| {
                site(row, &key);
                a.count_str(&key, 1, true);
            };
            lists::inspect::<SELECT>(p, node_id, links, target, &fixed_children, &mut record);
        }
        let opt_out = opt_outs.for_node(n);
        if computed_appearance
            && matches!(
                NodeType::from_wire(n.node_type),
                Some(NodeType::Control | NodeType::Pressable | NodeType::TextInput)
            )
        {
            let appearance = n.bindings.iter().find(|&id| {
                let b = binding(id);
                b.computed
                    && rules.by_index(b.rule_idx).1.and_then(Lower::style) == Some(P::APPEARANCE)
            });
            if let Some(id) = appearance {
                let key = "style-binding.control-inheritance";
                site(AdmissionSite::NodeBinding(node_id, id), key);
                a.count_str(key, 1, true);
            }
        }
        #[cfg(exact_native)]
        if has_semantic_tag
            && p.router.is_some()
            && n.parent.is_some_and(|id| {
                node_bindings(p, &p.node(id)).any(|b| b.is_prop(PropId::NavigationKey))
            })
            && node_bindings(p, &n).any(|b| {
                b.is_prop(PropId::SemanticTag)
                    && direct(&code_at(b.expr), Opcode::Str).is_none()
                    && code::closed_values(p, &b, |v| (v.as_str()? != "header").then_some(()))
                        .is_none()
            })
        {
            a.count_str("layout.covered-header", 1, true);
        }
        let regional_description = has_semantic_tag
            && tags::inspect(
                p,
                &n,
                links.regions.and_then(|r| r.descriptions),
                &mut in_region,
                &mut |key, count| a.count(key, count, true),
            );
        let (name, text) = *node_info[n.node_type as usize].get_or_insert_with(|| {
            let key = ordinal("node", catalog::NODES, n.node_type.into());
            let is_text = matches!(lookup(&key), Some(Lower::Node(k)) if k.is_text());
            (catalog::name(catalog::NODES, n.node_type.into()), is_text)
        });
        if cfg!(not(exact_core_product))
            && matches!(host, UIKit | AppKit | AdmissionHost::Gtk)
            && name == Some("Image")
            && runs::in_text(&opt_outs.mounts, &n)
            && !runs::run_symbol(p, &n)
        {
            let key = "nodes.image-in-text";
            site(AdmissionSite::Node(node_id), key);
            a.count_str(key, 1, true);
        }
        node_counts[n.node_type as usize] += 1;
        arm_nodes += usize::from(n.arm.is_some());
        surface_nodes += usize::from(n.surface.is_some());
        #[cfg(feature = "desktop-audio")]
        let listening =
            name == Some("Video") && media.is_some_and(|t| native_tables::desktop_media(p, &n, t));
        #[cfg(not(feature = "desktop-audio"))]
        let listening = false;
        #[cfg(feature = "gtk-video")]
        let plays = reports || links.native.is_some_and(|tables| tables.gtk_video);
        #[cfg(not(feature = "gtk-video"))]
        let plays = reports;
        let player = plays && name == Some("Video");
        if name == Some("Video") && !listening {
            let sound = native_tables::is_audio(p, &n);
            #[cfg(feature = "desktop-audio")]
            if media.is_some() && !sound {
                a.count_str("node.UnsupportedVideo", 1, true);
            }
            let plays = matches!(host, UIKit | AppKit)
                || host == AndroidCanvas && native_tables::whole_audio(p, &n);
            if sound && !(plays && native_tables::foreground_audio(p, &n)) {
                site(AdmissionSite::Node(node_id), "node.Audio");
                a.count_str("node.Audio", 1, true);
            }
            // The linker checks player options before it emits a product.
            #[cfg(not(exact_core_product))]
            if !sound && SELECT & CARRIED != 0 {
                native_tables::check_video(p, node_id, host, &mut a, &mut site);
            }
            if !preview && !matches!(host, UIKit | AppKit | AndroidCanvas) {
                for id in n.bindings.iter() {
                    if native_tables::requests_playback_controls(p, &p.binding(id)) {
                        a.count_str("value.prop.controls", 1, true);
                    }
                }
            }
        }
        #[cfg(exact_native)]
        if words && name == Some("TextInput") {
            let bad = n.bindings.iter().filter(|&id| {
                binding(id).literal.is_some()
                    && native_tables::unsupported_field_type(p, &p.binding(id))
                        .is_some_and(|word| !(crate::COLOR_WELLS && word == "color"))
            });
            a.count_str("value.prop.type", bad.count(), true);
        }
        if clips.is_none() && sites::needs_clips(p, &n) {
            a.count_str("layout.clips-unlinked", 1, true);
        }
        // The scene clips a node on both axes or neither.
        if name == Some("ScrollView") || SELECT & LISTS != 0 && name == Some("List") {
            let [x, y] = sites::axes(clips, p, &n);
            if x != y {
                a.count_str("layout.overflow-axis", 1, true);
            }
        }
        let button_box = name == Some("Pressable") && sites::button_box(p, &n);
        #[cfg(not(exact_core_product))]
        if keeps_no_drags {
            if let Some(id) = native_tables::private_item(p, &n) {
                let key = "value.prop.dataTransfer";
                site(AdmissionSite::NodeBinding(node_id, id), key);
                a.count_str(key, 1, true);
            }
        }
        #[cfg(not(exact_core_no_std))]
        if uikit && native_tables::page_fits(p, &n) {
            if let Some(id) = pages::fixed_height(p, &n) {
                let key = "navigationDetent.page-height";
                site(NodeBinding(node_id, id), key);
                a.count_str(key, 1, true);
            }
        }
        handlers.inspect::<SELECT>(
            &handlers::Heard {
                id: node_id,
                node: &n,
                name,
                listening,
                player,
            },
            &opt_outs.mounts,
            &code_at,
            &mut a,
            &mut site,
        );
        if has_refreshing && !is_refresh_owner(n.node_type) && node_binds_refreshing(p, &n) {
            a.count_str("prop.refreshing-target", 1, true);
        }
        let kind = BoxKind {
            text,
            field: name == Some("TextInput"),
            image: name == Some("Image"),
            metadata: name == Some("Head"),
        };
        if button_box && links.product.is_some_and(|g| !g.buttons) {
            a.count_str("layout.button-frame-unlinked", 1, true);
        }
        let layout_parent = parent(&n);
        let direct_child =
            !kind.image || layout_parent.is_none_or(|id| parent(&p.node(id)).is_none());
        let (mut any_node_check, mut has_percent) = (false, false);
        let mut writers = [0u8; 3];
        sig.clear();
        for id in n.bindings.iter() {
            let s = slot(id);
            let (page, row) = (s / PAGE, pages[s / PAGE].indices[s % PAGE]);
            let checked = &pages[page].rows[row as usize];
            any_node_check |= checked.node_check;
            has_percent |= checked.percent_block_offset;
            if cache_boxes {
                sig.push((page * PAGE + usize::from(row)) as u32);
            }
            let rule = rules.by_index(checked.rule_idx).1;
            // A product without styles or host controls does not link these checks.
            if let Some(Lower::Paint(field)) = rule.filter(|_| styled || controls()) {
                let linked = |id, b: &_| {
                    rules.by_index(binding(id).rule_idx).1?;
                    opt_out(b)
                };
                if let Some(key) = sites::shadow_refusal::<SELECT>(
                    p,
                    index.as_ref(),
                    n,
                    (field, id),
                    text,
                    is_leaf(i),
                    filters,
                    styles.map(|s| s.parse),
                    &linked,
                ) {
                    site(NodeBinding(node_id, id), key);
                    a.count_str(key, 1, true);
                }
            }
            let style = rule.and_then(Lower::style);
            if const { links::positions(SELECT) }
                && style == Some(P::POSITION)
                && checked.literal.is_none()
            {
                if let Some(known) =
                    style_selection::Positions::of::<SELECT>(p, &p.binding(id), styles)
                {
                    let choices = choices.as_mut().unwrap();
                    choices.resize(i + 1, None);
                    choices[i] = Some(known);
                } else {
                    site(NodeBinding(node_id, id), "style-binding.computed");
                    refused_layout += 1;
                }
            }
            if let Some(i) = selected::single_writer(style) {
                writers[i] = writers[i].saturating_add(1);
            }
        }
        // A percentage offset needs the basis proved for this node's own parent.
        let summary = box_cache.inspect_or_cached(
            cache_boxes && !has_percent,
            kind,
            direct_child,
            &sig,
            |key| {
                duplicate_layout |=
                    regional_description && key == "style-binding.duplicate-computed";
                a.count_str(key, 1, true);
            },
            |kind, on_gap| {
                let mut offset_basis = None;
                let declarations = n.bindings.iter().map(|id| {
                    let checked = binding(id);
                    let (name, rule, _, _) = rules.by_index(checked.rule_idx);
                    let value = match checked.literal {
                        Some(translate::Binding::Style(_, v))
                        | Some(translate::Binding::Linked(_, v)) => Some(v),
                        _ => None,
                    };
                    BindingUse {
                        name,
                        computed: matches!(
                            rule,
                            Some(Lower::Style(_) | Lower::Paint(_) | Lower::PlaceholderColour)
                        )
                        .then_some(checked.literal.is_none()),
                        computed_block_offset: checked.percent_block_offset
                            && !offsets.as_mut().is_some_and(|(proof, parse, bases)| {
                                *offset_basis.get_or_insert_with(|| {
                                    let terminal =
                                        links.style_column == Some(StyleColumn::Terminal);
                                    (proof.covers)(bases, p, &n, *parse, terminal)
                                })
                            }),
                        style: rule.and_then(Lower::style).map(|p| (p, value)),
                        text: matches!(rule, Some(Lower::Property(support::Field::Text))),
                    }
                });
                BoxStyle::inspect(kind, direct_child, declarations, on_gap)
                    .summary(SELECT & VIEWPORT_MINIMA != 0)
            },
        );
        if children[i] == selected::VARIABLE_CHILDREN && summary.is_leaf() {
            match links.regions.and_then(|r| r.tree.paragraphs) {
                Some(walk) if n.node_type == NodeType::Text as u8 => paragraphs = Some(walk),
                _ => regions::reject(node_id, &mut a, &mut site),
            }
        }
        boxes.push(summary);
        if !any_node_check {
            continue;
        }
        #[cfg(not(exact_core_no_std))]
        let mut rotation = None;
        #[cfg(not(exact_core_no_std))]
        let painted_leaf = android_motion
            && is_leaf(i)
            && matches!(name, Some("Text" | "Image" | "View" | "Pressable"));
        #[cfg(not(exact_core_no_std))]
        let box_moves = || {
            painted_leaf
                || name == Some("View")
                    && !sites::own_window(p, &n)
                    && !sites::authored_scroller(p, &n)
        };
        #[cfg(not(exact_core_no_std))]
        let mut turns = || {
            painted_leaf
                || (matches!(name, Some("View" | "Pressable")) || sites::button(p, &n))
                    && sites::turns_whole(
                        p,
                        nested.get_or_insert_with(|| sites::inside(p)),
                        node_id,
                    )
        };
        for id in n.bindings.iter() {
            let checked = binding(id);
            if !checked.node_check {
                continue;
            }
            let b = p.binding(id);
            let (bname, rule, _, _) = rules.by_index(checked.rule_idx);
            let location = NodeBinding(node_id, id);
            let mut mark = |at, key: &str, count: bool| {
                site(at, key);
                a.count_str(key, usize::from(count), true);
            };
            if let Some(reason) =
                selected::style_refusal::<
                    SELECT,
                    { cfg!(any(not(exact_core_product), exact_vector_clips)) },
                >(p, &n, &b, rule.is_some(), host, links.windows_forms())
            {
                mark(location, reason, true);
            }
            let refused = match b.style_id() {
                Some(StyleId::FieldSizing | StyleId::Resize) => !sites::editor_sizing(p, &n, &b),
                #[cfg(exact_text_fit)]
                Some(StyleId::Fit) if apple || host == AdmissionHost::Gtk => {
                    let runs = |id| leaf(id) || runs::sized_runs(&opt_outs.mounts, id);
                    !sites::shrinks_lines(&opt_outs.mounts, node_id, &b, runs)
                        && !(apple && sites::shrinks_title(p, node_id))
                }
                #[cfg(exact_text_fit)]
                Some(StyleId::Fit) => !sites::shrinks_one_line(&opt_outs.mounts, node_id, &b, leaf),
                _ => false,
            };
            if refused && rule.is_some() {
                mark(location, &format!("value.{bname}"), true);
            }
            if checked.check_press_target
                && (name != Some("Text") || crate::has_press_action(p, &n))
            {
                mark(location, "value.style.press_haptic", true);
            }
            #[cfg(not(exact_core_no_std))]
            // The vector catalogue checks the lists on the elements of a drawing.
            if !sites::in_svg(&n)
                && (checked.refused_transition || checked.svg_transition && name != Some("Svg"))
            {
                mark(AdmissionSite::Binding(id), &format!("value.{bname}"), true);
            }
            if checked.reverse_scroll && matches!(name, Some("ScrollView" | "List")) {
                mark(location, ReverseScroll.key(), true);
            }
            if name != Some("View") && b.is_style(StyleId::BackgroundImage) {
                mark(location, "value.style.background_image", true);
            }
            #[cfg(not(exact_core_no_std))]
            if android_motion {
                let refusal = presentation::android_motion_refusal(p, &b, &mut turns, box_moves);
                if let Some(key) = refusal {
                    mark(AdmissionSite::Binding(id), key, true);
                }
            }
            #[cfg(not(exact_core_no_std))]
            if let Some(check) =
                rotations.filter(|_| (uikit || preview) && b.is_prop(PropId::TransformDragFor))
            {
                if let Some((at, key)) = match check.photo {
                    Some(photo) => {
                        photo(p, node_id).map(|(n, b)| (NodeBinding(n, b), "value.style.rotate"))
                    }
                    None => Some((location, "style.value-unlinked")),
                } {
                    mark(at, key, true);
                }
            }
            #[cfg(not(exact_core_no_std))]
            if rule.is_some()
                && presentation::rotates(&b)
                && rotations.zip(styles).is_some_and(|(check, unit)| {
                    !*rotation.get_or_insert_with(|| {
                        let calls = SELECT & links.property_mask & GUARD_CALLS != 0;
                        (check.node)(p, &n, host, unit.parse, calls)
                    })
                })
            {
                mark(location, &format!("value.{bname}"), true);
            }
            #[cfg(not(exact_core_no_std))]
            if b.is_style(StyleId::TransformOrigin)
                && !match host {
                    _ if links.windows_forms() => styles.is_some_and(|unit| {
                        crate::result_literals(p, b.expr).is_some_and(|values| {
                            values.iter().all(|v| (unit.parse)(p, &b, v).is_some())
                        })
                    }),
                    AdmissionHost::Gtk => b.direct_text(p).is_some(),
                    _ if apple || host == AndroidCanvas => styles
                        .and_then(|unit| unit.paint?.scale_origin)
                        .is_some_and(|check| check(p, &n, &b)),
                    _ => false,
                }
            {
                mark(location, "value.style.transform_origin", true);
            }
            // The label that paints the box of a run draws solid edges only.
            if cfg!(not(exact_core_product))
                && matches!(host, UIKit | AppKit)
                && rule
                    .and_then(Lower::style)
                    .is_some_and(|style| style.border_style_side().is_some())
                && !matches!(
                    b.direct_text(p),
                    Some("none" | "hidden" | "solid" | "inset")
                )
                && name == Some("Text")
                && runs::in_text(&opt_outs.mounts, &n)
            {
                mark(location, "value.style.border_style-run", true);
            }
            // A container declaration needs inherited invalidation on all its symbol descendants.
            if name != Some("Image")
                && matches!(
                    b.style_id(),
                    Some(
                        StyleId::SymbolRendering
                            | StyleId::SymbolPalette
                            | StyleId::SymbolEffect
                            | StyleId::SymbolScale
                            | StyleId::SymbolValue
                    )
                )
            {
                mark(location, &format!("value.{bname}"), true);
            }
            // Several nodes can share a binding. Report its missing link once.
            if let Some(key) = refused_axes.remove(&id) {
                if controls() {
                    mark(AdmissionSite::Binding(id), "style-binding.computed", false);
                    refused_layout += 1;
                } else {
                    mark(AdmissionSite::Binding(id), key, true);
                }
            }
            let overflow = b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY);
            if SELECT & BOUND_STYLE != 0
                && checked.computed
                && overflow
                && !clips
                    .and_then(|unit| unit.choice)
                    .is_some_and(|choice| choice(p, &n))
            {
                // A scroll view can be a cell even when no list binds its own axis.
                // Native frames omit the end padding the list adds at mount.
                let list_parent = || {
                    layout_parent.filter(|&id| p.node(id).node_type == vocab::NodeType::List as u8)
                };
                let invalid_list = if SELECT & links.property_mask & LISTS != 0 {
                    list_parent().is_some_and(|id| lists::cells::pads_rows(p, id))
                } else {
                    name == Some("List") || controls() && list_parent().is_some()
                };
                if invalid_list
                    || clips
                        .and_then(|unit| unit.horizontal_ports)
                        .is_none_or(|check| {
                            !horizontal_ports.get_or_insert_with(|| check(p, &children))[i]
                        })
                {
                    mark(location, "style-binding.computed", false);
                    refused_layout += 1;
                }
            }
            if const { SELECT & support::PLAIN_TEXT_NONE != 0 }
                && rule.is_some()
                && opt_out(&b) == Some(false)
                && !((uikit
                    || matches!(host, AppKit | AdmissionHost::AndroidCanvas)
                        && n.node_type == NodeType::View as u8)
                    && links.native.is_some_and(|n| n.selection_groups)
                    && selectable_group(p, node_id, &b, leaf)
                    && (p.node(node_id).node_type != NodeType::Text as u8
                        || runs::native_paragraph(
                            &opt_outs.mounts,
                            node_id,
                            host,
                            &mut glyph_sites,
                        )))
                // Both Linux presenters select a passive label directly, including its runs.
                && !(host == AdmissionHost::Gtk
                    && selection_binding(p, &b)
                    && n.node_type == NodeType::Text as u8
                    && !runs::in_text(&opt_outs.mounts, &n)
                    && !binds_focus_or_link(p, &n)
                    && (n.handlers.iter())
                        .all(|id| matches!(p.handler(id).event, E::Hover | E::Selectionchange)))
                && !((apple || host == AdmissionHost::AndroidCanvas)
                    && links.native.is_some_and(|n| n.selectable_paragraphs)
                    && selection_binding(p, &b)
                    && selectable_text::<SELECT>(p, node_id, host)
                    && (is_leaf(i)
                        || host == AdmissionHost::AndroidCanvas && crate::reads_runs(p, node_id)
                        || host == AppKit
                            && !split
                                .get_or_insert_with(|| runs::split_paragraphs(&opt_outs.mounts))
                                .contains(&node_id))
                    && runs::native_paragraph(&opt_outs.mounts, node_id, host, &mut glyph_sites))
            {
                mark(location, &format!("value.{bname}"), true);
            }
            if SELECT & BOUND_STYLE != 0 && checked.computed && b.kind == BindingKind::Style {
                let grid = style_selection::grid_binding(&b);
                let display = b.id == StyleId::Display as u16;
                let filter = SELECT & GUARD_CALLS != 0 && b.id == StyleId::Filter as u16;
                // The block reader checks its own narrower set of root guards and theme names
                // for a panel. A text takes any guard that its frame can read.
                if (display || filter)
                    && (checked.block_choice.is_none() || n.node_type == NodeType::Text as u8)
                    && ((checked.themed_display && in_region(n))
                        || !display_scope.is_some_and(|check| {
                            let key = (u128::from(filter) << 96)
                                | (u128::from(n.arm.map_or(u32::MAX, |a| a.0)) << 64)
                                | (u128::from(b.expr.offset) << 32)
                                | u128::from(b.expr.len);
                            let (idx, _) =
                                guard_checked.get_or_insert_with(key, || check(&mut scope, &n, &b));
                            *guard_checked.by_index(idx)
                        }))
                {
                    mark(location, "style-binding.computed", false);
                    refused_layout += 1;
                }
                if selected::single_writer(rule.and_then(Lower::style))
                    .is_some_and(|i| writers[i] > 1)
                {
                    mark(location, "style-binding.duplicate-computed", false);
                    duplicate_layout = true;
                }
                if grid {
                    // A wire binding may be shared by nodes in different arms.
                    scan.walk(&code_at(b.expr), |step| {
                        if step.op == Opcode::LoadSlot {
                            let owner = p.slot(SlotsId(step.args[0] as u32)).owner;
                            if owner.is_some_and(|id| {
                                !grid_guard.is_some_and(|check| check(p, n.arm, id))
                            }) {
                                mark(location, "style-binding.computed", false);
                                refused_layout += 1;
                            }
                        }
                    });
                }
            }
            if SELECT & links.property_mask & HIDDEN_TEXT != 0
                && visibility::declaration(&b)
                && !links.carries_visibility()
                && !hidden_content(node_id)
            {
                mark(
                    location,
                    &format!("value.{}", support::VISIBILITY_KEY),
                    true,
                );
            }
        }
    }
    for (ty, count) in node_counts.into_iter().enumerate().filter(|&(_, n)| n != 0) {
        a.count(ordinal("node", catalog::NODES, ty as u16), count, true);
    }
    a.count_str("nodes.arm", arm_nodes, true);
    #[cfg(not(any(exact_core_product, exact_core_no_std)))]
    events::swipe_haptics(p, host, &mut a, &mut site);
    if !theme::contextual(links) {
        a.count_str("nodes.surface", surface_nodes, true);
    }
    let node = |i: usize| p.node(NodesId(i as u32));
    let layout_parent = |i| parent(&node(i)).map(|n| n.0 as usize);
    let choices = choices.as_deref().unwrap_or_default();
    let zero_minima = style_selection::positioned_gaps::<SELECT>(
        choices,
        p,
        links,
        &boxes,
        &children,
        layout_parent,
        |key| a.count_str(key, 1, true),
    );
    #[cfg(exact_core_no_std)]
    let fixed = false;
    unlinked::paint_order::<SELECT>(p, links, missing_stacking, fixed, &mut a);
    style_selection::solver_gaps(
        |i| choices.get(i).copied().flatten().map(|c| c.mask),
        p,
        styles,
        &boxes,
        layout_parent,
        |key| a.count_str(key, 1, true),
    );
    if let Some(walk) = paragraphs {
        walk(p, &mut a, &mut site);
    }
    // The loop above has checked an image among the runs of a paragraph.
    let placed = |i| {
        matches!(host, UIKit | AppKit | AdmissionHost::Gtk)
            && node(i).node_type == vocab::NodeType::Image as u8
    };
    tree_gaps(
        &boxes,
        |i| node(i).parent.filter(|_| !placed(i)).map(|n| n.0 as usize),
        |key| a.count_str(key, 1, true),
    );
    support(&mut a, duplicate_layout);
    if let Some(check) = block_guard.filter(|_| has_block) {
        let choice = |id| binding(id).block_choice;
        check(p, &choice, links.style_column, &mut |id| {
            site(AdmissionSite::Binding(id), "style-binding.computed");
            refused_layout += 1;
        });
    }
    // Count unproved bindings and panels even when host controls supply the style rows.
    a.count_str("style-binding.computed", refused_layout, false);
    unlinked::window_slots::<SELECT>(p, links, &mut a, &mut site);
    // Only unproved children count as missing. The generator also needs the proved uses.
    a.count_str(POSITIONED_VIEWPORT_GEOMETRY, zero_minima, true);
    if let Some((proof, _, bases)) = offsets {
        (proof.record)(bases, &mut a);
    }
    if let Some(columns) = links.selected_columns::<SELECT>() {
        (columns.admit)(p, &mut a);
    }
    #[cfg(any(exact_native, not(exact_core_no_std)))]
    let sheet_host = if uikit { UIKit } else { host };
    #[cfg(exact_native)]
    if let Some(native) = links.native.filter(|_| native_required != 0) {
        native.admit(p, sheet_host, &mut a);
    }
    #[cfg(not(any(exact_core_no_std, all(exact_native, exact_core_product))))]
    if words {
        native_tables::check_dialog_bindings(p, sheet_host, &mut a, &mut site);
    }
    unlinked::evaluator::<SELECT>(p, links, &code_counts, code_at, &mut a);
    let mut admission = state::delivered::admitted::<SELECT>(p, &links, a);
    if regions::LIVE_OPTIONS {
        regions::check_options(&opt_outs.mounts, &mut admission, &mut site);
    }
    Ok(admission)
}
