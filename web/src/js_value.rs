//! Plan values as JavaScript source.
use super::Checked;
use exact_plan::Value;

/// Write a JavaScript argument or field list without staging the rendered items.
pub(crate) fn comma(items: impl IntoIterator<Item = impl std::fmt::Display>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (index, item) in items.into_iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write!(out, "{item}").unwrap();
    }
    out
}

pub(crate) fn quote(s: &str) -> String {
    crate::sanitize::escape_inline_script(&serde_json::to_string(s).unwrap())
}

pub(crate) fn js_value(v: &Value) -> Option<String> {
    script_value::<false>(v).ok()
}

// Placeholders keep JSON number and string spellings. Folded derives use
// JavaScript number spelling and preserve negative zero.
pub(super) fn script_value<const PLACEHOLDER: bool>(v: &Value) -> Checked<String> {
    let mut out = String::new();
    push_js_value::<PLACEHOLDER>(v, &mut out)?;
    Ok(out)
}

fn push_js_value<const PLACEHOLDER: bool>(v: &Value, out: &mut String) -> Checked<()> {
    match v {
        Value::Unit => out.push_str("undefined"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) if !n.is_finite() => {
            return Err("resource placeholder needs finite numbers".into())
        }
        Value::Number(n) if PLACEHOLDER => {
            out.push_str(&serde_json::to_string(n).map_err(|e| e.to_string())?)
        }
        Value::Number(n) => out.push_str(&exact_plan::bytecode::js_number(*n)),
        exact_plan::str_value!()
            if PLACEHOLDER || v.text().contains(['<', '>', '\u{2028}', '\u{2029}']) =>
        {
            out.push_str(&quote(v.text()));
        }
        exact_plan::str_value!() => exact_plan::value::quote_json(v.text(), out),
        Value::Option(None) => out.push_str("null"),
        Value::Option(Some(inner)) => return push_js_value::<PLACEHOLDER>(inner, out),
        Value::List(items) | Value::Record(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                push_js_value::<PLACEHOLDER>(item, out)?;
            }
            out.push(']');
        }
    }
    Ok(())
}
