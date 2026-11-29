//! `exact-web-js js <app.contract | app.plan> -o <dir>` — the JS target's
//! compiler backend: a plan (compiled here, or a baked `app.plan` from
//! `host/web/build.mjs`, whose resources carry their build-time answers)
//! becomes `app.js` (an ES module over `rt.js`) and `app.css` (the static
//! rows, as the live web host's CSS); a Contract's plan is written beside
//! them as `app.plan`.
//!
//! It lives beside the web host rather than in `contract`'s CLI because it
//! reuses the host's element and CSS rules (`exact_web::host::template`),
//! and `exact-web` already depends on `contract`.

#[cfg(test)]
mod aria_tests;
mod base_scale;
#[cfg(test)]
mod base_scale_tests;
#[cfg(test)]
mod budget_tests;
mod calls;
mod canvas;
mod code;
mod emit;
#[cfg(test)]
mod emit_tests;
mod events;
#[cfg(test)]
mod events_tests;
mod faces;
mod facts;
mod hoist;
#[cfg(test)]
mod input_tests;
mod inspect;
#[cfg(test)]
mod inspect_tests;
#[cfg(test)]
mod lower_tests;
mod measures;
#[cfg(test)]
mod measures_tests;
mod modes;
#[cfg(test)]
mod modes_tests;
#[cfg(test)]
mod module_tests;
#[cfg(test)]
mod navigation_tests;
#[cfg(test)]
mod owned_tests;
mod paint;
#[cfg(test)]
mod paint_tests;
mod presence;
#[cfg(test)]
mod presence_tests;
#[cfg(test)]
mod reader_tests;
mod reads;
mod safe_area;
mod sized;
mod style;
mod svg_lengths;
mod symbols;
mod timelines;

use std::process::ExitCode;

/// An empty directory `<name>-<pid>` under the temp dir, removed when dropped.
#[cfg(test)]
struct TestDir(std::path::PathBuf);

