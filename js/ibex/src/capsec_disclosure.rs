//! The disclosure check for `exact:secrets` (LLP 1172.009.000 §3): a net for mistakes, not a
//! proof. Part of a key, or a key in another encoding, still gets through.
//!
//! - A call records each value it reads or writes. A JSON array, object or string records each
//!   of its strings and object keys of [`MIN_FOUND_CHARS`] or more characters, and any other
//!   value records itself when it is that long. Shorter strings, and numbers and booleans
//!   inside JSON, are not found.
//! - Before delivery, an answer's strings, its console lines and its failure detail are
//!   searched for a recorded string and for its JSON-escaped form, which the kept text itself
//!   and a quoted copy hold. A fault's text already went through [`one_line`], so the search
//!   puts both sides through it. It escapes each character alone, and its own output not
//!   again, so whatever the text held before is still found.
//! - A call that fails delivers only its failure. Its console lines are dropped, so they are
//!   not searched.
//! - A refusal names the secret and the boundary and never quotes the value. A debug build
//!   also names where the string lies in the value, as `[0].issuer`, with `*` for a key that
//!   is itself recorded. A release must not show property names, which can be personal too.

use crate::faults::one_line;
use exact_js_api::RuntimeFault;
use exact_js_value::json::{self, Json};
use exact_plan::Value;
use std::sync::Mutex;

/// The shortest string the check finds, in characters.
pub const MIN_FOUND_CHARS: usize = 8;

/// The values of one name that the check looks for: the newest and seven before it, because an
/// actor can renew a token for as long as the app runs. The grants limit the names.
const KEPT_VALUES: usize = 8;

/// A value and its strings that the check finds.
struct Known {
    name: String,
    value: String,
    found: Vec<Found>,
}

struct Found {
    /// The string and its JSON-escaped form, each as [`one_line`] writes it.
    forms: [String; 2],
    path: String,
}

/// Whether the check finds `text`.
fn found(text: &str) -> bool {
    text.chars().count() >= MIN_FOUND_CHARS
}

/// The values that the running call or the actor read or wrote, oldest first.
#[derive(Default)]
pub(crate) struct Disclosure(Mutex<Vec<Known>>);

impl Disclosure {
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Record `value`, which the call read from or wrote to `name`, unless it holds no string
    /// that the check finds. Such a value would push out one that does.
    pub(crate) fn record(&self, name: &str, value: &str) {
        let mut records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let same = |known: &Known| known.name == name && known.value == value;
        if let Some(at) = records.iter().position(same) {
            records[at..].rotate_left(1);
            return;
        }
        let mut texts = Vec::new();
        match json::parse(value.as_bytes()) {
            Ok(parsed @ (Json::Array(_) | Json::Object(_) | Json::String(_))) => {
                leaves(&parsed, &mut String::new(), &mut texts)
            }
            _ => texts.push((value.to_owned(), String::new())),
        }
        let texts = texts.into_iter().filter(|(text, _)| found(text));
        let found = texts.map(|(text, path)| {
            let quoted = Json::String(text.clone()).text();
            Found {
                forms: [&text, &quoted[1..quoted.len() - 1]].map(one_line),
                path,
            }
        });
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            return;
        }
        let same_name = |known: &&Known| known.name == name;
        if records.iter().filter(same_name).count() == KEPT_VALUES {
            let oldest = records.iter().position(|known| known.name == name);
            records.remove(oldest.unwrap());
        }
        records.push(Known {
            name: name.to_owned(),
            value: value.to_owned(),
            found,
        });
    }

    /// Why an outcome, given as its plan bytes and console lines or its fault, must not be
    /// delivered.
    pub(crate) fn refuse(
        &self,
        outcome: Result<(&[u8], &[String]), &RuntimeFault>,
    ) -> Option<RuntimeFault> {
        let records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if records.is_empty() {
            return None;
        }
        match outcome {
            Ok((bytes, console)) => {
                let Ok(value) = Value::from_bytes(bytes) else {
                    let why = "the answer cannot be searched for kept secrets, so it was not \
                               delivered";
                    return Some(RuntimeFault::runtime_error(why));
                };
                let mut strings = Vec::new();
                strings_in(&value, &mut strings);
                search(&records, strings, "the answer").or_else(|| {
                    let lines = console.iter().map(String::as_str);
                    search(&records, lines, "a console line")
                })
            }
            Err(fault) => search(&records, [detail(fault).as_str()], "a failure detail"),
        }
    }
}

fn leaves(value: &Json, path: &mut String, out: &mut Vec<(String, String)>) {
    match value {
        Json::String(text) => out.push((text.clone(), path.clone())),
        Json::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let len = path.len();
                path.push_str(&format!("[{index}]"));
                leaves(item, path, out);
                path.truncate(len);
            }
        }
        Json::Object(members) => {
            for (key, item) in members.iter() {
                let len = path.len();
                path.push('.');
                if found(key) {
                    path.push('*');
                    out.push((key.clone(), path.clone()));
                } else {
                    path.push_str(key);
                }
                leaves(item, path, out);
                path.truncate(len);
            }
        }
        Json::Null | Json::Bool(_) | Json::Number(_) => {}
    }
}

fn strings_in<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    if let Some(text) = value.as_str() {
        out.push(text);
        return;
    }
    match value {
        Value::Option(Some(inner)) => strings_in(inner, out),
        Value::List(items) | Value::Record(items) => {
            for item in items.iter() {
                strings_in(item, out);
            }
        }
        _ => {}
    }
}

fn search<'a>(
    records: &[Known],
    texts: impl IntoIterator<Item = &'a str>,
    boundary: &str,
) -> Option<RuntimeFault> {
    let mut texts = texts.into_iter().map(one_line);
    let (name, found) = texts.find_map(|text| {
        let holds = |f: &&Found| f.forms.iter().any(|form| text.contains(form));
        let mut known = records.iter();
        known.find_map(|known| Some((&known.name, known.found.iter().find(holds)?)))
    })?;
    Some(refusal(name, found, boundary))
}

fn detail(fault: &RuntimeFault) -> String {
    match fault {
        RuntimeFault::ForbiddenGlobal { name } | RuntimeFault::UnknownExport { name } => {
            name.clone()
        }
        RuntimeFault::UnsettledMicrotask { detail }
        | RuntimeFault::InvalidBytecode { detail }
        | RuntimeFault::BadArguments { detail } => detail.clone(),
        RuntimeFault::RuntimeError {
            detail,
            source_code,
        } => format!("{detail} {}", source_code.as_deref().unwrap_or_default()),
        RuntimeFault::EngineRetired { prior_fault } => prior_fault.clone(),
        RuntimeFault::MemoryLimitExceeded { .. } | RuntimeFault::TurnTimeout { .. } => {
            String::new()
        }
    }
}

fn refusal(name: &str, found: &Found, boundary: &str) -> RuntimeFault {
    let mut detail =
        format!("{boundary} holds part of the kept secret `{name}`, so it was not delivered");
    if cfg!(debug_assertions) && !found.path.is_empty() {
        detail.push_str(&format!(" (at `{}` in the value)", found.path));
    }
    RuntimeFault::runtime_error(detail)
}

#[cfg(test)]
#[path = "capsec_disclosure_tests.rs"]
mod tests;
