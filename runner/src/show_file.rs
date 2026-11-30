//! `showFile(path, title=)` (LLP 1069.012): preview an `app:/` file in the
//! platform's viewer (Quick Look on Apple, `ACTION_VIEW` via `Files` on Android,
//! `Launcher.LaunchFileAsync` on Windows, passive inline MIME tab or download
//! on Web; refused `unavailable` on tvOS, Linux, and Terminal).
//!
//! One rule on every host, matching `share` (LLP 1069.003): validate `path` as
//! a plain `app:/` file behind the app's `fs.read` grant, refuse bad data or
//! missing grants into the journal (`showFile: refused: <reason>`), hold under
//! the agent (`tap @t closed|cancel`), or present on the host. Outcome is a
//! journal line only (LLP 1069.012 D2).

use crate::json::{field_bool, field_num, field_str, quote};
use crate::{DataSource, Runner};
use exact_kernel::ViewId;
use exact_plan::Value;

/// Checked `showFile(path, title=)` request.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowFile {
    /// Plain `app:/` path behind the app's `fs.read` grant.
    pub path: String,
    /// Display title for preview chrome (explicit non-empty `title=`, else basename).
    pub title: String,
}

/// What a host's arm does with a `showFile` command.
#[derive(Clone, Debug, PartialEq)]
pub enum Arm {
    /// Refused into the journal (`showFile: refused: <reason>`).
    Refused(String),
    /// Held for the agent under this ticket (`tap @t closed|cancel`).
    Held(u64),
    /// Open the platform file preview; the host journals the outcome.
    Present(ShowFile),
}

/// Basename of an `app:/` path (last `/`-separated segment).
pub fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl ShowFile {
    /// Lowered bytecode arguments `(path, title)`, with `none` for an absent `title=`.
    pub fn from_args(args: &[Value]) -> Result<ShowFile, String> {
        if args.is_empty() || args.len() > 2 {
            return Err("takes path and optional title=".into());
        }
        let path = match &args[0] {
            s @ exact_plan::str_value!() => s.text().to_string(),
            Value::Option(Some(v)) if v.is_str() => v.text().to_string(),
            _ => return Err("path must be a string".into()),
        };
        let title = match args.get(1) {
            None | Some(Value::Option(None)) => None,
            Some(s @ exact_plan::str_value!()) => Some(s.text().to_string()),
            Some(Value::Option(Some(v))) if v.is_str() => Some(v.text().to_string()),
            Some(_) => return Err("title= must be a string".into()),
        };
        Ok(Self::resolve(path, title))
    }

    /// Host JSON request `{"path":…,"title":…}`.
    pub fn from_json(json: &str) -> Result<ShowFile, String> {
        let Some(path) = field_str(json, "path") else {
            return Err("path must be a string".into());
        };
        let title = field_str(json, "title");
        Ok(Self::resolve(path, title))
    }

    fn resolve(path: String, title: Option<String>) -> ShowFile {
        let title = match title {
            Some(t) if !t.is_empty() => t,
            _ => basename(&path).to_string(),
        };
        ShowFile { path, title }
    }

    /// Hold inspection summary `{"path":…,"title":…,"anchor":…}`.
    pub fn summary(&self, anchor: Option<ViewId>) -> String {
        let mut s = String::from("{\"path\":");
        quote(&self.path, &mut s);
        s.push_str(",\"title\":");
        quote(&self.title, &mut s);
        match anchor {
            Some(id) => s.push_str(&format!(",\"anchor\":{id}}}")),
            None => s.push_str(",\"anchor\":null}"),
        }
        s
    }
}

/// Evaluate `showFile` under one rule on every host (LLP 1069.012 D1–D3).
pub fn arm<D: DataSource>(
    runner: &mut Runner<D>,
    req: Result<ShowFile, String>,
    source: Option<ViewId>,
    agent: bool,
    available: bool,
) -> Arm {
    let refuse = |runner: &mut Runner<D>, reason: String| {
        runner.log(format!("showFile: refused: {reason}"));
        Arm::Refused(reason)
    };
    let req = match req {
        Ok(req) => req,
        Err(reason) => return refuse(runner, reason),
    };
    if let Err(reason) = crate::transfer::app_file(runner, &req.path) {
        return refuse(runner, reason);
    }
    if agent {
        let summary = req.summary(source);
        return Arm::Held(runner.hold("showFile", None, &summary, &["closed"], false));
    }
    if !available {
        return refuse(runner, "unavailable".into());
    }
    Arm::Present(req)
}

/// [`arm`] for JSON-bridged hosts (web wasm glue, Apple `ExactKit`):
/// `{"command":"showFile","path":…,"title":…,"source":N,"agent":bool,"present":bool,"available":bool}`.
/// Reply is `{"refused":"…"}`, `{"ticket":N}`, or `{"present":true,"path":"…","title":"…","ticket"?:N}`.
pub fn request<D: DataSource>(runner: &mut Runner<D>, json: &str) -> String {
    let source = field_num(json, "source")
        .filter(|n| *n >= 0.0 && *n <= u32::MAX as f64 && *n == n.trunc())
        .map(|n| n as ViewId);
    let agent = field_bool(json, "agent");
    let shown = agent && field_bool(json, "present");
    let available = !json.contains("\"available\":false");
    match arm(
        runner,
        ShowFile::from_json(json),
        source,
        agent && !shown,
        available,
    ) {
        Arm::Refused(reason) => {
            let mut s = String::from("{\"refused\":");
            quote(&reason, &mut s);
            s.push('}');
            s
        }
        Arm::Held(ticket) => format!("{{\"ticket\":{ticket}}}"),
        Arm::Present(req) => {
            let mut s = String::from("{");
            if shown {
                let ticket =
                    runner.hold("showFile", None, &req.summary(source), &["closed"], false);
                s.push_str(&format!("\"ticket\":{ticket},"));
            }
            s.push_str("\"present\":true,\"path\":");
            quote(&req.path, &mut s);
            s.push_str(",\"title\":");
            quote(&req.title, &mut s);
            s.push('}');
            s
        }
    }
}

/// Journal line for an answered `showFile` hold (`tap @t closed|cancel`).
pub(crate) fn answered<D: DataSource>(runner: &mut Runner<D>, choice: &str, refused: Option<&str>) {
    runner.log(match (choice, refused) {
        ("closed", _) => "showFile: closed".to_owned(),
        (_, Some(reason)) => format!("showFile: refused: {reason}"),
        _ => "showFile: dismissed".to_owned(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_basename_and_explicit_title() {
        let a = ShowFile::from_args(&[Value::str("app:/cache/sent/plan.pdf"), Value::Option(None)])
            .unwrap();
        assert_eq!(a.path, "app:/cache/sent/plan.pdf");
        assert_eq!(a.title, "plan.pdf");

        let b = ShowFile::from_args(&[
            Value::str("app:/cache/sent/plan.pdf"),
            Value::str("Q4 Plan"),
        ])
        .unwrap();
        assert_eq!(b.title, "Q4 Plan");

        let c = ShowFile::from_args(&[Value::str("app:/data/notes.txt"), Value::str("")]).unwrap();
        assert_eq!(c.title, "notes.txt");

        assert!(ShowFile::from_args(&[]).is_err());
        assert!(ShowFile::from_args(&[Value::Number(1.0)]).is_err());
        assert!(ShowFile::from_args(&[Value::str("app:/data/a.txt"), Value::Number(2.0)]).is_err());
    }
}
