use contract::SourceMap;
use exact_diag::{Applicability, Diagnostic, Fix, Range};
use exact_js_ts_build::{calls, PublicEnv, Reservations};
use exact_plan::Plan;
use std::{fs, path::Path};

/// Refuse unbound app calls and loose sidecars on collection builds.
pub(super) fn admit_origin(plan: &Plan, map: &SourceMap) -> super::Result<()> {
    let refusal = |reason: String, remedy: &str, range: Option<Range>| {
        let mut finding =
            Diagnostic::new(crate::failure::CHECK_FAILED, format!("{reason} {remedy}"))
                .lost("No Apple app was built.")
                .fix(Fix::command(
                    remedy,
                    Applicability::None,
                    ["exact", "check", "ios"],
                ));
        finding.range = range.or_else(|| super::origin::collection_declaration_range(map));
        finding
    };
    let mut findings = Vec::new();
    for name in exact_core_plan::app_source_names(plan) {
        let range = map.collection_call(name).map(|(file, text, range)| {
            Range::in_text(file.to_string_lossy(), text, range.start, range.end)
        });
        findings.push(refusal(
            format!("The app source `{name}` needs `app.ibc`."),
            &format!("For an iOS account collection, export `{name}` from `app.ts` beside `app.contract`. For a local collection, remove the call."),
            range,
        ));
    }
    if map.compiled_app_root().join("app.ibc").is_file() {
        findings.push(refusal(
            "An iOS collection cannot use a loose `app.ibc`.".into(),
            "Remove `app.ibc` or build without an origin collection.",
            None,
        ));
    }
    if findings.is_empty() {
        Ok(())
    } else {
        Err(super::Failure::Findings(findings))
    }
}

/// Hold the grants that the bytecode carries to the rules of `exact:secrets`, because they alone
/// select the store. A precompiled module can be older than the names that `app.json` and the
/// plan reserve now, and `app.ts` can import a file that the check of the Contract does not read.
/// `host` names the platform in a refusal of a presence policy.
pub fn admit_kept(
    host: &str,
    bytes: &[u8],
    reserved: &Reservations,
) -> Result<(), String> {
    let kept = &exact_js_ibex::secret_grants(bytes).unwrap_or_default();
    return_if!(kept.is_empty() => Ok(()));
    let names = kept
        .iter()
        .filter_map(|line| line.split_whitespace().nth(1));
    reserved
        .admit(kept, (), names.map(|name| (name.to_owned(), ())))
        .map_err(|refusal| refusal.message)?;
    exact_js_ts_build::unapplied_policy(host, kept).map_or(Ok(()), Err)
}

/// Both Apple account workers return one complete in-memory response per request.
pub fn admit_account_actor(dir: &Path, bytes: &[u8], actor: &[String]) -> Result<(), String> {
    reject_if!(super::app_secrets(Some(bytes)) =>
        "An account dataActor cannot load `exact:secrets`. The account keeps the login and adds it to requests of exact:http. Remove the import.");
    if super::app_socket(Some(bytes), actor) {
        return Err(
            "An account dataActor cannot use WebSocket. Use exact:http or a declared HTTP source."
                .into(),
        );
    }
    if super::app_upload(Some(bytes))
        || super::app_download(Some(bytes))
        || calls::imports_reader(dir)
    {
        return Err("An account dataActor cannot stream a response with exact:fetch or transfer files. Use fetch from exact:http with an in-memory body.".into());
    }
    Ok(())
}

/// Select one byte stream for both the delivery manifest and the installed carrier.
pub fn resolve(
    dir: &Path,
    plan: &Plan,
    map: &SourceMap,
    development: bool,
    resident: bool,
) -> Result<Option<Vec<u8>>, String> {
    // Only an account collection can supply app sources on iOS.
    let store = exact_js_ts_build::secret_store("ios", map.collection_source().is_some());
    let sidecar = dir.join("app.ibc");
    let mut sources = exact_core_plan::app_sources(plan);
    let own = if resident {
        Vec::new()
    } else {
        super::app_code::sources(dir)?
    };
    sources.retain(|source| !own.contains(source));
    let authored = !resident && dir.join("app.ts").is_file();
    let manifest = map.admitted_manifest().map(|(m, _)| m);
    let actor = manifest.map_or_else(Vec::new, |m| m.data_actor());
    // The account door keeps its own secrets. `exact:secrets` keeps the other names.
    let reserved = || -> Result<_, String> {
        let auth = manifest.map(|m| m.auth()).transpose()?.flatten();
        Ok(Reservations {
            auth: auth.map(|auth| auth.secret),
            headers: exact_core_plan::secret_header_names(plan),
        })
    };
    if authored && !sources.is_empty() {
        let declarations = map
            .publication_declarations_excluding(plan, true, false, &own)?
            .ok_or("missing TypeScript declarations for app.ts")?;
        let mut expected =
            exact_core_plan::app_sources(declarations.widget_sources.as_ref().unwrap_or(plan));
        expected.retain(|source| !own.contains(source));
        let mut env = PublicEnv::for_app(map.app_settings()?, map.api_bases().keys().cloned());
        if map
            .admitted_manifest()
            .is_some_and(|(m, _)| m.json.pointer("/share_target/handle").is_some())
        {
            env.include_reads(dir, "share.ts")
                .map_err(|e| format!("share.ts: {e}"))?;
        }
        let reserved = reserved()?;
        let direct_surface = if super::app_code::file(dir).is_some() {
            let inspected = super::app_code::direct::inspect(dir)?;
            Some(exact_js_ts_build::direct::DirectSurface {
                tables: inspected.tables,
                functions: inspected.functions,
            })
        } else {
            None
        };
        let bytes = calls::compile_app_with_direct(
            dir,
            &declarations.text,
            &expected,
            !development,
            &env,
            &actor,
            &reserved,
            direct_surface.as_ref(),
        )?;
        admit_kept(store, &bytes, &reserved).map_err(|why| format!("app.ts: {why}"))?;
        if map.collection_source().is_some() && !actor.is_empty() {
            admit_account_actor(dir, &bytes, &actor)?;
        }
        return Ok(Some(bytes));
    }
    if !authored && (!sources.is_empty() || own.is_empty()) && sidecar.is_file() {
        let bytes = fs::read(&sidecar).map_err(|e| format!("read {}: {e}", sidecar.display()))?;
        admit_kept(store, &bytes, &reserved()?)
            .map_err(|why| format!("app.ibc keeps a secret this app cannot give it. {why}"))?;
        return Ok(Some(bytes));
    }
    if !sources.is_empty() && !(development && resident) {
        let flavor = if development {
            "standalone development"
        } else {
            "release"
        };
        return Err(format!("iOS {flavor} cannot answer app-source calls from {}. Supply app.ts or precompiled app.ibc beside app.contract.", sources.join(", ")));
    }
    Ok(None)
}

#[cfg(test)]
#[path = "app_bytecode_tests.rs"]
mod tests;
