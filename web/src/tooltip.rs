use crate::{plan::Plan, projection::Page, routes::select_template};
use exact_kernel_style::PropId;

pub(crate) fn has_interest(plan: &Plan) -> bool {
    crate::plan::has_prop(plan.view_bindings(), PropId::Interestfor)
}

pub(crate) fn publish(plan: &Plan, page: &mut Page) {
    let settings = plan.facts.tooltips;
    let interest = has_interest(plan);
    if !interest && !page.tooltip {
        return;
    }
    let rules = &mut *plan.facts.part_rules.borrow_mut();
    let tip = if interest {
        ":is([role=tooltip][popover=manual],[data-exact-hint])"
    } else {
        "[role=tooltip][popover=manual]"
    };
    rules.insert(format!("{tip}:popover-open{{position:fixed;inset:auto;margin:0;pointer-events:none;max-height:100vh;box-sizing:border-box}}:where({tip}:popover-open){{width:max-content;max-width:100vw;white-space:normal;overflow-wrap:anywhere}}"));
    if settings.show_shortcuts {
        rules.insert("[role=tooltip][data-tooltip-shortcut]::after{content:attr(data-tooltip-shortcut);margin-inline-start:.5em;white-space:nowrap}".into());
    }
    let source = select_template(include_str!("tooltip.js"), "interest", interest);
    let source = select_template(&source, "chord", settings.show_shortcuts);
    let source = select_template(&source, "drag", settings.ignore_drags);
    let source = select_template(&source, "background", settings.dismiss_on_background_move);
    let source = select_template(&source, "keydown", settings.dismiss_on_keydown);
    let source = select_template(
        &source,
        "below",
        matches!(settings.placement, contract::TooltipPlacement::Below),
    );
    let source = select_template(&source, "follow", settings.follow_on_resize);
    let source = select_template(&source, "center", settings.pointer_center_max_width > 0);
    let source = source
        .replace(
            "/*focus*/180",
            &settings.focus_delay_ms.unwrap_or(180).to_string(),
        )
        .replace(
            "/*hover*/380",
            &settings.hover_delay_ms.unwrap_or(380).to_string(),
        )
        .replace(
            "/*centerWidth*/0",
            &settings.pointer_center_max_width.to_string(),
        );
    page.run_once(&source.replace("/*inset*/0", &settings.viewport_inset.to_string()));
}
