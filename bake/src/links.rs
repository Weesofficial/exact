//! The verified https links an app claims, as the compatibility identity records them (LLP 1038 D8).
use serde_json::{json, Map, Value};

type LinkScope = (String, Vec<String>, Vec<String>);

fn sorted_strings(value: Option<&Value>) -> Vec<String> {
    let mut items: Vec<String> = value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    items.sort();
    items
}

fn normalize_origin(origin: &str) -> String {
    let lower = origin.trim().to_ascii_lowercase();
    lower
        .strip_suffix(":443")
        .unwrap_or(&lower)
        .trim_end_matches('/')
        .to_owned()
}

fn canonical_link_scopes(json: &Value) -> Option<Vec<LinkScope>> {
    let scopes = json.get("link_scopes")?.as_array()?;
    let mut out: Vec<LinkScope> = scopes
        .iter()
        .filter_map(|entry| {
            let origin = normalize_origin(entry.get("origin")?.as_str()?);
            let prefixes = sorted_strings(entry.get("pathPrefixes"));
            let paths = sorted_strings(entry.get("paths"));
            Some((origin, prefixes, paths))
        })
        .collect();
    out.sort();
    Some(out)
}

fn canonical_android_app_links(json: &Value) -> Vec<Value> {
    let mut entries: Vec<LinkScope> = json
        .pointer("/host/android/appLinks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let host = entry.get("host")?.as_str()?.trim().to_ascii_lowercase();
            let prefixes = sorted_strings(entry.get("pathPrefixes"));
            let paths = sorted_strings(entry.get("paths"));
            Some((host, prefixes, paths))
        })
        .collect();
    entries.sort();
    entries
        .into_iter()
        .map(|(host, prefixes, paths)| {
            json!({ "host": host, "pathPrefixes": prefixes, "paths": paths })
        })
        .collect()
}

/// The link claims a binary bakes in (LLP 1038 D8, amended 2026-12-02): on Apple the claimed
/// origins, which the entitlements sign as `applinks:` (a path change alone moves only the
/// origin's AASA file); on Android the origins and claimed path matchers from `handle_links:
/// "preferred"` (`scope` or `link_scopes`) and/or `host.android.appLinks`, which its manifest
/// intent filters carry.
pub(crate) fn claims(json: &Value, platform: &str) -> Option<Value> {
    let preferred = json.get("handle_links").and_then(Value::as_str) == Some("preferred");
    let link_scopes = preferred.then(|| canonical_link_scopes(json)).flatten();
    let origins: Vec<Value> = if let Some(scopes) = &link_scopes {
        scopes.iter().map(|(o, _, _)| json!(o)).collect()
    } else if preferred {
        std::iter::once(json.pointer("/app/origin"))
            .chain(
                json.get("scope_extensions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|e| e.get("origin")),
            )
            .flatten()
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    match platform {
        "macos" | "ios" if preferred => Some(json!({ "origins": origins })),
        "android" => {
            let app_links = canonical_android_app_links(json);
            if !preferred && app_links.is_empty() {
                return None;
            }
            let mut map = Map::new();
            if let Some(scopes) = link_scopes {
                map.insert(
                    "linkScopes".into(),
                    Value::Array(
                        scopes
                            .into_iter()
                            .map(|(origin, prefixes, paths)| {
                                json!({
                                    "origin": origin,
                                    "pathPrefixes": prefixes,
                                    "paths": paths,
                                })
                            })
                            .collect(),
                    ),
                );
            } else if preferred {
                map.insert("origins".into(), Value::Array(origins));
                map.insert(
                    "scope".into(),
                    json.get("scope").cloned().unwrap_or(Value::Null),
                );
                map.insert(
                    "startUrl".into(),
                    json.get("start_url").cloned().unwrap_or(Value::Null),
                );
            }
            if !app_links.is_empty() {
                map.insert("appLinks".into(), Value::Array(app_links));
            }
            Some(Value::Object(map))
        }
        _ => None,
    }
}
