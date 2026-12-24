use crate::{plan::Plan, projection::Page};
use exact_kernel_style::PropId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Policy {
    in_editors: Vec<String>,
    repeat: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    when_hidden: Vec<String>,
}

pub(crate) fn read(manifest: &serde_json::Value, plan: &Plan) -> Result<Option<Policy>, String> {
    let Some(value) = manifest.get("web_shortcuts") else {
        return Ok(None);
    };
    let policy: Policy = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    let uses = crate::plan::has_prop(plan.view_bindings(), PropId::AccessibilityKeyShortcuts);
    Ok(uses.then_some(policy))
}

pub(crate) fn publish(policy: &Policy, plan: &Plan, page: &mut Page) {
    let modal_keys = crate::events::modal_keys(plan);
    let flags = crate::sanitize::escape_inline_script(&serde_json::to_string(policy).unwrap());
    let source =
        crate::routes::select_template(include_str!("shortcuts.js"), "modal-keys", modal_keys);
    page.run_once(&format!("{{const policy={flags};{source}}}"));
}