#[cfg(test)]
impl TestDir {
    fn new(name: &str) -> TestDir {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
impl std::ops::Deref for TestDir {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

const USAGE: &str = "usage: exact-web-js js <app.contract | app.plan> -o <dir> [--dump] [--sites] [--dev-reload] [--sizes] [--app <dir>] [--app-types] [--frame <file>]\n       exact-web-js normalize-grants <file>\n       exact-web-js design <app.contract> <design text file, or - for stdin>\n       exact-web-js design-serve <app.contract>\n       exact-web-js inspect-table <app.plan> <out.json>\n       exact-web-js declarations <app.plan> -o <dir> --app <dir> --rust-sources <JSON array> [--app-types]";

/// `inspect-table <app.plan> <out.json>` (LLP 1122 T2b, the JS target): the
/// plan's inspect table (inspect.rs), made when the dev loop is first asked
/// for it, not by every build: seconds for a large app.
fn inspect_table(plan: &str, out: &str) -> ExitCode {
    exact_web::link(exact_web_capabilities::ALL);
    exact_kernel::style::roles::set_column(exact_kernel::style::roles::Column::Neutral);
    let _every = modes::every(true);
    let written = std::fs::read(plan)
        .map_err(|e| e.to_string())
        .and_then(|bytes| exact_plan::Plan::decode(&bytes).map_err(|e| format!("{e:?}")))
        .and_then(|plan| emit::Sites::new(&plan).and_then(|sites| inspect::table(&plan, &sites)))
        .and_then(|table| std::fs::write(out, table).map_err(|e| e.to_string()));
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{plan}: {e}");
            ExitCode::from(1)
        }
    }
}

/// `design <app.contract> <file | ->` (LLP 1121 stage 4, commit 6): a scrub's
/// design, the text (`-`: stdin) compiled in place of the app's design file, as a
/// development build's `dev-design.json` says it, on stdout. Nothing is
/// written.
fn scrub_design(input: &std::path::Path, text: &str) -> ExitCode {
    exact_web::link(exact_web_capabilities::ALL);
    exact_kernel::style::roles::set_column(exact_kernel::style::roles::Column::Neutral);
    let read = if text == "-" {
        std::io::read_to_string(std::io::stdin())
    } else {
        std::fs::read_to_string(text)
    };
    let (Some(path), Ok(text)) = (contract::design_path(input), read) else {
        eprintln!("{}: no design, or the text unreadable", input.display());
        return ExitCode::from(1);
    };
    match contract::with_design_text(&path, text, || contract::compile_path_all(input, false)) {
        Ok((plan, _)) => {
            let _every = modes::every(true);
            println!("{}", modes::design(&plan));
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for e in errors {
                eprintln!("{e}");
            }
            ExitCode::from(1)
        }
    }
}

/// Read each frame against its own entry and plan. A folded scrub reuses the published
/// plan and starts from the last committed values, including edits applied in place.
fn frame_designs(input: &std::path::Path, request: &serde_json::Value) -> serde_json::Value {
    use serde_json::{json, Value};
    let read = |frame: &Value| -> Option<Value> {
        let text = request["text"].as_str();
        if let Some(text) = text {
            let path = contract::design_path(input)?;
            let entry = std::path::Path::new(frame["entry"].as_str()?);
            let (result, _) = contract::with_design_text(&path, text.into(), || {
                contract::compile_frame_with_warnings(input, entry, false)
            });
            return result.ok().map(|(plan, _)| {
                let _ = exact_runner::bridge::role_overrides(&plan);
                modes::design(&plan)
            });
        }
        let bytes = std::fs::read(frame["plan"].as_str()?).ok()?;
        let plan = exact_plan::Plan::decode(&bytes).ok()?;
        let mut values: Vec<(String, Vec<String>)> =
            serde_json::from_value(frame["base"].clone()).ok()?;
        values.extend(
            serde_json::from_value::<Vec<(String, Vec<String>)>>(request["patch"].clone()).ok()?,
        );
        let next = patched(&plan, &values)?;
        let _ = exact_runner::bridge::role_overrides(&next);
        let mut design = modes::design(&next);
        design["structure"] = json!(modes::structure_of(&plan, &next));
        Some(design)
    };
    let designs: Vec<_> = request["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(read)
        .collect();
    json!({"id": request["id"], "designs": designs})
}

/// `design-serve <app.contract>` (LLP 1121 D13): a scrub's frames, resident.
/// One JSON request a line on stdin, `{id, key, patch: [[name, [css…]]…]}`:
/// the app compiled once with its design file as it is on disk (again when
/// `key`, the shape and digest of the design the dev loop runs, is not the
/// one it holds),
/// each patched row's value set per full app tuple on that plan, answered
/// `{id, digest, structure, tokens}`: the patched design's digest, its
/// structure (`modes::structure`, which the dev loop's scrub refuses a
/// change of) and the rows of the tokens it patched, as `design` gives them.
/// `{id, fallback}` when it cannot patch the frame (the plan it compiled is
/// not `key`'s, or a row would gain or lose its slices), `{id, error}` when
/// the app does not compile. Nothing is written.
fn design_serve(input: &std::path::Path) -> ExitCode {
    use std::io::{BufRead, Write};
    exact_web::link(exact_web_capabilities::ALL);
    exact_kernel::style::roles::set_column(exact_kernel::style::roles::Column::Neutral);
    let _every = modes::every(true);
    let mut held: Option<(String, exact_plan::Plan, modes::Declared)> = None;
    let mut out = std::io::stdout();
    // What this process holds of the wide colour table between frames:
    // nothing (a plan keeps its colours as text).
    let holder = exact_kernel::style::wide::Holder::new();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let request: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let id = request["id"].clone();
        if request["frames"].is_array() {
            let _ = writeln!(out, "{}", frame_designs(input, &request));
            let _ = out.flush();
            holder.publish(exact_kernel::style::wide::WideMark::default());
            continue;
        }
        let key = request["key"].as_str().unwrap_or_default().to_string();
        if held.as_ref().is_none_or(|(k, ..)| *k != key) {
            held = None;
            match contract::compile_path_all(input, false) {
                Ok((plan, _)) => {
                    let tokens = exact_runner::design::tokens(&plan);
                    let digest = format!(
                        "{} {}",
                        exact_runner::design::shape(&plan),
                        exact_runner::design::digest(&tokens)
                    );
                    let declared = modes::Declared::of(&plan);
                    held = Some((digest, plan, declared));
                }
                Err(errors) => {
                    let message: Vec<String> = errors.iter().map(ToString::to_string).collect();
                    let _ = writeln!(
                        out,
                        "{}",
                        serde_json::json!({"id": id, "error": message.join("\n")})
                    );
                    continue;
                }
            }
        }
        let reply = match &held {
            Some((digest, plan, declared)) if *digest == key => {
                let values: Vec<(String, Vec<String>)> =
                    serde_json::from_value(request["patch"].clone()).unwrap_or_default();
                let names: Vec<String> = values.iter().map(|(n, _)| n.clone()).collect();
                patched(plan, &values).map_or_else(
                    || serde_json::json!({"id": id, "fallback": true}),
                    |next| {
                        // The runner's theme-table cache knows a plan by its
                        // buffers, which a patched copy may reuse: started over.
                        let _ = exact_runner::bridge::role_overrides(&next);
                        let tokens = exact_runner::design::tokens(&next);
                        let structure = modes::structure_of(plan, &next);
                        serde_json::json!({"id": id, "digest": exact_runner::design::digest(&tokens), "structure": structure, "tokens": modes::rows(&next, declared, Some(&names))})
                    },
                )
            }
            _ => serde_json::json!({"id": id, "fallback": true}),
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
        // The frame's wide colours are text in its reply now: this process
        // holds none, so the table may sweep them (a sweep waits for a
        // holder, and this one's empty mark closes the frame's batch).
        holder.publish(exact_kernel::style::wide::WideMark::default());
    }
    ExitCode::SUCCESS
}

/// `plan` with each row of `values` set per full app tuple (the first its
/// value), or none when a row would gain or lose its slices. A name with no
/// row changes nothing.
fn patched(plan: &exact_plan::Plan, values: &[(String, Vec<String>)]) -> Option<exact_plan::Plan> {
    let mut plan = plan.clone();
    for (name, css) in values {
        let Some(i) = plan.theme.iter().position(|r| plan.str(r.name) == name) else {
            continue;
        };
        let first = css.first()?;
        let (start, len) = (
            plan.theme[i].slices.start as usize,
            plan.theme[i].slices.len as usize,
        );
        let varies = css.iter().any(|c| c != first);
        if varies != (len > 0) || varies && css.len() != len {
            return None;
        }
        let mut intern = |text: &str| {
            plan.strings.push(text.to_string());
            exact_plan::StrId(plan.strings.len() as u32 - 1)
        };
        let value = intern(first);
        let slices: Vec<exact_plan::StrId> = if varies {
            css.iter().map(|c| intern(c)).collect()
        } else {
            Vec::new()
        };
        plan.theme[i].value = value;
        for (k, s) in slices.into_iter().enumerate() {
            plan.theme_slices[start + k].value = s;
        }
    }
    Some(plan)
}

/// A selected entry calls the app's data module with its own source signatures.
/// The module is authored against every source in the app, including widget refreshes.
/// `rust_sources`: those a Rust module beside app.ts answers, which app.ts does not.
fn write_declarations(
    dir: &std::path::Path,
    input: &str,
    app: Option<&str>,
    plan: &exact_plan::Plan,
    app_types: bool,
    rust_sources: &[String],
) -> Result<(), String> {
    use std::path::{Path, PathBuf};
    let app = app.map(Path::new);
    let contract_path = app
        .map(|dir| dir.join("app.contract"))
        .or_else(|| (!input.ends_with(".plan")).then(|| PathBuf::from(input)));
    let exports = contract_path.as_deref().and_then(contract::design_exports);
    let owner;
    let data = if app_types {
        let path = app
            .ok_or("--app-types requires --app <dir>")?
            .join("app.contract");
        owner = contract::compile_path_all_unchecked(&path, false)
            .map_err(|errors| {
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            })?
            .0;
        std::fs::write(
            dir.join("entry-answer.ts"),
            contract::typescript_entry_answer(plan)?,
        )
        .map_err(|e| e.to_string())?;
        &owner
    } else {
        plan
    };
    let declared = match app {
        Some(app) => contract::snapshot::source_plan(&contract::snapshot::entries(app)?, data)?,
        None => data.clone(),
    };
    let declarations = contract::typescript_exporting(&declared, exports.as_deref(), rust_sources)?;
    std::fs::write(dir.join("app.contract.d.ts"), declarations).map_err(|e| e.to_string())
}

/// Makes stdout and stderr block again. A Bun parent that has written to a
/// pipe it shares with this process can leave `O_NONBLOCK` on the pipe's file
/// description; on Linux a burst of warnings then fails with `EAGAIN`, and
/// `eprintln!` panics with nowhere left to say so (exit 101, a cut log).
#[cfg(unix)]
fn blocking_output() {
    for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY: F_GETFL and F_SETFL read and set flags of a descriptor this
        // process owns; a closed one returns -1, which is skipped.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags >= 0 && flags & libc::O_NONBLOCK != 0 {
                libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK);
            }
        }
    }
}

fn main() -> ExitCode {
    #[cfg(unix)]
    blocking_output();
    if let Err(e) = contract::root::find_for_executable() {
        eprintln!("exact-web-js: {e}");
        return ExitCode::from(2);
    }
    // `--sites` (a development build): each element names its plan node, and
    // a Contract compiled here leaves its source map beside the plan.
    let all: Vec<String> = std::env::args().skip(1).collect();
    if let [cmd, file] = all.as_slice() {
        if cmd == "frame-designs" {
            exact_web::link(exact_web_capabilities::ALL);
            exact_kernel::style::roles::set_column(exact_kernel::style::roles::Column::Neutral);
            let _every = modes::every(true);
            let Ok(request) = serde_json::from_reader(std::io::stdin().lock()) else {
                return ExitCode::from(2);
            };
            println!("{}", frame_designs(std::path::Path::new(file), &request));
            return ExitCode::SUCCESS;
        }
        if cmd == "design-serve" {
            return design_serve(std::path::Path::new(file));
        }
        if cmd == "normalize-grants" {
            return match std::fs::read_to_string(file) {
                Ok(spec) => {
                    // The native bake's refusal too (js/bake/src/lib.rs), so
                    // the web build fails where a native one would.
                    match exact_runner::auth::session_grant_refusal(&spec) {
                        Some(refusal) => println!("{}", serde_json::json!({ "error": refusal })),
                        None => {
                            let mut set: serde_json::Value =
                                serde_json::from_str(&exact_runner::grants::normalized_json(&spec))
                                    .expect("normalized grants JSON");
                            set["keepsNoAnswers"] =
                                exact_runner::device::keeps_no_answers(&spec).into();
                            println!("{set}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{file}: {error}");
                    ExitCode::from(1)
                }
            };
        }
    }
    if let [cmd, input, text] = all.as_slice() {
        if cmd == "design" {
            return scrub_design(std::path::Path::new(input), text);
        }
        if cmd == "inspect-table" {
            return inspect_table(input, text);
        }
    }
    let sites = all.iter().any(|a| a == "--sites");
    let app_types = all.iter().any(|a| a == "--app-types");
    let sizes = all.iter().any(|a| a == "--sizes");
    let dev_reload = all.iter().any(|a| a == "--dev-reload");
    // `--app <dir>`: the app a baked plan is of, whose design's `exports`
    // bound the declarations' token union (LLP 1121 D7).
    let app = all
        .iter()
        .position(|a| a == "--app")
        .and_then(|i| all.get(i + 1).cloned());
    let frame = match all.iter().position(|a| a == "--frame") {
        Some(i) => match all.get(i + 1).filter(|name| !name.starts_with("--")) {
            Some(name) => Some(std::path::PathBuf::from(name)),
            None => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    let rust_sources = all
        .iter()
        .position(|a| a == "--rust-sources")
        .and_then(|i| all.get(i + 1))
        .map(|list| serde_json::from_str::<Vec<String>>(list));
    let mut skip = false;
    let args: Vec<String> = all
        .into_iter()
        .filter(|a| {
            let option = matches!(a.as_str(), "--app" | "--frame" | "--rust-sources");
            let dropped = skip || option;
            skip = option;
            !dropped
                && a != "--sites"
                && a != "--dev-reload"
                && a != "--sizes"
                && a != "--app-types"
        })
        .collect();
    // Beside a Rust module, the declarations app.ts is checked against, from the plan this compiler wrote and the
    // sources the module says it answers (host/web-js/module.mjs `moduleSources`), which app.ts does not.
    if let ([cmd, plan, o, out], Some(rust_sources)) = (args.as_slice(), &rust_sources) {
        if cmd == "declarations" && o == "-o" {
            let written = rust_sources
                .as_ref()
                .map_err(|e| format!("--rust-sources: {e}"))
                .and_then(|rust_sources| {
                    let bytes = std::fs::read(plan).map_err(|e| format!("{plan}: {e}"))?;
                    let decoded =
                        exact_plan::Plan::decode(&bytes).map_err(|e| format!("{plan}: {e:?}"))?;
                    let app = app.as_deref().ok_or("declarations requires --app <dir>")?;
                    write_declarations(
                        std::path::Path::new(out),
                        plan,
                        Some(app),
                        &decoded,
                        app_types,
                        rust_sources,
                    )
                });
            return match written {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("app.contract.d.ts: {e}");
                    ExitCode::from(1)
                }
            };
        }
    }
    let (input, out, dump) = match args.as_slice() {
        [cmd, input, o, out] if cmd == "js" && o == "-o" => (input, out, false),
        [cmd, input, o, out, d] if cmd == "js" && o == "-o" && d == "--dump" => (input, out, true),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    // The stylesheet is the live host's CSS for any plan: every grammar
    // (animations, clip paths and filters, gradients, drag timelines) is
    // linked, as the render host links them (LLP 1047 D7).
    exact_web::link(exact_web_capabilities::ALL);
    // Direct compiler invocations use the same roles and metrics as web builds.
    exact_kernel::style::roles::set_column(exact_kernel::style::roles::Column::Neutral);
    let path = std::path::Path::new(input);
    if frame.is_some() && path.file_name().is_none_or(|name| name != "app.contract") {
        eprintln!("--frame requires the owning app.contract as input");
        return ExitCode::from(2);
    }
    let compile = || match frame.as_deref() {
        Some(frame) => contract::compile_frame_with_warnings(path, frame, true),
        None => contract::compile_path_all_with_warnings(path, true),
    };
    // The dev loop watches every package the Contract reads (LLP 1091 D10),
    // even when this compile fails: the fix may be in the library.
    if dev_reload && !input.ends_with(".plan") {
        let graph = match frame.as_deref() {
            Some(frame) => contract::frame_source_graph(path, frame),
            None => contract::source_graph(path),
        };
        let mut roots: Vec<String> = graph
            .packages
            .iter()
            .map(|package| package.root.display().to_string())
            // The nearest directory that exists, for a file looked for and
            // not found — but only inside a package or a `node_modules`: never
            // the app (already watched) or a directory above it.
            .chain(graph.consulted.iter().filter_map(|consulted| {
                let dir = consulted.ancestors().skip(1).find(|dir| dir.is_dir())?;
                // A consulted manifest's directory is a package even when
                // resolution then refused it.
                let manifest =
                    consulted.ends_with("package.json") && consulted.parent() == Some(dir);
                let inside = manifest
                    || graph.packages.iter().any(|p| dir.starts_with(&p.root))
                    || dir.components().any(|c| c.as_os_str() == "node_modules");
                inside.then(|| dir.display().to_string())
            }))
            .collect();
        roots.sort();
        roots.dedup();
        // Where a `node_modules` that is not there yet would be made: the
        // loop watches these directories (not their trees) for its creation.
        // Entries to watch in a directory without its tree: a `node_modules`
        // not made yet (an install makes it), and an install that is a link
        // (retargeting it is an edit no file inside sees).
        let mut shallow: Vec<(String, String)> = Vec::new();
        for consulted in &graph.consulted {
            if let Some(modules) = consulted
                .ancestors()
                .find(|a| a.file_name().is_some_and(|n| n == "node_modules"))
            {
                if let Some(parent) = modules.parent().filter(|p| !modules.exists() && p.is_dir()) {
                    shallow.push((parent.display().to_string(), "node_modules".into()));
                }
            }
            // Every link on the way to it — the install, a linked
            // node_modules, a linked scope — is one entry of its directory.
            for dir in consulted.ancestors().skip(1) {
                let link = std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink());
                if let (true, Some(parent), Some(name)) = (link, dir.parent(), dir.file_name()) {
                    shallow.push((
                        parent.display().to_string(),
                        name.to_string_lossy().into_owned(),
                    ));
                }
            }
        }
        shallow.sort();
        shallow.dedup();
        let list = |dirs: &[String]| {
            dirs.iter()
                .map(|r| format!("{r:?}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let pairs = shallow
            .iter()
            .map(|(dir, name)| format!("[{dir:?},{name:?}]"))
            .collect::<Vec<_>>()
            .join(",");
        // Every source by path: one in a dot directory the app's watcher
        // would otherwise skip is still an input.
        // And every path resolution looked at, as written: a link in a dot
        // directory is watched by its own path.
        let sources: Vec<String> = graph
            .sources
            .iter()
            .filter(|s| s.path.is_absolute())
            .map(|s| s.path.display().to_string())
            .chain(graph.consulted.iter().map(|c| c.display().to_string()))
            .collect();
        let json = format!(
            "{{\"packages\":[{}],\"shallow\":[{}],\"sources\":[{}]}}\n",
            list(&roots),
            pairs,
            list(&sources)
        );
        let _ = std::fs::create_dir_all(out);
        let _ = std::fs::write(std::path::Path::new(out).join("dev-sources.json"), json);
    }
    let mut map = None;
    // The compiler's warnings, as `contract build` prints them: a build says
    // them too, and counts them, or they reach no one (LLP 1116.004 D7).
    let mut warned = Vec::new();
    let plan = if input.ends_with(".plan") {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{input}: {e}");
                return ExitCode::from(1);
            }
        };
        match exact_plan::Plan::decode(&bytes) {
            Ok(p) => p,
            Err(e) => {
                // Another format's plan: most often one a stale `target/debug/contract` wrote (the
                // host tests compile with it), which says nothing on its own.
                let stale = matches!(
                    e,
                    exact_plan::PlanError::FormatDigestMismatch { .. }
                        | exact_plan::PlanError::UnsupportedVersion(_)
                );
                let hint = if stale {
                    " (the plan was written by a compiler built from another plan format, often a stale target/debug/contract: `cargo build -p contract`, then write the plan again)"
                } else {
                    ""
                };
                eprintln!("{input}: {e}{hint}");
                return ExitCode::from(1);
            }
        }
    } else {
        // Every refusal, each naming its own file (LLP 1054 L9), as `contract build` prints them.
        let (compiled, warnings) = compile();
        warned = warnings;
        match compiled {
            Ok((p, m)) => {
                // The native bake's refusals, here too: this build bakes
                // nothing, and a plan every native build refuses must not
                // pass the web loop (files diary F13).
                if let Err(e) = contract::check(&p) {
                    match &m {
                        Some(m) => eprintln!("{}", m.bake_error(&e)),
                        None => eprintln!("{input}: {e}"),
                    }
                    return ExitCode::from(1);
                }
                map = m;
                p
            }
            Err(errors) => {
                for e in errors {
                    eprintln!("{e}{}", contract::excerpt(&e));
                }
                return ExitCode::from(1);
            }
        }
    };
    if dump {
        dump_plan(&plan);
    }
    match emit::emit(&plan, sites, dev_reload) {
        Ok(out_files) => {
            let dir = std::path::Path::new(out);
            if let Err(e) = std::fs::create_dir_all(dir) {
                eprintln!("{out}: {e}");
                return ExitCode::from(1);
            }
            for (name, text) in [
                ("app.js", &out_files.js),
                ("paint.js", &out_files.paint),
                ("app.css", &out_files.css),
                ("names.js", &out_files.names),
                ("pages.json", &out_files.pages),
            ] {
                if let Err(e) = std::fs::write(dir.join(name), text) {
                    eprintln!("{name}: {e}");
                    return ExitCode::from(1);
                }
            }
            // A development build's design, for the dev loop's live table
            // (LLP 1121 stage 4): a value-only edit goes as a batch.
            if dev_reload {
                let _every = modes::every(true);
                if let Err(e) = std::fs::write(
                    dir.join("dev-design.json"),
                    modes::design(&plan).to_string(),
                ) {
                    eprintln!("dev-design.json: {e}");
                    return ExitCode::from(1);
                }
            }
            // What a Rust data module binds with (rust-data.js): only the
            // app identity, source signatures, types, fields, and their names
            // so UI tables and strings never push op 1 past the 16 MiB seam.
            if let Err(e) = std::fs::write(dir.join("app.bind.plan"), plan.for_data_bind().encode())
            {
                eprintln!("app.bind.plan: {e}");
                return ExitCode::from(1);
            }
            if let Err(e) = write_declarations(dir, input, app.as_deref(), &plan, app_types, &[]) {
                eprintln!("app.contract.d.ts: {e}");
                return ExitCode::from(1);
            }
            // A Contract compiled here is also the plan beside the pages
            // (the build's `app.plan`), so the build runs no second compile.
            if !input.ends_with(".plan") {
                let bytes = plan.encode();
                if let Err(e) = std::fs::write(dir.join("app.plan"), &bytes) {
                    eprintln!("app.plan: {e}");
                    return ExitCode::from(1);
                }
                // Keyed by this plan's digest; the driver joins it (LLP 1035.002 D6).
                let map_path = dir.join("app.plan.map.json");
                let _ = std::fs::remove_file(&map_path);
                if let Some(map) = &map {
                    let lookups = dir.join("contract-lookups.json");
                    let paths: Vec<_> = map
                        .resolution_paths()
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    if let Err(e) = std::fs::write(&lookups, serde_json::json!(paths).to_string()) {
                        eprintln!("{}: {e}", lookups.display());
                        return ExitCode::from(1);
                    }
                    if let Err(e) = std::fs::write(&map_path, map.json(&bytes)) {
                        eprintln!("app.plan.map.json: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            // A file input, `saveFile` or `share` (files.js, LLP 1069.002,
            // 1069.010 D3, 1069.003).
            {
                use exact_runner::uses::{uses, Capability};
                let u = uses(&plan);
                if [Capability::Picker, Capability::Documents, Capability::Share]
                    .into_iter()
                    .any(|c| u.has(c))
                {
                    let _ = std::fs::write(dir.join("files.flag"), "");
                }
                // A declared sound or a sound command (sounds.js, LLP 1096
                // D5): the flag holds the table, `[src, frames, rate]` each.
                let _ = std::fs::remove_file(dir.join("sounds.flag"));
                if exact_runner::uses::runs_sounds(&plan) {
                    let table: Vec<_> = plan
                        .sounds
                        .iter()
                        .map(|r| serde_json::json!([plan.str(r.src), r.frames, r.rate]))
                        .collect();
                    let _ = std::fs::write(
                        dir.join("sounds.flag"),
                        serde_json::json!(table).to_string(),
                    );
                }
            }
            // A native module's names, its package views and their extensions
            // (modules.js): the build writes each extension's web
            // implementation beside the app.
            let _ = std::fs::remove_file(dir.join("modules.flag"));
            if !plan.package_extensions().is_empty() {
                let sources: Vec<&str> = (plan.modules.iter())
                    .map(|m| plan.str(plan.sources[m.source.0 as usize].name))
                    .collect();
                let flag = serde_json::json!({ "extensions": plan.package_extensions(), "sources": sources });
                let _ = std::fs::write(dir.join("modules.flag"), flag.to_string());
            }
            // A node with `draggable` (drag.js, LLP 1094.000 D2, D3), and the kernel's colour roles as the page
            // writes each, which a drag's formatted text names and the drag resolves (D19)
            let _ = std::fs::remove_file(dir.join("drag.flag"));
            if exact_runner::uses(&plan).has(exact_runner::uses::Capability::DragOut) {
                let flag = serde_json::json!({ "roles": drag_roles(&plan) });
                let _ = std::fs::write(dir.join("drag.flag"), flag.to_string());
            }
            // `wakelock` (wakelock.js, LLP 1125 D11).
            let _ = std::fs::remove_file(dir.join("wakelock.flag"));
            if exact_runner::wakelock::bound(&plan) {
                let _ = std::fs::write(dir.join("wakelock.flag"), "");
            }
            // `orientationlock` (orientationlock.js, LLP 1133.029 D7).
            let _ = std::fs::remove_file(dir.join("orientationlock.flag"));
            if exact_runner::wakelock::bound_prop(&plan, exact_kernel::PropId::Orientationlock) {
                let _ = std::fs::write(dir.join("orientationlock.flag"), "");
            }
            // Every portable symbol role, which symbols.js loads when a bound
            // source names one the plan's strings don't (ledger diary F10).
            let roles = symbols::every();
            if let Err(e) = std::fs::write(dir.join("symbol-roles.js"), roles) {
                eprintln!("symbol-roles.js: {e}");
                return ExitCode::from(1);
            }
            if out_files.markdown {
                let _ = std::fs::write(dir.join("markdown.flag"), "");
            }
            if !out_files.canvas2d.is_empty() {
                // Its surfaces, one a line: the build names them when nothing draws them.
                let names: Vec<_> = out_files.canvas2d.iter().map(String::as_str).collect();
                let _ = std::fs::write(dir.join("canvas2d.flag"), names.join("\n"));
            }
            if out_files.motion {
                let _ = std::fs::write(dir.join("motion.flag"), "");
            }
            if out_files.editor {
                let _ = std::fs::write(dir.join("editor.flag"), "");
            }
            // A plan that sends (a mutation): its TypeScript seam stays in the
            // entry, since a send is refused while its source is not ready
            // (LLP 1047.003 D6).
            let _ = std::fs::remove_file(dir.join("sends.flag"));
            if !plan.mutations.is_empty() {
                let _ = std::fs::write(dir.join("sends.flag"), "");
            }
            // A dialog, an alert or a popover (prompt-glue.js, alert-message.js,
            // menu-rows.js): glue the page adds for them (LLP 1047.002 D1).
            let _ = std::fs::remove_file(dir.join("dialogs.flag"));
            if out_files.dialogs {
                let _ = std::fs::write(dir.join("dialogs.flag"), "");
            }
            if out_files.flow {
                let _ = std::fs::write(dir.join("flow.flag"), "");
            }
            // The navigation behaviours the page leaves out (navigation.rs).
            let _ = std::fs::write(dir.join("navigation.flag"), out_files.navigation.join("\n"));
            // The input piece's behaviours the page leaves out (input.rs).
            let _ = std::fs::write(dir.join("input.flag"), out_files.input.join("\n"));
            if !out_files.preloads.is_empty() {
                let _ = std::fs::write(dir.join("preloads.html"), &out_files.preloads);
            }
            if let Some(meta) = &out_files.viewport {
                let _ = std::fs::write(dir.join("viewport.txt"), meta);
            }
            let (web, rest): (Vec<_>, Vec<_>) = warned.iter().partition(|w| contract::web_only(w));
            for w in rest {
                eprintln!("{w}");
            }
            if let Some(first) = web.first() {
                eprintln!("{}", contract::web_only_line(&first.to_string(), web.len()));
            }
            for w in &out_files.warnings {
                eprintln!("warning: {w}");
            }
            let notes = warned.iter().filter(|w| contract::information(w)).count();
            let count = warned.len() - notes + out_files.warnings.len();
            let notes = match notes {
                0 => String::new(),
                1 => ", 1 note".into(),
                n => format!(", {n} notes"),
            };
            println!(
                "{out}: app.js {} B, app.css {} B, {count} warning{}{notes}",
                out_files.js.len(),
                out_files.css.len(),
                if count == 1 { "" } else { "s" }
            );
            if let Some(map) = &map {
                let costs = map.component_code_costs(&plan);
                if sizes {
                    let total: usize = costs.iter().map(|(_, _, bytes)| bytes).sum();
                    println!(
                        "Contract VM bytecode by component (shared bodies counted per use), {total} B across {} {}",
                        costs.len(), if costs.len() == 1 { "component" } else { "components" }
                    );
                    for (name, instances, bytes) in costs {
                        let unit = if instances == 1 {
                            "instance"
                        } else {
                            "instances"
                        };
                        println!("  {bytes} B  {name} ({instances} {unit})");
                    }
                } else {
                    let top: Vec<_> = costs
                        .iter()
                        .take(5)
                        .map(|(name, instances, bytes)| {
                            format!(
                                "{name}: {bytes} B ({instances} instance{})",
                                if *instances == 1 { "" } else { "s" }
                            )
                        })
                        .collect();
                    println!(
                        "  own plan code by component (shared bodies counted per use): {}",
                        top.join(", ")
                    );
                }
            } else if sizes {
                println!("Build from Contract source to include bytecode by component.");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            // A refusal at a plan node is said at its source, as `contract build`
            // says an error (LLP 1143 D3). A production build compiled no map,
            // so it compiles one now, on this failing path only.
            if map.is_none() && !input.ends_with(".plan") {
                map = compile().0.ok().and_then(|(_, m)| m);
            }
            match map.as_ref().and_then(|m| at_source(&e, m)) {
                Some(located) => eprintln!("{located}{}", contract::excerpt(&located)),
                None => eprintln!("{input}: {e}"),
            }
            ExitCode::from(1)
        }
    }
}

/// An emit refusal that names its plan node (`node 12: …`), resolved through
/// the development source map to the declaration and its call sites.
fn at_source(refusal: &str, map: &contract::SourceMap) -> Option<contract::CompileError> {
    let (node, message) = refusal.strip_prefix("node ")?.split_once(": ")?;
    let site = exact_plan::NodesId(node.parse().ok()?);
    let located = map.bake_error(&contract::BakeError::Lint {
        id: "web-target",
        message: message.to_string(),
        site: Some(site),
    });
    located.file.is_some().then_some(located)
}

fn dump_plan(plan: &exact_plan::Plan) {
    use crate::code::{Scope, Uses};
    use exact_kernel::NodeType;
    let mut uses = Uses::default();
    let s = Scope::default();
    let f = |code: exact_plan::Code, uses: &mut Uses, scope: &Scope, params: usize| {
        code::function(plan, plan.code(code), scope, params, uses)
            .unwrap_or_else(|e| format!("<{e}>"))
    };
    eprintln!("router: {:?}", plan.router);
    for (i, r) in plan.slots.iter().enumerate() {
        eprintln!(
            "slot {i} {} = {}",
            plan.str(r.name),
            f(r.init, &mut uses, &s, 0)
        );
    }
    for (i, r) in plan.derives.iter().enumerate() {
        eprintln!(
            "derive {i} {} = {}",
            plan.str(r.name),
            f(r.body, &mut uses, &s, 0)
        );
    }
    for (i, r) in plan.resources.iter().enumerate() {
        eprintln!(
            "resource {i} {} = {}(..{})",
            plan.str(r.name),
            plan.str(r.source),
            r.args.len
        );
    }
    let a = Scope {
        action: true,
        ..Scope::default()
    };
    for (i, r) in plan.actions.iter().enumerate() {
        eprintln!(
            "action {i} {} = {}",
            plan.str(r.name),
            f(r.body, &mut uses, &a, r.params.len as usize)
        );
    }
    for (i, r) in plan.regions.iter().enumerate() {
        eprintln!(
            "region {i} {:?} parent {:?} arm {:?} order {} arms {:?}",
            r.kind, r.parent, r.arm, r.order, r.arms
        );
    }
    for (i, n) in plan.nodes.iter().enumerate() {
        eprintln!(
            "node {i} type {:?} parent {:?} arm {:?} order {} bindings {} handlers {}",
            NodeType::from_wire(n.node_type),
            n.parent,
            n.arm,
            n.order,
            n.bindings.len,
            n.handlers.len
        );
    }
}

#[test]
fn data_bind_plan_keeps_signatures_within_logic_message_limit() {
    let huge_ui_enum = "x".repeat(exact_runner::MAX_HOST_WORK_BYTES);
    let source = format!(
        r#"shape Greeting
  text: string

component App
  state label: enum<"Ready", "{huge_ui_enum}"> = "Ready"
  resource greeting = greeting("A") as shape Greeting
  view
    column
      text label
      text greeting.text
"#
    );
    let mut plan = contract::compile(&source).unwrap();
    plan.app_id = "example.bind".into();
    let bytes = plan.for_data_bind().encode();
    assert!(bytes.len() + 9 <= exact_runner::MAX_HOST_WORK_BYTES);
    let bound = exact_plan::Plan::decode(&bytes).unwrap();
    assert_eq!(bound.app_id, "example.bind");
    assert_eq!(bound.sources.len(), 1);
    assert_eq!(bound.str(bound.sources[0].name), "greeting");
    let param_ty = bound.type_(bound.source_params[bound.sources[0].params.start as usize].ty);
    assert_eq!(param_ty.kind, exact_plan::TypeKind::String);
    let ty = bound.type_(bound.sources[0].ty);
    assert_eq!(bound.str(ty.name), "Greeting");
    let field = &bound.fields[ty.fields.start as usize];
    assert_eq!(bound.str(field.name), "text");
    assert!(bound.strings.iter().all(|s| s.len() < 1024));
}

/// Each of the kernel's colour roles but CSS's system colours, by its name as
/// `-exact-<name>` writes it, as the page's CSS writes the role under the
/// app's theme (LLP 1094.000 D19, LLP 1095).
fn drag_roles(plan: &exact_plan::Plan) -> serde_json::Map<String, serde_json::Value> {
    let _theme = exact_kernel::style::theme::bind(&exact_runner::bridge::theme_table(plan));
    let mut roles = serde_json::Map::new();
    for (id, role) in exact_kernel::COLOR_ROLES.iter().enumerate() {
        let Ok(id) = u8::try_from(id) else { break };
        if exact_kernel::style::roles::is_css_system(role) {
            continue;
        }
        let mut css = String::new();
        exact_kernel::gradient::color_css(&mut css, exact_kernel::ColorValue::Role(id));
        roles.insert(role.name.to_ascii_lowercase(), css.into());
    }
    roles
}
